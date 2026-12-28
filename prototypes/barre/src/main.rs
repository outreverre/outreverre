//! Prototype jetable (b) de la phase 0 : une barre GPUI sans activation, une par écran.
//!
//! - `cargo run --release -p prototype-barre` affiche les barres jusqu'au bouton « Quitter ».
//! - `cargo run --release -p prototype-barre -- --essai <dossier>` déroule l'essai et écrit
//!   `mesures.txt` et les captures des barres. L'essai clique sur ses propres barres, après
//!   deux secondes sans saisie, puis remet le pointeur à sa place.
//!
//! - `cargo run --release -p prototype-barre -- --essai-verre <dossier>` pose une fenêtre de
//!   verre sous chaque barre, sur un fond à nous, et écrit `mesures-verre.txt`.
//!
//! La barre se pose au-dessus de celle de l'Explorateur. Elle ne réserve pas d'espace et ne
//! change aucun réglage.
#![cfg_attr(windows, allow(unsafe_code))]

#[cfg(windows)]
mod barre;
#[cfg(windows)]
mod essai;
#[cfg(windows)]
mod verre;
#[cfg(windows)]
mod win;
// Direct3D et ambiances, repris du prototype (a), qui en utilise davantage.
#[cfg(windows)]
#[allow(dead_code)]
#[path = "../../verre/src/gpu.rs"]
mod gpu;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "../../verre/src/scene.rs"]
mod scene;

#[cfg(windows)]
fn main() {
    let mut args = std::env::args_os().skip(1);
    let mode = args.next();
    let avec_verre = mode.as_ref().is_some_and(|a| a == "--essai-verre");
    let essai = (avec_verre || mode.is_some_and(|a| a == "--essai")).then(|| {
        args.next()
            .map_or_else(|| "docs/ADR/0003-barre".into(), std::path::PathBuf::from)
    });
    gpui_platform::application().run(move |cx| {
        cx.spawn(async move |cx| {
            let fini = match essai {
                Some(dossier) if avec_verre => essai::lance_verre(&dossier, cx).await.map(|r| {
                    println!("{r}");
                    true
                }),
                Some(dossier) => essai::lance(&dossier, cx).await.map(|r| {
                    println!("{r}");
                    true
                }),
                None => barre::ouvre_toutes(cx, false).await.and_then(|barres| {
                    for b in &barres {
                        win::finit_fenetre(b.hwnd)?;
                    }
                    Ok(false)
                }),
            };
            match fini {
                Ok(false) => {}
                Ok(true) => cx.update(|cx| cx.quit()),
                Err(e) => {
                    eprintln!("échec : {e}");
                    std::process::exit(1);
                }
            }
        })
        .detach();
    });
}

#[cfg(not(windows))]
fn main() {}
