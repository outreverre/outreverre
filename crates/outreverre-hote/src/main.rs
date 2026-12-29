//! Hôte jetable des extensions tierces, une instance par besoin.
//!
//! Les vignettes d'un PDF ou le contenu d'un téléphone passent par du code installé par d'autres.
//! Il tourne ici : s'il plante ou se fige, la fenêtre tue ce processus et en relance un.

#![allow(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod corbeille;
#[cfg(windows)]
mod fond;
#[cfg(windows)]
mod images;
#[cfg(windows)]
mod lieux;
#[cfg(windows)]
mod proprietes;
#[cfg(windows)]
mod veille;

#[cfg(windows)]
fn main() {
    use windows::Win32::System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
        Diagnostics::Debug::{
            SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SEM_NOOPENFILEERRORBOX, SetErrorMode,
        },
    };

    // SAFETY: réglages de ce processus, avant tout autre appel. Aucune boîte d'erreur ne doit
    // s'afficher pour une extension qui plante, ni pour un lecteur vide.
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let mut arguments = std::env::args().skip(1);
    let (entree, sortie) = (&mut std::io::stdin().lock(), &mut std::io::stdout().lock());
    // Un tuyau fermé veut dire que la fenêtre n'a plus besoin de nous.
    let _ = match arguments.next().as_deref() {
        Some("liste") => lieux::liste(entree, sortie),
        Some("epingles") => lieux::epingles(sortie),
        Some("fond") => fond::prepare(entree, sortie),
        Some("proprietes") => proprietes::sert(entree, sortie, proprietes::affiche),
        Some("cles") => proprietes::sert(entree, sortie, proprietes::brute),
        Some("jette") => corbeille::jette(entree, sortie),
        Some("resout") => lieux::resout(entree, sortie),
        Some(ordre @ ("ouvre" | "avec" | "epingle" | "detache")) => {
            let adresse = arguments.next().unwrap_or_default();
            let r = match ordre {
                "epingle" => lieux::epingle(&adresse, true),
                "detache" => lieux::epingle(&adresse, false),
                "avec" => lieux::ouvre_avec(&adresse),
                _ => lieux::ouvre(&adresse),
            };
            std::process::exit(r.err().map_or(0, |e| e.code().0));
        }
        _ => images::sert(entree, sortie),
    };
}

#[cfg(not(windows))]
fn main() {}

/// Pannes provoquées, pour les tests seulement.
#[cfg(windows)]
fn panne(_demande: &str) {
    #[cfg(debug_assertions)]
    match _demande {
        "?plante" => std::process::abort(),
        "?fige" => std::thread::sleep(std::time::Duration::from_secs(3600)),
        _ => {}
    }
}
