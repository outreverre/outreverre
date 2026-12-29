//! Demande images et propriétés à l'hôte, et le remplace s'il plante ou se fige.

use std::{
    io::{self, Read, Write},
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, PoisonError},
    time::Duration,
};

use outreverre_ipc::{DemandeImage, DemandeProprietes, Image, Proprietes};

use crate::hote::Hote;

/// Une question à l'hôte, et la réponse qu'elle attend.
pub trait Demande: Send + 'static {
    /// Sa valeur par défaut veut dire « rien ».
    type Reponse: Default + Send + 'static;
    /// Façon de lancer l'hôte.
    const MODE: Option<&'static str>;
    /// # Errors
    /// Si l'hôte est mort.
    fn ecrit(&self, w: &mut impl Write) -> io::Result<()>;
    /// # Errors
    /// Si l'hôte est mort, ou répond n'importe quoi.
    fn lit(r: &mut impl Read) -> io::Result<Self::Reponse>;
}

impl Demande for DemandeImage {
    type Reponse = Image;
    const MODE: Option<&'static str> = None;
    fn ecrit(&self, w: &mut impl Write) -> io::Result<()> {
        self.ecrit(w)
    }
    fn lit(r: &mut impl Read) -> io::Result<Image> {
        Image::lit(r)
    }
}

impl Demande for DemandeProprietes {
    type Reponse = Proprietes;
    const MODE: Option<&'static str> = Some("proprietes");
    fn ecrit(&self, w: &mut impl Write) -> io::Result<()> {
        self.ecrit(w)
    }
    fn lit(r: &mut impl Read) -> io::Result<Proprietes> {
        Proprietes::lit(r)
    }
}

#[derive(Debug)]
struct File<T, D> {
    demandes: Vec<(T, D)>,
    /// Servie en ce moment : la redemander ferait le travail deux fois.
    en_cours: Option<T>,
    fini: bool,
}

/// Service rendu par l'hôte. Les plus récentes demandes remplacent les anciennes : seul ce qui est à
/// l'écran compte.
#[derive(Debug)]
pub struct Service<T, D> {
    file: Arc<(Mutex<File<T, D>>, Condvar)>,
}

impl<T: Clone + PartialEq + Send + 'static, D: Demande> Service<T, D> {
    /// Au-delà de `patience`, l'extension est tenue pour figée.
    ///
    /// `hote` est le chemin du programme `outreverre-hote`. `rend` est appelée depuis un autre fil,
    /// avec une réponse vide si Windows n'en a pas ou si l'extension a échoué.
    pub fn new(
        hote: PathBuf,
        patience: Duration,
        rend: impl Fn(T, D::Reponse) + Send + 'static,
    ) -> Self {
        let file = Arc::new((
            Mutex::new(File::<T, D> {
                demandes: Vec::new(),
                en_cours: None,
                fini: false,
            }),
            Condvar::new(),
        ));
        let f = Arc::clone(&file);
        std::thread::spawn(move || {
            let mut actuel: Option<Hote<D::Reponse>> = None;
            while let Some((cle, d)) = suivante(&f) {
                if actuel.is_none() {
                    actuel = Hote::lance(&hote, D::MODE, |r| D::lit(r), || ()).ok();
                }
                let r = actuel.as_mut().and_then(|h| {
                    d.ecrit(&mut h.entree).ok()?;
                    h.messages.recv_timeout(patience).ok()?.ok()
                });
                if r.is_none() {
                    // Planté ou figé : `drop` le tue, le prochain fichier aura un hôte neuf.
                    actuel = None;
                }
                rend(cle, r.unwrap_or_default());
            }
        });
        Self { file }
    }

    /// Remplace la file d'attente. La première est servie d'abord.
    pub fn demande(&self, mut demandes: Vec<(T, D)>) {
        demandes.reverse();
        self.change(|f| {
            demandes.retain(|(c, _)| f.en_cours.as_ref() != Some(c));
            f.demandes = demandes;
        });
    }

    fn change(&self, c: impl FnOnce(&mut File<T, D>)) {
        c(&mut self.file.0.lock().unwrap_or_else(PoisonError::into_inner));
        self.file.1.notify_one();
    }
}

impl<T, D> Drop for Service<T, D> {
    fn drop(&mut self) {
        self.file
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .fini = true;
        self.file.1.notify_one();
    }
}

fn suivante<T: Clone, D>(f: &(Mutex<File<T, D>>, Condvar)) -> Option<(T, D)> {
    let mut file = f.0.lock().unwrap_or_else(PoisonError::into_inner);
    loop {
        if file.fini {
            return None;
        }
        if let Some(d) = file.demandes.pop() {
            file.en_cours = Some(d.0.clone());
            return Some(d);
        }
        file.en_cours = None;
        file = f.1.wait(file).unwrap_or_else(PoisonError::into_inner);
    }
}
