//! Demande icônes et vignettes à l'hôte, et le remplace s'il plante ou se fige.

use std::{
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, PoisonError},
    time::Duration,
};

use outreverre_ipc::{DemandeImage, Image};

use crate::hote::Hote;

#[derive(Debug)]
struct File<T> {
    demandes: Vec<(T, DemandeImage)>,
    /// Servie en ce moment : la redemander ferait le travail deux fois.
    en_cours: Option<T>,
    fini: bool,
}

/// Service d'images. Les plus récentes demandes remplacent les anciennes : seul ce qui est à
/// l'écran compte.
#[derive(Debug)]
pub struct Images<T> {
    file: Arc<(Mutex<File<T>>, Condvar)>,
}

impl<T: Clone + PartialEq + Send + 'static> Images<T> {
    /// Au-delà de `patience`, l'extension est tenue pour figée.
    ///
    /// `hote` est le chemin du programme `outreverre-hote`. `rend` est appelée depuis un autre fil,
    /// avec une image vide si Windows n'en a pas ou si l'extension a échoué.
    pub fn new(
        hote: PathBuf,
        patience: Duration,
        rend: impl Fn(T, Image) + Send + 'static,
    ) -> Self {
        let file = Arc::new((
            Mutex::new(File {
                demandes: Vec::new(),
                en_cours: None,
                fini: false,
            }),
            Condvar::new(),
        ));
        let f = Arc::clone(&file);
        std::thread::spawn(move || {
            let mut actuel: Option<Hote<Image>> = None;
            while let Some((cle, d)) = suivante(&f) {
                if actuel.is_none() {
                    actuel = Hote::lance(&hote, None, Image::lit).ok();
                }
                let image = actuel.as_mut().and_then(|h| {
                    d.ecrit(&mut h.entree).ok()?;
                    h.messages.recv_timeout(patience).ok()?.ok()
                });
                if image.is_none() {
                    // Planté ou figé : `drop` le tue, le prochain fichier aura un hôte neuf.
                    actuel = None;
                }
                rend(cle, image.unwrap_or_default());
            }
        });
        Self { file }
    }

    /// Remplace la file d'attente. La première est servie d'abord.
    pub fn demande(&self, mut demandes: Vec<(T, DemandeImage)>) {
        demandes.reverse();
        self.change(|f| {
            demandes.retain(|(c, _)| f.en_cours.as_ref() != Some(c));
            f.demandes = demandes;
        });
    }

    fn change(&self, c: impl FnOnce(&mut File<T>)) {
        c(&mut self.file.0.lock().unwrap_or_else(PoisonError::into_inner));
        self.file.1.notify_one();
    }
}

impl<T> Drop for Images<T> {
    fn drop(&mut self) {
        self.file
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .fini = true;
        self.file.1.notify_one();
    }
}

fn suivante<T: Clone>(f: &(Mutex<File<T>>, Condvar)) -> Option<(T, DemandeImage)> {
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
