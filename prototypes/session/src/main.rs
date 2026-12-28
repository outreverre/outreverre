//! Prototypes jetables (c), (d) et (e). À lancer seulement dans la machine virtuelle d'essai.
//!
//! - `barre <journal> [--plante <ms>] [--cachee]` : reçoit les icônes ; peut planter ou ne rien
//!   afficher, pour l'essai (e).
//! - `garde <journal> [options de la barre]` : le shell de la session, qui surveille la barre.
//! - `active <journal> <identifiant>` : ouvre une application UWP.
#![allow(unsafe_code)]
// Un shell n'ouvre pas de console.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod barre;
#[cfg(windows)]
mod garde;
#[cfg(windows)]
mod journal;
#[cfg(windows)]
mod uwp;
#[cfg(any(windows, test))]
mod zone;

#[cfg(windows)]
fn main() {
    use std::time::Duration;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let [mode, chemin, reste @ ..] = args.as_slice() else {
        eprintln!("usage : barre|garde|active <journal> [options]");
        std::process::exit(2);
    };
    journal::ouvre(std::path::Path::new(chemin));
    match mode.as_str() {
        "garde" => {
            let mut a = vec!["barre".to_owned(), chemin.clone()];
            a.extend_from_slice(reste);
            garde::surveille(&a);
        }
        "barre" => {
            if reste.iter().any(|a| a == "--cachee") {
                journal::note("BARRE bloquée exprès, sans fenêtre");
                std::thread::sleep(Duration::from_secs(3600));
            }
            let nombre = |nom: &str| {
                let n = reste.iter().position(|a| a == nom)?;
                reste.get(n + 1)?.parse::<u32>().ok()
            };
            if let Some(p) = nombre("--parent") {
                garde::surveille_le_surveillant(p);
            }
            let ms = nombre("--plante").map(u64::from);
            if let Some(ms) = ms {
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(ms));
                    journal::note("BARRE plante exprès");
                    std::process::abort();
                });
            }
            if let Err(e) = barre::lance() {
                journal::note(&format!("BARRE échec : {e}"));
                std::process::exit(1);
            }
        }
        "active" => {
            let id = reste.first().map_or("", String::as_str);
            match uwp::active(id) {
                Ok(p) => journal::note(&format!("UWP {id} : ouverte, processus {p}")),
                Err(e) => journal::note(&format!("UWP {id} : ÉCHEC {e}")),
            }
        }
        autre => {
            eprintln!("mode inconnu : {autre}");
            std::process::exit(2);
        }
    }
}

#[cfg(not(windows))]
fn main() {}
