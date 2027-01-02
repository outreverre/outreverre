//! La vitre : une fenêtre à nous, posée juste sous une fenêtre transparente, qui montre en
//! direct ce qui se trouve derrière, avec des bords qui réfractent (ADR 0013).
//!
//! Tout se passe sur un fil à part et sur la carte graphique. Aucune image n'est enregistrée ni
//! envoyée ; seul un pixel, la couleur moyenne, revient au processeur pour choisir l'ambiance.

#![cfg(windows)]
#![allow(unsafe_code)]

#[cfg(test)]
mod apercu;
mod derriere;
mod fil;
mod gpu;

use std::{
    fmt,
    sync::{Arc, Mutex, PoisonError},
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::Threading::{CreateEventW, SetEvent},
    },
    core::Error,
};

/// Ce que la vitre apprend à la fenêtre qu'elle porte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Avis {
    /// La première image est à l'écran : la fenêtre peut devenir transparente.
    Prete { clair: bool },
    /// Ce qui est derrière est devenu clair, ou sombre.
    Ambiance { clair: bool },
    /// La capture ou la carte graphique a échoué : la fenêtre doit se passer de vitre.
    Perdue,
}

/// Zone de la fenêtre, à adoucir pour qu'on y lise du texte. En pixels à 100 %, depuis chaque bord.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Reglage {
    pub gauche: f32,
    pub haut: f32,
    pub droite: f32,
    pub bas: f32,
    /// Écart type du flou. Zéro : net partout.
    pub flou: f32,
}

/// Événement Windows, partagé entre les fils.
pub(crate) struct Reveil(pub(crate) HANDLE);

// SAFETY: un événement Windows s'utilise depuis n'importe quel fil.
unsafe impl Send for Reveil {}
// SAFETY: idem.
unsafe impl Sync for Reveil {}

impl Reveil {
    fn new() -> Result<Self, Error> {
        // SAFETY: sans pointeur.
        unsafe { CreateEventW(None, false, false, None) }.map(Self)
    }

    pub(crate) fn sonne(&self) {
        // SAFETY: l'événement vit autant que `self`.
        let _ = unsafe { SetEvent(self.0) };
    }
}

impl Drop for Reveil {
    fn drop(&mut self) {
        // SAFETY: fermé une fois, quand plus personne ne le tient.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub(crate) struct Partage {
    pub(crate) reveil: Reveil,
    pub(crate) etat: Mutex<Etat>,
}

#[derive(Clone, Copy)]
pub(crate) struct Etat {
    pub(crate) reglage: Reglage,
    pub(crate) fini: bool,
}

/// La vitre se retire quand on la lâche.
pub struct Vitre(Arc<Partage>);

impl fmt::Debug for Vitre {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Vitre")
    }
}

impl Vitre {
    /// Pose une vitre sous `fenetre`, un `HWND`. `avis` est appelé depuis le fil de la vitre.
    ///
    /// # Errors
    ///
    /// Windows a refusé un événement ou un fil.
    pub fn new(
        fenetre: isize,
        reglage: Reglage,
        avis: impl Fn(Avis) + Send + 'static,
    ) -> std::io::Result<Self> {
        let p = Arc::new(Partage {
            reveil: Reveil::new().map_err(std::io::Error::other)?,
            etat: Mutex::new(Etat {
                reglage,
                fini: false,
            }),
        });
        let q = p.clone();
        std::thread::Builder::new()
            .name("vitre".into())
            .spawn(move || {
                if fil::tourne(fenetre, &q, &avis).is_err() {
                    avis(Avis::Perdue);
                }
            })?;
        Ok(Self(p))
    }

    pub fn regle(&self, reglage: Reglage) {
        self.change(|e| e.reglage = reglage);
    }

    fn change(&self, f: impl FnOnce(&mut Etat)) {
        f(&mut self.0.etat.lock().unwrap_or_else(PoisonError::into_inner));
        self.0.reveil.sonne();
    }
}

impl Drop for Vitre {
    fn drop(&mut self) {
        self.change(|e| e.fini = true);
    }
}
