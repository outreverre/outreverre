//! Modèle pur, sans appel Windows, testable sous Linux.

#![forbid(unsafe_code)]

pub mod entree;
pub mod groupe;
pub mod historique;
pub mod liste;
pub mod selection;

pub use entree::{Adresse, Cle, Entree, Sens, Tri};
pub use groupe::{Groupe, Groupes, Ligne};
pub use historique::Historique;
pub use liste::{Changement, Liste, Modele};
pub use selection::Selection;
