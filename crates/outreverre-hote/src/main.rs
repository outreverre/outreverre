//! Hôte jetable des extensions tierces, une instance par besoin.
//!
//! Les vignettes d'un PDF ou d'une vidéo viennent de code installé par d'autres. Il tourne ici :
//! s'il plante ou se fige, la fenêtre tue ce processus et en relance un.

#![allow(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod images;

#[cfg(windows)]
fn main() {
    // Le tuyau fermé veut dire que la fenêtre n'a plus besoin de nous.
    let _ = images::sert(&mut std::io::stdin().lock(), &mut std::io::stdout().lock());
}

#[cfg(not(windows))]
fn main() {}
