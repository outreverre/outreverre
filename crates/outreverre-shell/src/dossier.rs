//! Un dossier ouvert : un fil le lit, le trie, le suit, et publie des listes prêtes à montrer.

use std::{
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use outreverre_core::{Liste, Modele, Tri};
use windows::Win32::{
    Foundation::{HANDLE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        IO::CancelSynchronousIo,
        Threading::{INFINITE, WaitForMultipleObjects},
    },
};

use crate::lecture::{Lecteur, Nouvelles, Poignee, Suivi, explique};

/// Délai entre deux publications pendant une lecture longue ou une rafale de changements.
const CADENCE: Duration = Duration::from_millis(150);
/// Attente après un premier changement, pour en regrouper d'autres.
const GROUPE: Duration = Duration::from_millis(30);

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
    pub etat: Etat,
}

#[derive(Debug, Default)]
struct Demandes {
    tri: Option<Tri>,
    filtre: Option<String>,
    caches: Option<bool>,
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
        chemin: PathBuf,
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
        let fil = std::thread::Builder::new()
            .name("dossier".into())
            .spawn(move || {
                Fil {
                    modele: Modele::new(tri, caches),
                    partage: p,
                    publie,
                    derniere: None,
                }
                .tourne(&chemin);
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

struct Fil<F> {
    modele: Modele,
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
        (self.publie)(Vue {
            liste: Arc::new(self.modele.liste()),
            etat,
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
        let change = d.tri.is_some() || d.filtre.is_some() || d.caches.is_some();
        if let Some(t) = d.tri {
            self.modele.trie(t);
        }
        if let Some(f) = d.filtre {
            self.modele.filtre(&f);
        }
        if let Some(c) = d.caches {
            self.modele.montre_les_caches(c);
        }
        (change, d.relire)
    }

    /// Première lecture : montre le premier lot tout de suite, puis à cadence fixe.
    fn lit(&mut self, chemin: &Path) -> windows::core::Result<()> {
        let mut lecteur = Lecteur::new(chemin)?;
        while let Some(lot) = lecteur.suite()? {
            lot.into_iter().for_each(|e| self.modele.ajoute(e));
            if self.arret() {
                break;
            }
            let (change, _) = self.obeit();
            if change || !self.trop_tot() {
                self.montre(Etat::EnCours);
            }
        }
        Ok(())
    }

    fn relit(&mut self, chemin: &Path) -> windows::core::Result<()> {
        let mut lecteur = Lecteur::new(chemin)?;
        let mut tout = Vec::new();
        while let Some(lot) = lecteur.suite()? {
            tout.extend(lot);
            if self.arret() {
                return Ok(());
            }
        }
        self.modele.remplace(tout);
        Ok(())
    }

    fn tourne(mut self, chemin: &Path) {
        let mut suivi = Suivi::new(chemin).ok();
        let mut etat = match self.lit(chemin) {
            Err(e) => Etat::Erreur(explique(&e)),
            Ok(()) if suivi.is_some() => Etat::Pret,
            Ok(()) => Etat::NonSuivi,
        };
        self.montre(etat.clone());

        // Échéance de la prochaine publication, quand des changements attendent.
        let mut echeance: Option<Instant> = None;
        let mut a_relire = false;
        while !self.arret() {
            let mut attendus = vec![self.partage.reveil.0];
            attendus.extend(suivi.as_ref().map(|s| s.evenement.0));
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
                    suivi = suivi.or_else(|| Suivi::new(chemin).ok());
                    a_relire = true;
                    echeance = Some(Instant::now());
                }
                if change {
                    self.montre(etat.clone());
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
                    Err(_) => {
                        // Dossier supprimé ou disque retiré. La relecture dira lequel.
                        suivi = None;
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
                    etat = match self.relit(chemin) {
                        Err(e) => {
                            self.modele.remplace(Vec::new());
                            Etat::Erreur(explique(&e))
                        }
                        Ok(()) if suivi.is_some() => Etat::Pret,
                        Ok(()) => Etat::NonSuivi,
                    };
                }
                self.montre(etat.clone());
            }
        }
    }
}
