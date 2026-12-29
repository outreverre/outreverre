//! Lit une propriété de beaucoup de fichiers, pour trier dessus.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::RecvTimeoutError,
    },
    time::{Duration, Instant},
};

use outreverre_core::{Propriete, Valeur, liste::Id};
use outreverre_ipc::{DemandeProprietes, Proprietes};

use crate::{hote::Hote, texte::cle_de_tri};

/// Hôtes au travail en même temps : assez pour un disque rapide, sans prendre tout le processeur.
const HOTES: usize = 4;
/// Fichiers en attente qui justifient un hôte de plus.
const CHARGE: usize = 50;
/// Au-delà, le fichier est tenu pour illisible.
const PATIENCE: Duration = Duration::from_secs(8);
/// Délai pour s'apercevoir que plus personne n'attend.
const REGARD: Duration = Duration::from_millis(100);
/// Un titre plus long ne départage plus rien.
const LONG: usize = 200;

pub(crate) type Lue = (Id, i64, Valeur);
/// Appelée depuis un autre fil à chaque réponse.
pub(crate) type Previens = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Partage {
    demandes: Mutex<VecDeque<(Id, i64, PathBuf)>>,
    lues: Mutex<Vec<Lue>>,
    arret: AtomicBool,
}

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Des hôtes qui lisent la même propriété. Le lâcher les tue.
pub(crate) struct Valeurs {
    pub(crate) propriete: Propriete,
    /// Réponses encore attendues.
    pub(crate) attendues: usize,
    partage: Arc<Partage>,
    previens: Previens,
}

impl Drop for Valeurs {
    fn drop(&mut self) {
        self.partage.arret.store(true, Relaxed);
    }
}

impl Valeurs {
    pub(crate) fn new(propriete: Propriete, previens: Previens) -> Self {
        Self {
            propriete,
            attendues: 0,
            partage: Arc::default(),
            previens,
        }
    }

    pub(crate) fn demande(&mut self, hote: &Path, v: Vec<(Id, i64, PathBuf)>) {
        let fils = v.len().div_ceil(CHARGE).min(HOTES);
        self.attendues += v.len();
        verrou(&self.partage.demandes).extend(v);
        for _ in 0..fils {
            let (p, hote) = (Arc::clone(&self.partage), hote.to_owned());
            let (propriete, previens) = (self.propriete, Arc::clone(&self.previens));
            // Le fil finit avec la file : au repos, il ne reste ni fil ni hôte.
            std::thread::spawn(move || travaille(&p, &hote, propriete, &*previens));
        }
    }

    pub(crate) fn recolte(&mut self) -> Vec<Lue> {
        let v = std::mem::take(&mut *verrou(&self.partage.lues));
        self.attendues = self.attendues.saturating_sub(v.len());
        v
    }
}

fn travaille(p: &Partage, programme: &Path, propriete: Propriete, previens: &dyn Fn()) {
    let mut hote: Option<Hote<Proprietes>> = None;
    while !p.arret.load(Relaxed) {
        let Some((id, modifie, chemin)) = verrou(&p.demandes).pop_front() else {
            return;
        };
        if hote.is_none() {
            hote = Hote::lance(programme, Some("cles"), Proprietes::lit, || ()).ok();
        }
        let d = DemandeProprietes {
            adresse: chemin.to_string_lossy().into_owned(),
            noms: vec![propriete.nom().into()],
        };
        let lue = hote.as_mut().and_then(|h| {
            d.ecrit(&mut h.entree).ok()?;
            attend(h, &p.arret)
        });
        if lue.is_none() {
            // Planté ou figé : le prochain fichier aura un hôte neuf.
            hote = None;
        }
        let texte: String = lue
            .and_then(|l| l.0.into_iter().next())
            .unwrap_or_default()
            .chars()
            .take(LONG)
            .collect();
        let large: Vec<u16> = texte.encode_utf16().collect();
        let v = Valeur {
            cle: cle_de_tri(&large),
            texte: texte.into(),
        };
        verrou(&p.lues).push((id, modifie, v));
        previens();
    }
}

fn attend(h: &Hote<Proprietes>, arret: &AtomicBool) -> Option<Proprietes> {
    let depart = Instant::now();
    loop {
        match h.messages.recv_timeout(REGARD) {
            Ok(r) => return r.ok(),
            Err(RecvTimeoutError::Timeout)
                if !arret.load(Relaxed) && depart.elapsed() < PATIENCE => {}
            Err(_) => return None,
        }
    }
}
