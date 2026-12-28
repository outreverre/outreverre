//! Espace de noms du Shell, COM, vignettes, fenêtres, tâches.

#![cfg(windows)]
#![allow(unsafe_code)]

pub mod dossier;
pub mod images;
mod lecture;
pub mod lieux;
pub mod texte;

pub use dossier::{Dossier, Etat, Vue};
pub use lieux::Lieu;
