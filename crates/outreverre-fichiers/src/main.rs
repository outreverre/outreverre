//! Fenêtres de fichiers.
//!
//! `outreverre-fichiers [dossier] [--sans-focus]`

#![forbid(unsafe_code)]
// Une application, pas une commande : aucune console.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod fenetre;
#[cfg(windows)]
mod saisie;
#[cfg(windows)]
mod theme;

#[cfg(windows)]
fn main() {
    let mut depart = None;
    let mut focus = true;
    for a in std::env::args_os().skip(1) {
        if a == "--sans-focus" {
            focus = false;
        } else {
            // Un chemin relatif part du dossier courant de la commande.
            depart = Some(
                std::path::absolute(&a)
                    .ok()
                    .filter(|p| p.exists())
                    .map_or_else(
                        || a.to_string_lossy().into_owned(),
                        |p| p.display().to_string(),
                    ),
            );
        }
    }
    gpui_platform::application().run(move |cx| fenetre::ouvre(depart, focus, cx));
}

#[cfg(not(windows))]
fn main() {}
