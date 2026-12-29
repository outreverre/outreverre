//! Prototype jetable (f) : une vitre qui réfracte en direct les fenêtres situées derrière elle.
//!
//! - `cargo run --release -p prototype-vitre` pose une vitre devant tes fenêtres. On la
//!   déplace à la souris ; Échap ou un clic droit la ferme.
//! - `... -- --essai <dossier> [capture|miniatures|rien]` déroule l'essai sur des fenêtres à
//!   nous, posées par-dessus tout le reste, et écrit ses mesures.
//!
//! Rien n'est enregistré ni envoyé : les images des fenêtres restent dans la carte graphique.
#![cfg_attr(windows, allow(unsafe_code))]

#[cfg(windows)]
mod derriere;
#[cfg(windows)]
mod essai;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "../../verre/src/gpu.rs"]
mod gpu;
#[cfg(windows)]
mod miniatures;
#[cfg(windows)]
mod mire;
#[cfg(windows)]
mod vitre;

#[cfg(windows)]
fn main() -> gpu::Res<()> {
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    // SAFETY: premier appel du processus, avant toute fenêtre.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)? };
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("mire") => {
            let m = mire::Mire::lit(args.get(1..).unwrap_or_default());
            mire::tourne(m.ok_or("mire : arguments illisibles")?)
        }
        Some("--essai") => essai::lance(
            args.get(1)
                .map_or("docs/ADR/0013-vitre", String::as_str)
                .as_ref(),
            args.get(2).map_or("capture", String::as_str),
        ),
        _ => vitre::libre(),
    }
}

#[cfg(not(windows))]
fn main() {}
