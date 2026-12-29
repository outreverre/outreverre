//! Noms donnés à ce qui en porte déjà un.

use std::{
    ffi::{OsStr, OsString},
    path::Path,
};

fn insere(nom: &OsStr, dossier: bool, ajout: &str) -> OsString {
    let p = Path::new(nom);
    // Le point d'un dossier ne sépare pas une extension.
    let (base, ext) = match (p.file_stem(), p.extension()) {
        (Some(b), Some(e)) if !dossier => (b, Some(e)),
        _ => (nom, None),
    };
    let mut r = base.to_owned();
    r.push(ajout);
    if let Some(e) = ext {
        r.push(".");
        r.push(e);
    }
    r
}

/// Le `n`-ième nom à essayer pour une copie faite à côté de l'original, comme l'Explorateur.
#[must_use]
pub fn copie(nom: &OsStr, dossier: bool, n: u32) -> OsString {
    match n {
        0 | 1 => insere(nom, dossier, " - Copie"),
        _ => insere(nom, dossier, &format!(" - Copie ({n})")),
    }
}

/// Le `n`-ième nom à essayer pour garder deux éléments qui portent le même.
#[must_use]
pub fn les_deux(nom: &OsStr, dossier: bool, n: u32) -> OsString {
    insere(nom, dossier, &format!(" ({})", n.max(1) + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comme_l_explorateur() {
        let c = |n: &str, d, i| copie(OsStr::new(n), d, i).into_string().unwrap_or_default();
        assert_eq!(c("a.txt", false, 1), "a - Copie.txt");
        assert_eq!(c("a.txt", false, 2), "a - Copie (2).txt");
        assert_eq!(c("v1.2", true, 1), "v1.2 - Copie");
        assert_eq!(c(".gitignore", false, 1), ".gitignore - Copie");
        let d = |n: &str, i| les_deux(OsStr::new(n), false, i).into_string();
        assert_eq!(d("a.tar.gz", 1).as_deref(), Ok("a.tar (2).gz"));
        assert_eq!(d("a", 2).as_deref(), Ok("a (3)"));
    }
}
