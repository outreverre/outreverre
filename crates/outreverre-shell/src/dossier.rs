//! Un dossier ouvert : un fil le lit, le trie, le suit, et publie des listes prêtes à montrer.

use std::{
    ffi::OsString,
    os::windows::{ffi::OsStringExt, io::AsRawHandle},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use outreverre_core::{Adresse, Cle, Entree, Groupes, Liste, Modele, Tri, Valeur};
use windows::Win32::{
    Foundation::{HANDLE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        IO::CancelSynchronousIo,
        Threading::{INFINITE, WaitForMultipleObjects},
    },
};

use crate::{
    hote::{self, Catalogue},
    lecture::{Lecteur, Nouvelles, Poignee, Suivi, explique},
    texte::maintenant,
    valeurs::Valeurs,
};

/// Délai entre deux publications pendant une lecture longue ou une rafale de changements.
const CADENCE: Duration = Duration::from_millis(150);
/// Attente après un premier changement, pour en regrouper d'autres.
const GROUPE: Duration = Duration::from_millis(30);
/// Délai entre deux publications quand les propriétés du tri arrivent une à une. Plus court, les
/// lignes bougeraient sans cesse sous les yeux.
const ARRIVAGE: Duration = Duration::from_millis(600);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Etat {
    /// La lecture continue, la liste est partielle.
    EnCours,
    Pret,
    /// Tout est lu, mais ce volume ne signale pas ses changements.
    NonSuivi,
    /// Illisible, ou disparu. Le message vient de Windows.
    Erreur(String),
}

#[derive(Debug, Clone)]
pub struct Vue {
    pub liste: Arc<Liste>,
    /// Vides si les groupes ne sont pas demandés.
    pub groupes: Arc<Groupes>,
    pub etat: Etat,
    /// Fichiers dont la propriété qui sert au tri reste à lire.
    pub a_lire: usize,
}

#[derive(Debug, Default)]
struct Demandes {
    tri: Option<Tri>,
    filtre: Option<String>,
    caches: Option<bool>,
    groupe: Option<bool>,
    relire: bool,
}

#[derive(Debug)]
struct Partage {
    demandes: Mutex<Demandes>,
    reveil: Poignee,
    arret: AtomicBool,
}

/// Un dossier suivi par son fil. Le lâcher arrête le fil sans l'attendre.
#[derive(Debug)]
pub struct Dossier {
    partage: Arc<Partage>,
    fil: JoinHandle<()>,
}

impl Dossier {
    /// Ouvre un dossier. `publie` est appelée depuis le fil de lecture.
    ///
    /// # Errors
    /// Si Windows ne peut créer ni l'événement ni le fil. Un dossier illisible, lui, se voit dans
    /// [`Etat::Erreur`].
    pub fn ouvre(
        source: impl Into<Source>,
        tri: Tri,
        caches: bool,
        publie: impl Fn(Vue) + Send + 'static,
    ) -> std::io::Result<Self> {
        let partage = Arc::new(Partage {
            demandes: Mutex::default(),
            reveil: Poignee::evenement(false)?,
            arret: AtomicBool::new(false),
        });
        let p = Arc::clone(&partage);
        let source = source.into();
        let fil = std::thread::Builder::new()
            .name("dossier".into())
            .spawn(move || {
                Fil {
                    valeurs: None,
                    modele: Modele::new(tri, caches),
                    tri,
                    groupe: false,
                    partage: p,
                    publie,
                    derniere: None,
                }
                .tourne(&source);
            })?;
        Ok(Self { partage, fil })
    }

    fn demande(&self, f: impl FnOnce(&mut Demandes)) {
        f(&mut self
            .partage
            .demandes
            .lock()
            .unwrap_or_else(PoisonError::into_inner));
        self.partage.reveil.signale();
    }

    pub fn trie(&self, tri: Tri) {
        self.demande(|d| d.tri = Some(tri));
    }

    pub fn filtre(&self, texte: String) {
        self.demande(|d| d.filtre = Some(texte));
    }

    pub fn montre_les_caches(&self, oui: bool) {
        self.demande(|d| d.caches = Some(oui));
    }

    /// Coupe ou non la liste en groupes, selon la clé du tri.
    pub fn groupe(&self, oui: bool) {
        self.demande(|d| d.groupe = Some(oui));
    }

    /// Relit tout, comme `F5`.
    pub fn relit(&self) {
        self.demande(|d| d.relire = true);
    }
}

impl Drop for Dossier {
    fn drop(&mut self) {
        self.partage.arret.store(true, Relaxed);
        self.partage.reveil.signale();
        // SAFETY: descripteur du fil, vivant tant que `fil` l'est. Débloque un disque réseau muet ;
        // sans lecture en cours, l'appel échoue et c'est sans conséquence.
        unsafe {
            let _ = CancelSynchronousIo(HANDLE(self.fil.as_raw_handle()));
        }
    }
}

/// D'où vient une liste.
#[derive(Debug, Clone)]
pub enum Source {
    Disque {
        chemin: PathBuf,
        /// Lit les propriétés des fichiers, si le tri en demande une.
        hote: PathBuf,
    },
    /// Un lieu du Shell, lu par le programme `hote`.
    Shell { hote: PathBuf, adresse: String },
}

impl From<PathBuf> for Source {
    fn from(p: PathBuf) -> Self {
        Self::Disque {
            chemin: p,
            hote: hote::programme(),
        }
    }
}

impl Source {
    fn lecture(&self) -> Result<Lecture, String> {
        match self {
            Self::Disque { chemin, .. } => Lecteur::new(chemin)
                .map(Lecture::Disque)
                .map_err(|e| explique(&e)),
            Self::Shell { hote, adresse } => Catalogue::new(hote, adresse).map(Lecture::Shell),
        }
    }

    /// À prendre avant de lire, pour ne rien manquer. Un lieu du Shell donne le sien après.
    fn veille(&self) -> Option<Veille> {
        match self {
            Self::Disque { chemin, .. } => Suivi::new(chemin).ok().map(Veille::Disque),
            Self::Shell { .. } => None,
        }
    }

    fn hote(&self) -> &Path {
        match self {
            Self::Disque { hote, .. } | Self::Shell { hote, .. } => hote,
        }
    }

    /// Le fichier d'un élément. Rien si le lire obligerait à le transférer.
    fn fichier(&self, e: &Entree) -> Option<PathBuf> {
        if e.est_en_ligne() {
            return None;
        }
        match (&e.adresse, self) {
            (Some(Adresse::Disque(p)), _) => Some(PathBuf::from(&**p)),
            (None, Self::Disque { chemin, .. }) => Some(chemin.join(match &e.brut {
                Some(b) => OsString::from_wide(b),
                None => OsString::from(&*e.nom),
            })),
            _ => None,
        }
    }
}

/// Ce qui signale les changements d'un lieu.
enum Veille {
    Disque(Suivi),
    Shell(Catalogue),
}

impl Veille {
    fn evenement(&self) -> HANDLE {
        match self {
            Self::Disque(s) => s.evenement.0,
            Self::Shell(c) => c.evenement.0,
        }
    }

    fn recolte(&mut self) -> Result<Nouvelles, ()> {
        match self {
            Self::Disque(s) => s.recolte().map_err(|_| ()),
            Self::Shell(c) => Ok(if c.change()? {
                Nouvelles::ARelire
            } else {
                Nouvelles::Rien
            }),
        }
    }
}

enum Lecture {
    Disque(Lecteur),
    Shell(Catalogue),
}

impl Lecture {
    /// Le prochain lot. Vide si un lieu lent n'a encore rien rendu.
    fn suite(&mut self) -> Result<Option<Vec<Entree>>, String> {
        match self {
            Self::Disque(l) => l.suite().map_err(|e| explique(&e)),
            Self::Shell(c) => c.suite(CADENCE),
        }
    }

    /// L'hôte qui a tout lu continue de surveiller.
    fn veille(self) -> Option<Veille> {
        match self {
            Self::Disque(_) => None,
            Self::Shell(c) => Some(Veille::Shell(c)),
        }
    }
}

fn pret(suivi: Option<&Veille>) -> Etat {
    if suivi.is_some() {
        Etat::Pret
    } else {
        Etat::NonSuivi
    }
}

struct Fil<F> {
    valeurs: Option<Valeurs>,
    modele: Modele,
    tri: Tri,
    groupe: bool,
    partage: Arc<Partage>,
    publie: F,
    derniere: Option<Instant>,
}

impl<F: Fn(Vue)> Fil<F> {
    fn arret(&self) -> bool {
        self.partage.arret.load(Relaxed)
    }

    fn montre(&mut self, etat: Etat) {
        if self.arret() {
            return;
        }
        let liste = Arc::new(self.modele.liste());
        let groupes = if self.groupe {
            let (maintenant, decalage) = maintenant();
            let valeur = |id| self.modele.valeur(id);
            Groupes::new(&liste, self.tri.cle, valeur, maintenant, decalage)
        } else {
            Groupes::default()
        };
        (self.publie)(Vue {
            liste,
            groupes: Arc::new(groupes),
            etat,
            a_lire: self.valeurs.as_ref().map_or(0, |v| v.attendues),
        });
        self.derniere = Some(Instant::now());
    }

    fn trop_tot(&self) -> bool {
        self.derniere.is_some_and(|t| t.elapsed() < CADENCE)
    }

    /// Prend les demandes de la fenêtre. Rend « changé » et « à relire ».
    fn obeit(&mut self) -> (bool, bool) {
        let d = std::mem::take(
            &mut *self
                .partage
                .demandes
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        let change =
            d.tri.is_some() || d.filtre.is_some() || d.caches.is_some() || d.groupe.is_some();
        if let Some(t) = d.tri {
            self.modele.trie(t);
            self.tri = t;
        }
        if let Some(f) = d.filtre {
            self.modele.filtre(&f);
        }
        if let Some(c) = d.caches {
            self.modele.montre_les_caches(c);
        }
        self.groupe = d.groupe.unwrap_or(self.groupe);
        (change, d.relire)
    }

    /// Fait lire les propriétés qui manquent au tri.
    fn cherche_valeurs(&mut self, source: &Source) {
        let Cle::Propriete(p) = self.tri.cle else {
            self.valeurs = None;
            return;
        };
        if self.valeurs.as_ref().is_none_or(|v| v.propriete != p) {
            let partage = Arc::clone(&self.partage);
            self.valeurs = Some(Valeurs::new(p, Arc::new(move || partage.reveil.signale())));
        }
        let mut a_lire = Vec::new();
        for (id, e) in self.modele.manquantes() {
            match source.fichier(&e) {
                Some(p) => a_lire.push((id, e.modifie, p)),
                None => self.modele.recoit(id, e.modifie, Valeur::default()),
            }
        }
        if let Some(v) = self.valeurs.as_mut().filter(|_| !a_lire.is_empty()) {
            v.demande(source.hote(), a_lire);
        }
    }

    /// Range les propriétés arrivées. Rend l'heure de les montrer, s'il y en a.
    fn range_valeurs(&mut self) -> Option<Instant> {
        let v = self.valeurs.as_mut()?;
        let lues = v.recolte();
        if lues.is_empty() {
            return None;
        }
        let fini = v.attendues == 0;
        for (id, modifie, v) in lues {
            self.modele.recoit(id, modifie, v);
        }
        let maintenant = Instant::now();
        Some(match self.derniere {
            Some(d) if !fini => maintenant.max(d + ARRIVAGE),
            _ => maintenant,
        })
    }

    /// Première lecture : montre le premier lot tout de suite, puis à cadence fixe.
    fn lit(&mut self, source: &Source) -> Result<Option<Veille>, String> {
        let mut lecteur = source.lecture()?;
        while let Some(lot) = lecteur.suite()? {
            let vide = lot.is_empty();
            lot.into_iter().for_each(|e| self.modele.ajoute(e));
            if self.arret() {
                break;
            }
            let (change, _) = self.obeit();
            if change || (!vide && !self.trop_tot()) {
                self.montre(Etat::EnCours);
            }
        }
        Ok(lecteur.veille())
    }

    fn relit(&mut self, source: &Source, etat: &Etat) -> Result<Option<Veille>, String> {
        let mut lecteur = source.lecture()?;
        let mut tout = Vec::new();
        while let Some(lot) = lecteur.suite()? {
            tout.extend(lot);
            if self.arret() {
                return Ok(None);
            }
            // Un lieu lent se relit en plusieurs secondes : la fenêtre n'attend pas.
            if self.obeit().0 {
                self.montre(etat.clone());
            }
        }
        self.modele.remplace(tout);
        Ok(lecteur.veille())
    }

    fn tourne(mut self, source: &Source) {
        let mut suivi = source.veille();
        let mut etat = match self.lit(source) {
            Err(e) => Etat::Erreur(e),
            Ok(v) => {
                suivi = suivi.or(v);
                pret(suivi.as_ref())
            }
        };
        self.cherche_valeurs(source);
        self.montre(etat.clone());

        // Échéance de la prochaine publication, quand des changements attendent.
        let mut echeance: Option<Instant> = None;
        let mut a_relire = false;
        while !self.arret() {
            let mut attendus = vec![self.partage.reveil.0];
            attendus.extend(suivi.as_ref().map(Veille::evenement));
            let delai = echeance.map_or(INFINITE, |e| {
                e.saturating_duration_since(Instant::now()).as_millis() as u32
            });
            // SAFETY: événements possédés par ce fil et par le partage, vivants pendant l'attente.
            let r = unsafe { WaitForMultipleObjects(&attendus, false, delai) };
            if r == WAIT_FAILED {
                return;
            }
            if r == WAIT_OBJECT_0 {
                let (change, relire) = self.obeit();
                if relire {
                    // Un dossier revenu, ou un volume muet : on retente aussi le suivi.
                    suivi = suivi.or_else(|| source.veille());
                    a_relire = true;
                    echeance = Some(Instant::now());
                }
                if change {
                    self.cherche_valeurs(source);
                    self.montre(etat.clone());
                }
                if let Some(t) = self.range_valeurs() {
                    echeance = Some(echeance.map_or(t, |e| e.min(t)));
                }
            } else if r != WAIT_TIMEOUT
                && let Some(s) = suivi.as_mut()
            {
                match s.recolte() {
                    Ok(Nouvelles::Rien) => continue,
                    Ok(Nouvelles::Changements(v)) => {
                        v.into_iter().for_each(|c| self.modele.applique(c));
                    }
                    Ok(Nouvelles::ARelire) => a_relire = true,
                    Err(()) => {
                        if let Some(Veille::Shell(_)) = suivi.take()
                            && etat == Etat::Pret
                        {
                            // L'hôte est tombé : ce qui est montré reste bon, sans suite.
                            etat = Etat::NonSuivi;
                            self.montre(etat.clone());
                            continue;
                        }
                        // Dossier supprimé ou disque retiré. La relecture dira lequel.
                        a_relire = true;
                    }
                }
                echeance.get_or_insert_with(|| {
                    let bientot = Instant::now() + GROUPE;
                    self.derniere.map_or(bientot, |d| bientot.max(d + CADENCE))
                });
            }
            if echeance.is_some_and(|e| e <= Instant::now()) {
                echeance = None;
                if std::mem::take(&mut a_relire) {
                    etat = match self.relit(source, &etat) {
                        Err(e) => {
                            self.modele.remplace(Vec::new());
                            Etat::Erreur(e)
                        }
                        Ok(v) => {
                            // Un lieu du Shell relu change de gardien.
                            suivi = v.or(suivi);
                            pret(suivi.as_ref())
                        }
                    };
                }
                self.cherche_valeurs(source);
                self.montre(etat.clone());
            }
        }
    }
}
