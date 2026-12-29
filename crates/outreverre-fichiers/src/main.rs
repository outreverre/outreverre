//! Fenêtres de fichiers.
//!
//! `outreverre-fichiers [dossier] [--sans-focus]`
//!
//! Sans dossier, rouvre les onglets de la dernière fois.

#![forbid(unsafe_code)]
// Une application, pas une commande : aucune console.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod colonnes;
#[cfg(windows)]
mod fenetre;
#[cfg(windows)]
mod icones;
#[cfg(windows)]
mod memoire;
#[cfg(windows)]
mod onglet;
#[cfg(windows)]
mod reserve;
#[cfg(windows)]
mod saisie;
#[cfg(windows)]
mod theme;
#[cfg(windows)]
mod types;
#[cfg(windows)]
mod verre;

#[cfg(windows)]
fn main() {
    use fenetre::Depart;

    let mut adresse = None;
    let mut focus = true;
    for a in std::env::args_os().skip(1) {
        if a == "--sans-focus" {
            focus = false;
            continue;
        }
        // Un chemin relatif part du dossier courant de la commande.
        let absolu = std::path::absolute(&a).ok().filter(|p| p.exists());
        adresse = Some(match absolu {
            Some(p) => p.display().to_string(),
            None => a.to_string_lossy().into_owned(),
        });
    }
    let depart = match (adresse, memoire::fichier()) {
        (None, Some(f)) => {
            let (onglets, courant) = memoire::lit(&f);
            Depart::Onglets(onglets, courant, f)
        }
        (a, _) => Depart::Adresse(a),
    };
    gpui_platform::application().run(move |cx| fenetre::ouvre(depart, focus, cx));
}

#[cfg(not(windows))]
fn main() {}
