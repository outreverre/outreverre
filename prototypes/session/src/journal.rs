//! Journal en clair, une ligne par fait, avec l'heure en millisecondes.

use std::{
    fs::OpenOptions,
    io::Write as _,
    path::Path,
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

static CHEMIN: OnceLock<std::path::PathBuf> = OnceLock::new();

pub(crate) fn ouvre(chemin: &Path) {
    let _ = CHEMIN.set(chemin.to_owned());
}

pub(crate) fn note(texte: &str) {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let ligne = format!("{ms} [{}] {texte}\n", std::process::id());
    if let Some(chemin) = CHEMIN.get()
        && let Ok(mut f) = OpenOptions::new().create(true).append(true).open(chemin)
    {
        let _ = f.write_all(ligne.as_bytes());
    }
    print!("{ligne}");
}
