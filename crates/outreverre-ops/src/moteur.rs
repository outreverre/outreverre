//! Exécute un ordre : prévoit par lots, note, fait.

use std::{
    collections::HashMap,
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::{
    disque,
    journal::{Action, ENTETE, Genre, Habit, Nature, Note, Ordre},
    nom,
};

/// Gestes notés d'un coup : le journal s'inscrit sur le disque une fois par lot.
const LOT: usize = 64;
const ANNULE: u8 = 1;
const PAUSE: u8 = 2;

/// Ce que l'interface lit et commande pendant l'opération, depuis un autre fil.
#[derive(Debug, Default)]
pub struct Controle {
    etat: AtomicU8,
    octets: AtomicU64,
    elements: AtomicU64,
}

impl Controle {
    pub fn annule(&self) {
        self.etat.store(ANNULE, Relaxed);
    }

    /// Suspend ou reprend. Une annulation est définitive.
    pub fn pause(&self, oui: bool) {
        let (de, a) = if oui { (0, PAUSE) } else { (PAUSE, 0) };
        let _ = self.etat.compare_exchange(de, a, Relaxed, Relaxed);
    }

    /// Octets copiés et éléments terminés.
    #[must_use]
    pub fn avance(&self) -> (u64, u64) {
        (self.octets.load(Relaxed), self.elements.load(Relaxed))
    }

    pub(crate) fn ajoute(&self, octets: u64) {
        self.octets.fetch_add(octets, Relaxed);
    }

    pub(crate) fn compte(&self) {
        self.elements.fetch_add(1, Relaxed);
    }

    /// Attend la fin d'une pause. Rend `false` s'il faut arrêter.
    pub(crate) fn continue_(&self) -> bool {
        loop {
            match self.etat.load(Relaxed) {
                0 => return true,
                PAUSE => std::thread::sleep(Duration::from_millis(50)),
                _ => return false,
            }
        }
    }
}

/// La place est prise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflit {
    pub source: PathBuf,
    pub finale: PathBuf,
    /// Faux si un dossier est en jeu : on ne remplace qu'un fichier par un fichier.
    pub remplacable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choix {
    Remplace,
    LesDeux,
    Passe,
    Arrete,
}

#[derive(Debug)]
pub struct Echec {
    pub source: PathBuf,
    pub finale: PathBuf,
    pub cause: io::Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reaction {
    Reessaie,
    Passe,
    Arrete,
    /// S'arrête sans clore le journal : un programme qui a plus de droits reprendra.
    Cede,
}

/// Répond aux questions de l'opération. Appelé depuis son fil.
pub trait Suivi {
    fn conflit(&mut self, c: &Conflit) -> Choix;
    fn echec(&mut self, e: &Echec) -> Reaction;
}

/// Ce qu'une opération a donné.
#[derive(Debug, Default)]
pub struct Bilan {
    /// Pour annuler : voir [`crate::annule`].
    pub id: String,
    pub faits: u64,
    /// Laissés de côté après un conflit.
    pub passes: u64,
    pub echecs: Vec<Echec>,
    pub arretee: bool,
    /// Arrêtée par [`Reaction::Cede`] : à reprendre avec [`crate::interrompue`].
    pub cedee: bool,
}

#[derive(Debug, Clone)]
pub struct Reglages {
    /// Dossier des journaux.
    pub journaux: PathBuf,
    /// Copie puis efface même sur un seul volume. Pour les essais.
    pub sans_raccourci: bool,
}

#[derive(Debug)]
enum Tache {
    Element {
        source: PathBuf,
        dossier: PathBuf,
        /// Le dossier vient d'être créé : rien ne peut s'y trouver.
        neuf: bool,
        /// Même volume : un déplacement est un changement de nom.
        renomme: bool,
        premier: bool,
    },
    Fin(PathBuf, PathBuf, Option<Habit>),
}

/// Journal ouvert par cette opération seule. Sa fermeture dit qu'elle a fini ou qu'elle est morte.
pub(crate) struct Journal(File);

impl Journal {
    pub(crate) fn seul(o: &mut OpenOptions) -> &mut OpenOptions {
        o.read(true).write(true).share_mode(0)
    }

    pub(crate) fn suite(f: File) -> Self {
        Self(f)
    }

    pub(crate) fn neuf(dossier: &Path, ordre: &Ordre) -> io::Result<(Self, String)> {
        fs::create_dir_all(dossier)?;
        let t = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let id = format!("{:x}-{:x}", t.as_nanos(), std::process::id());
        let mut f = Self::seul(&mut OpenOptions::new())
            .create_new(true)
            .open(dossier.join(format!("{id}.jnl")))?;
        f.write_all(ENTETE)?;
        let mut j = Self(f);
        let debut = Note::Debut {
            id: id.clone(),
            ordre: ordre.clone(),
        };
        j.note(&debut)?;
        Ok((j, id))
    }

    /// Écrit. Sans attendre le disque : si la note se perd, l'état du disque la remplace.
    fn note(&mut self, n: &Note) -> io::Result<()> {
        self.0.write_all(&n.code())
    }

    pub(crate) fn note_et_inscrit(&mut self, n: &Note) -> io::Result<()> {
        self.note(n)?;
        self.0.sync_data()
    }

    pub(crate) fn fin(mut self) -> io::Result<()> {
        self.note_et_inscrit(&Note::Fin)
    }
}

/// Nom du fichier temporaire d'un geste, à côté de sa place définitive.
pub(crate) fn temporaire(id: &str, rang: u64, finale: &Path) -> PathBuf {
    finale.with_file_name(format!("~outreverre-{id}-{rang}.tmp"))
}

/// Exécute un ordre.
///
/// # Errors
/// Le journal ne peut pas s'écrire, ou l'ordre n'a pas de sens. Rien n'a été commencé dans ce
/// second cas. Les échecs élément par élément sont dans le [`Bilan`].
pub fn execute(
    ordre: &Ordre,
    r: &Reglages,
    suivi: &mut dyn Suivi,
    controle: &Controle,
) -> io::Result<Bilan> {
    let ordre = Ordre {
        genre: ordre.genre,
        sources: ordre
            .sources
            .iter()
            .map(|p| disque::long(p))
            .collect::<io::Result<_>>()?,
        vers: disque::long(&ordre.vers)?,
    };
    refuse_en_soi(&ordre)?;
    let (journal, id) = Journal::neuf(&r.journaux, &ordre)?;
    Moteur::new(journal, id, 0, HashMap::new(), r, suivi, controle).va(&ordre)
}

/// Un dossier ne va pas dans lui-même.
fn refuse_en_soi(ordre: &Ordre) -> io::Result<()> {
    if !ordre.vers.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    let dessus: Vec<_> = ordre
        .vers
        .ancestors()
        .filter_map(|p| disque::identite_du_dossier(p).ok())
        .collect();
    for s in &ordre.sources {
        let dossier = fs::symlink_metadata(s).is_ok_and(|m| m.is_dir());
        if dossier && dessus.contains(&disque::identite(s)?) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Un dossier ne peut pas aller dans lui-même",
            ));
        }
    }
    Ok(())
}

pub(crate) struct Moteur<'a> {
    journal: Journal,
    id: String,
    /// Rang du prochain geste.
    rang: u64,
    /// Places choisies avant une coupure.
    connus: HashMap<PathBuf, Action>,
    sans_raccourci: bool,
    suivi: &'a mut dyn Suivi,
    controle: &'a Controle,
    genre: Genre,
    pile: Vec<Tache>,
    lot: Vec<Action>,
    /// Dossiers qui n'ont pas pu être créés : inutile de se plaindre de chaque enfant.
    rates: Vec<PathBuf>,
    bilan: Bilan,
}

impl<'a> Moteur<'a> {
    pub(crate) fn new(
        journal: Journal,
        id: String,
        rang: u64,
        connus: HashMap<PathBuf, Action>,
        r: &Reglages,
        suivi: &'a mut dyn Suivi,
        controle: &'a Controle,
    ) -> Self {
        let bilan = Bilan {
            id: id.clone(),
            ..Bilan::default()
        };
        Self {
            journal,
            id,
            rang,
            connus,
            sans_raccourci: r.sans_raccourci,
            suivi,
            controle,
            genre: Genre::Copie,
            pile: Vec::new(),
            lot: Vec::new(),
            rates: Vec::new(),
            bilan,
        }
    }

    fn deplace(&self) -> bool {
        matches!(self.genre, Genre::Deplacement | Genre::Retour)
    }

    /// Fait des gestes tout prévus, notés d'abord en entier.
    pub(crate) fn retourne(mut self, gestes: Vec<Action>) -> io::Result<Bilan> {
        let premier = self.rang;
        for lot in gestes.chunks(LOT) {
            self.journal.note(&Note::Lot(self.rang, lot.to_vec()))?;
            self.rang += lot.len() as u64;
        }
        self.journal.note_et_inscrit(&Note::Pret)?;
        self.poursuit((premier..).zip(gestes).collect())
    }

    /// Suite d'un retour : les gestes qui restent, avec leur rang.
    pub(crate) fn poursuit(mut self, gestes: Vec<(u64, Action)>) -> io::Result<Bilan> {
        self.genre = Genre::Retour;
        for (rang, a) in gestes {
            if self.bilan.arretee {
                break;
            }
            self.fait_avec_soin(rang, a)?;
        }
        self.conclut()
    }

    pub(crate) fn va(mut self, ordre: &Ordre) -> io::Result<Bilan> {
        self.genre = ordre.genre;
        let ici = disque::identite_du_dossier(&ordre.vers)?.0;
        for s in ordre.sources.iter().rev() {
            self.pile.push(Tache::Element {
                source: s.clone(),
                dossier: ordre.vers.clone(),
                neuf: false,
                renomme: self.deplace()
                    && !self.sans_raccourci
                    && disque::identite(s).is_ok_and(|i| i.0 == ici),
                premier: true,
            });
        }
        while !self.bilan.arretee {
            if !self.controle.continue_() {
                self.bilan.arretee = true;
                break;
            }
            let Some(t) = self.pile.pop() else { break };
            self.prevoit(t)?;
            if self.lot.len() >= LOT {
                self.fait_le_lot()?;
            }
        }
        if !self.bilan.arretee {
            self.fait_le_lot()?;
        }
        self.conclut()
    }

    fn conclut(self) -> io::Result<Bilan> {
        if !self.bilan.cedee {
            self.journal.fin()?;
        }
        Ok(self.bilan)
    }

    fn ajoute(&mut self, nature: Nature, source: PathBuf, finale: PathBuf, remplace: bool) {
        self.ajoute_dossier(nature, source, finale, remplace, None);
    }

    fn ajoute_dossier(
        &mut self,
        nature: Nature,
        source: PathBuf,
        finale: PathBuf,
        remplace: bool,
        habit: Option<Habit>,
    ) {
        self.lot.push(Action {
            nature,
            source,
            finale,
            remplace,
            habit,
        });
    }

    fn sans_dossier(&self, p: &Path) -> bool {
        self.rates.iter().any(|r| p.starts_with(r))
    }

    /// Demande quoi faire d'un échec. Rend vrai s'il faut réessayer.
    fn echec(&mut self, source: &Path, finale: &Path, cause: io::Error) -> bool {
        let e = Echec {
            source: source.into(),
            finale: finale.into(),
            cause,
        };
        match self.suivi.echec(&e) {
            Reaction::Reessaie => return true,
            Reaction::Passe => {}
            Reaction::Arrete => self.bilan.arretee = true,
            Reaction::Cede => {
                self.bilan.arretee = true;
                self.bilan.cedee = true;
                return false;
            }
        }
        self.bilan.echecs.push(e);
        false
    }

    /// Une place où aller quand `finale` est prise. Rien si l'élément est laissé de côté.
    fn arbitre(
        &mut self,
        source: &Path,
        finale: &Path,
        fichiers: bool,
        dossier: bool,
    ) -> Option<(PathBuf, bool)> {
        let c = Conflit {
            source: source.into(),
            finale: finale.into(),
            remplacable: fichiers,
        };
        match self.suivi.conflit(&c) {
            Choix::Remplace if fichiers => return Some((finale.into(), true)),
            Choix::LesDeux => return Some((libre(finale, dossier, nom::les_deux), false)),
            Choix::Arrete => self.bilan.arretee = true,
            Choix::Passe | Choix::Remplace => {}
        }
        self.bilan.passes += 1;
        None
    }

    fn prevoit(&mut self, t: Tache) -> io::Result<()> {
        let (source, dossier, neuf, renomme, premier) = match t {
            Tache::Fin(source, finale, habit) => {
                let nature = if habit.is_some() {
                    Nature::Rempli
                } else {
                    Nature::Verse
                };
                self.ajoute_dossier(nature, source, finale, false, habit);
                return Ok(());
            }
            Tache::Element {
                source,
                dossier,
                neuf,
                renomme,
                premier,
            } => (source, dossier, neuf, renomme, premier),
        };
        if self.sans_dossier(&dossier) {
            return Ok(());
        }
        let m = loop {
            match fs::symlink_metadata(&source) {
                Ok(m) => break m,
                // Déjà parti avant la coupure.
                Err(e)
                    if e.kind() == io::ErrorKind::NotFound && self.connus.contains_key(&source) =>
                {
                    self.bilan.faits += 1;
                    return Ok(());
                }
                Err(e) => {
                    if !self.echec(&source, &dossier, e) {
                        return Ok(());
                    }
                }
            }
        };
        let lien = m.file_type().is_symlink();
        let est_dossier = m.is_dir() && !lien;
        let Some(nom) = source.file_name() else {
            let e = io::Error::new(
                io::ErrorKind::InvalidInput,
                "Un disque entier ne se copie pas",
            );
            self.echec(&source, &dossier, e);
            return Ok(());
        };
        let mut finale = dossier.join(nom);
        let mut remplace = false;
        let mut verse = false;
        let connu = self.connus.get(&source).cloned();
        if let Some(a) = &connu {
            finale.clone_from(&a.finale);
        }
        // Copier à côté de l'original ne pose pas de question ; y déplacer ne change rien.
        if premier && connu.is_none() && meme_place(&source, &finale) {
            if self.deplace() {
                return Ok(());
            }
            finale = libre(&finale, est_dossier, nom::copie);
        } else if let Some(la) = (!neuf)
            .then(|| fs::symlink_metadata(&finale).ok())
            .flatten()
        {
            let la_dossier = la.is_dir() && !la.file_type().is_symlink();
            if est_dossier && la_dossier {
                verse = true;
            } else if connu
                .as_ref()
                // Une copie qui remplace pouvait déjà avoir la même taille et la même date.
                .is_some_and(|a| !a.remplace || self.deplace())
                && m.is_file()
                && disque::deja_la(&m, &finale)
            {
                return self.deja_range(source, finale);
            } else if connu.as_ref().is_some_and(|a| a.remplace) {
                remplace = true;
            } else {
                let fichiers = !est_dossier && !la_dossier;
                match self.arbitre(&source, &finale, fichiers, est_dossier) {
                    Some((f, r)) => (finale, remplace) = (f, r),
                    None => return Ok(()),
                }
            }
        }
        if renomme && !verse {
            self.ajoute(Nature::Renomme, source, finale, remplace);
            return Ok(());
        }
        if !est_dossier {
            let nature = if lien { Nature::Lien } else { Nature::Fichier };
            self.ajoute(nature, source, finale, remplace);
            return Ok(());
        }
        let enfants = loop {
            match fs::read_dir(&source).and_then(Iterator::collect::<io::Result<Vec<_>>>) {
                Ok(v) => break v,
                Err(e) => {
                    if !self.echec(&source, &finale, e) {
                        return Ok(());
                    }
                }
            }
        };
        // Repris après une coupure, un dossier créé par nous garde ses dates d'origine.
        let ancien = connu.and_then(|a| a.habit);
        let habit = ancien.or_else(|| (!verse).then(|| disque::habit(&m)));
        if !verse {
            let (s, f) = (source.clone(), finale.clone());
            self.ajoute_dossier(Nature::Dossier, s, f, false, habit);
        }
        self.pile.push(Tache::Fin(source, finale.clone(), habit));
        for e in enfants.iter().rev() {
            self.pile.push(Tache::Element {
                source: e.path(),
                dossier: finale.clone(),
                neuf: !verse,
                renomme,
                premier: false,
            });
        }
        Ok(())
    }

    /// Copié avant la coupure. S'il faut déplacer, la source reste à effacer.
    fn deja_range(&mut self, source: PathBuf, finale: PathBuf) -> io::Result<()> {
        if self.deplace() {
            match disque::acheve(&source, &finale) {
                Ok(true) => {}
                // Même taille et même date, mais pas le même contenu : on recommence.
                Ok(false) => {
                    self.ajoute(Nature::Fichier, source, finale, true);
                    return Ok(());
                }
                Err(e) => {
                    self.echec(&source, &finale, e);
                    return Ok(());
                }
            }
        }
        self.bilan.faits += 1;
        self.controle.elements.fetch_add(1, Relaxed);
        Ok(())
    }

    fn fait_le_lot(&mut self) -> io::Result<()> {
        let lot = std::mem::take(&mut self.lot);
        if lot.is_empty() {
            return Ok(());
        }
        let premier = self.rang;
        self.rang += lot.len() as u64;
        let note = Note::Lot(premier, lot);
        self.journal.note_et_inscrit(&note)?;
        let Note::Lot(_, lot) = note else {
            return Ok(());
        };
        for (rang, a) in (premier..).zip(lot) {
            if self.bilan.arretee {
                break;
            }
            self.fait_avec_soin(rang, a)?;
        }
        Ok(())
    }

    /// Fait un geste, et demande quoi faire s'il échoue.
    fn fait_avec_soin(&mut self, mut rang: u64, mut a: Action) -> io::Result<()> {
        if self.sans_dossier(&a.finale) {
            return Ok(());
        }
        loop {
            if !self.controle.continue_() {
                self.bilan.arretee = true;
                return Ok(());
            }
            let e = match self.fait(rang, &a) {
                Ok(()) => {
                    self.bilan.faits += 1;
                    self.controle.elements.fetch_add(1, Relaxed);
                    let fait = Note::Fait(rang);
                    // Des noms qui s'échangent se ressemblent trop pour deviner où on en était.
                    return if self.genre == Genre::Retour && a.nature == Nature::Renomme {
                        self.journal.note_et_inscrit(&fait)
                    } else {
                        self.journal.note(&fait)
                    };
                }
                Err(e) => e,
            };
            if !self.controle.continue_() {
                self.bilan.arretee = true;
                return Ok(());
            }
            // La place s'est remplie depuis la prévision.
            if e.kind() == io::ErrorKind::AlreadyExists && !a.remplace {
                let la_dossier = fs::symlink_metadata(&a.finale).is_ok_and(|m| m.is_dir());
                if a.nature == Nature::Dossier && la_dossier {
                    return Ok(());
                }
                let dossier = a.nature == Nature::Dossier;
                let (source, finale) = (a.source.clone(), a.finale.clone());
                let place = self.arbitre(&source, &finale, !dossier && !la_dossier, dossier);
                let Some((f, r)) = place.filter(|_| !dossier) else {
                    if dossier {
                        self.rates.push(a.finale);
                    }
                    return Ok(());
                };
                (a.finale, a.remplace) = (f, r);
                rang = self.rang;
                self.rang += 1;
                self.journal
                    .note_et_inscrit(&Note::Lot(rang, vec![a.clone()]))?;
                continue;
            }
            if !self.echec(&a.source, &a.finale, e) {
                if a.nature == Nature::Dossier {
                    self.rates.push(a.finale);
                }
                return Ok(());
            }
        }
    }

    fn fait(&self, rang: u64, a: &Action) -> io::Result<()> {
        let tmp = temporaire(&self.id, rang, &a.finale);
        let d = self.deplace();
        match a.nature {
            Nature::Fichier => {
                disque::fichier(&a.source, &tmp, &a.finale, a.remplace, d, self.controle)
            }
            Nature::Lien => disque::lien(&a.source, &tmp, &a.finale, a.remplace, d),
            Nature::Renomme => disque::renomme(&a.source, &a.finale, a.remplace),
            Nature::Dossier => {
                fs::create_dir(&a.finale)?;
                // FAT n'a pas de droits.
                let _ = disque::droits_du_dossier(&a.source, &a.finale);
                if d && let Some(p) = a.finale.parent() {
                    // Avant d'effacer quoi que ce soit, le dossier d'accueil doit exister pour de bon.
                    let _ = disque::fixe_le_dossier(p);
                }
                Ok(())
            }
            Nature::Rempli => {
                if let Some(h) = &a.habit {
                    disque::habille(&a.finale, h)?;
                }
                self.vide_la_source(a)
            }
            Nature::Verse => self.vide_la_source(a),
        }
    }

    /// Un dossier déplacé s'efface une fois vide. Ce qui a été laissé de côté le retient.
    fn vide_la_source(&self, a: &Action) -> io::Result<()> {
        if self.deplace() {
            disque::efface_dossier_vide(&a.source)?;
        }
        Ok(())
    }
}

/// Le premier nom libre.
fn libre(finale: &Path, dossier: bool, f: fn(&OsStr, bool, u32) -> std::ffi::OsString) -> PathBuf {
    let nom = finale.file_name().unwrap_or_default();
    (1..)
        .map(|n| finale.with_file_name(f(nom, dossier, n)))
        .find(|p| fs::symlink_metadata(p).is_err())
        .unwrap_or_else(|| finale.into())
}

fn meme_place(source: &Path, finale: &Path) -> bool {
    match (disque::identite(source), disque::identite(finale)) {
        (Ok(a), Ok(b)) => {
            a == b && source.parent().is_some() && {
                let d = |p: &Path| p.parent().and_then(|p| disque::identite_du_dossier(p).ok());
                d(source) == d(finale)
            }
        }
        _ => false,
    }
}
