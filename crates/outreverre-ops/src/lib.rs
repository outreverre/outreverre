//! Copie, déplacement, suppression, journal, annulation.
//!
//! Deux règles valent partout. Rien ne s'efface tant que sa copie n'est pas écrite, relue et rangée.
//! Rien ne se fait sans avoir été noté avant : voir [`journal`].

pub mod journal;
pub mod nom;

#[cfg(windows)]
mod annule;
#[cfg(windows)]
mod cree;
#[cfg(windows)]
mod disque;
#[cfg(windows)]
mod efface;
#[cfg(windows)]
mod moteur;
#[cfg(windows)]
mod renomme;
#[cfg(windows)]
mod reprise;

#[cfg(windows)]
pub use annule::{Annulation, Retour, annule};
#[cfg(windows)]
pub use cree::{cree_dossier, cree_fichier};
#[cfg(windows)]
pub use efface::{restaure, supprime};
#[cfg(windows)]
pub use renomme::{renomme, verifie};

#[cfg(windows)]
pub use moteur::{Bilan, Choix, Conflit, Controle, Echec, Reaction, Reglages, Suivi, execute};
#[cfg(windows)]
pub use reprise::{Interrompue, interrompue, interrompues};
