//! Espace de noms du Shell, COM, vignettes, fenêtres, tâches.

#![cfg(windows)]
#![allow(unsafe_code)]

pub mod dossier;
pub mod ecran;
pub mod eleve;
pub mod glisser;
pub mod hote;
mod lecture;
pub mod lieux;
pub mod operation;
pub mod presse;
pub mod service;
pub mod texte;
mod valeurs;

pub use dossier::{Dossier, Etat, Source, Vue};
pub use lieux::{Lieu, Virtuel};
