//! Prototype jetable (a) de la phase 0 : le verre en HLSL.
//!
//! `cargo run --release -p prototype-verre -- <dossier>` écrit les captures et `mesures.txt`.
#![cfg_attr(windows, allow(unsafe_code))]

#[cfg(windows)]
mod banc;
#[cfg(windows)]
mod gpu;
#[cfg(windows)]
mod scene;

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let sortie = std::env::args_os()
        .nth(1)
        .map_or_else(|| "docs/ADR/0002-verre".into(), std::path::PathBuf::from);
    let r = banc::lance(&sortie)?;
    println!("{r}");
    std::fs::write(sortie.join("mesures.txt"), r)?;
    Ok(())
}

#[cfg(not(windows))]
fn main() {}
