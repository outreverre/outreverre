//! Ce qu'une coupure a laissé : le nettoyer, puis finir ou oublier.

use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};

use crate::{
    disque,
    journal::{Action, Genre, Nature, Note, Ordre, lit},
    moteur::{Bilan, Controle, Journal, Moteur, Reglages, Suivi, temporaire},
    renomme::defait,
};

/// Une opération coupée. Ses fichiers temporaires sont déjà effacés.
#[derive(Debug)]
pub struct Interrompue {
    ordre: Ordre,
    id: String,
    rang: u64,
    faits: u64,
    /// Changements de nom ou gestes d'un retour, dans l'ordre, avec leur rang.
    gestes: Vec<(u64, Action)>,
    /// Gestes d'un retour déjà notés comme faits.
    finis: HashSet<u64>,
    pret: bool,
    connus: HashMap<std::path::PathBuf, Action>,
    journal: File,
}

/// Les opérations coupées, sauf celles qu'un autre processus est en train de faire.
///
/// # Errors
/// Le dossier des journaux ne se lit pas.
pub fn interrompues(journaux: &Path) -> io::Result<Vec<Interrompue>> {
    let suite = match fs::read_dir(journaux) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut v = Vec::new();
    for f in suite {
        let p = f?.path();
        if p.extension().is_some_and(|e| e == "jnl")
            // Ouvert ailleurs : cette opération est vivante.
            && let Ok(f) = Journal::seul(&mut OpenOptions::new()).open(&p)
            && let Some(i) = Interrompue::lit(f)?
        {
            v.push(i);
        }
    }
    Ok(v)
}

/// L'opération coupée qui porte cet identifiant. Rien si elle est finie.
///
/// # Errors
/// Son journal n'existe pas, ou quelqu'un la fait en ce moment.
pub fn interrompue(journaux: &Path, id: &str) -> io::Result<Option<Interrompue>> {
    let p = journaux.join(format!("{id}.jnl"));
    Interrompue::lit(Journal::seul(&mut OpenOptions::new()).open(p)?)
}

impl Interrompue {
    fn lit(mut f: File) -> io::Result<Option<Self>> {
        let mut t = Vec::new();
        f.read_to_end(&mut t)?;
        let (notes, sain) = lit(&t);
        let mut notes = notes.into_iter();
        let Some(Note::Debut { id, ordre }) = notes.next() else {
            // Coupée avant d'avoir rien fait.
            return Ok(None);
        };
        let (mut rang, mut faits) = (0, 0);
        let mut connus = HashMap::new();
        let mut restes = HashMap::new();
        let mut gestes = Vec::new();
        let mut finis = HashSet::new();
        let mut pret = false;
        for n in notes {
            match n {
                Note::Fin => return Ok(None),
                Note::Fait(r) => {
                    faits += 1;
                    restes.remove(&r);
                    finis.insert(r);
                }
                Note::Propre => restes.clear(),
                Note::Pret => pret = true,
                Note::Lot(premier, lot) => {
                    for (r, a) in (premier..).zip(lot) {
                        rang = rang.max(r.saturating_add(1));
                        if matches!(a.nature, Nature::Fichier | Nature::Lien) {
                            restes.insert(r, temporaire(&id, r, &a.finale));
                        }
                        if matches!(ordre.genre, Genre::Renommage | Genre::Retour) {
                            gestes.push((r, a.clone()));
                        }
                        // La fin d'un dossier ne dit rien de plus que son début.
                        if !matches!(a.nature, Nature::Rempli | Nature::Verse) {
                            connus.insert(a.source.clone(), a);
                        }
                    }
                }
                Note::Debut { .. } => {}
            }
        }
        f.set_len(sain as u64)?;
        f.seek(SeekFrom::End(0))?;
        for t in restes.values() {
            disque::efface_temporaire(t)?;
        }
        f.write_all(&Note::Propre.code())?;
        Ok(Some(Self {
            ordre,
            id,
            rang,
            faits,
            gestes,
            finis,
            pret,
            connus,
            journal: f,
        }))
    }

    #[must_use]
    pub fn ordre(&self) -> &Ordre {
        &self.ordre
    }

    /// Gestes terminés avant la coupure.
    #[must_use]
    pub fn faits(&self) -> u64 {
        self.faits
    }

    /// Termine l'opération. Un changement de noms revient au contraire à ceux d'avant : une série
    /// coupée au milieu n'a pas de sens. Une suppression s'arrête là.
    ///
    /// # Errors
    /// Comme [`crate::execute`].
    pub fn reprend(
        self,
        r: &Reglages,
        suivi: &mut dyn Suivi,
        controle: &Controle,
    ) -> io::Result<Bilan> {
        let j = Journal::suite(self.journal);
        match self.ordre.genre {
            Genre::Copie | Genre::Deplacement => {}
            Genre::Renommage => {
                let v: Vec<_> = self.gestes.into_iter().map(|g| g.1).collect();
                defait(&v)?;
                j.fin()?;
                return Ok(Bilan::default());
            }
            Genre::Suppression => {
                j.fin()?;
                return Ok(Bilan::default());
            }
            Genre::Retour => {
                let mut v = Vec::new();
                for (rang, a) in self.gestes {
                    if self.pret && !self.finis.contains(&rang) && reste(&a)? {
                        v.push((rang, a));
                    }
                }
                return Moteur::new(j, self.id, self.rang, HashMap::new(), r, suivi, controle)
                    .poursuit(v);
            }
        }
        Moteur::new(j, self.id, self.rang, self.connus, r, suivi, controle).va(&self.ordre)
    }

    /// Laisse tout en l'état : ce qui est copié l'est, le reste n'a pas bougé.
    ///
    /// # Errors
    /// Le journal ne peut pas s'écrire.
    pub fn oublie(self) -> io::Result<()> {
        Journal::suite(self.journal).fin()
    }
}

/// Ce geste d'un retour coupé est-il encore à faire ? Sa note a pu se perdre.
fn reste(a: &Action) -> io::Result<bool> {
    let la = |p: &Path| fs::symlink_metadata(p);
    let Ok(source) = la(&a.source) else {
        if let (Nature::Rempli, Some(h)) = (a.nature, &a.habit) {
            disque::habille(&a.finale, h)?;
        }
        // Un dossier à recréer se recrée même si son modèle est parti.
        return Ok(a.nature == Nature::Dossier && la(&a.finale).is_err());
    };
    // Rangé, mais sa source n'était pas encore effacée.
    if a.nature == Nature::Fichier && disque::deja_la(&source, &a.finale) {
        return disque::acheve(&a.source, &a.finale).map(|fini| !fini);
    }
    Ok(true)
}
