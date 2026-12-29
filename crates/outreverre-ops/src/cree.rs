//! Créer un dossier ou un fichier, sous le premier nom libre.

use std::{
    fs::{self, OpenOptions},
    io,
    path::{Path, PathBuf},
};

use crate::{disque, nom, renomme::verifie};

/// Au-delà, ce n'est plus une question de nom pris.
const ESSAIS: u32 = 10_000;

/// Crée un dossier vide. Rend son chemin : le nom reçoit un numéro s'il est déjà pris.
///
/// # Errors
/// Le nom est interdit, ou Windows refuse.
pub fn cree_dossier(parent: &Path, nom: &str) -> io::Result<PathBuf> {
    libre(parent, nom, true, |p| fs::create_dir(p))
}

/// Crée un fichier avec ce contenu, vide le plus souvent. Même règle pour le nom.
///
/// # Errors
/// Le nom est interdit, ou Windows refuse. Un fichier à moitié écrit est retiré.
pub fn cree_fichier(parent: &Path, nom: &str, contenu: &[u8]) -> io::Result<PathBuf> {
    libre(parent, nom, false, |p| {
        let mut f = OpenOptions::new().write(true).create_new(true).open(p)?;
        io::Write::write_all(&mut f, contenu).inspect_err(|_| {
            // Créé à l'instant par nous : `create_new` le garantit.
            let _ = disque::efface_element(p);
        })
    })
}

fn libre(
    parent: &Path,
    nom: &str,
    dossier: bool,
    mut cree: impl FnMut(&Path) -> io::Result<()>,
) -> io::Result<PathBuf> {
    verifie(nom).map_err(|m| io::Error::new(io::ErrorKind::InvalidInput, m))?;
    let long = disque::long(parent)?;
    for n in 0..ESSAIS {
        let nom = match n {
            0 => nom.into(),
            _ => nom::les_deux(nom.as_ref(), dossier, n),
        };
        match cree(&long.join(&nom)) {
            Ok(()) => return Ok(parent.join(nom)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            // Un dossier de ce nom refuse l'accès au lieu de dire qu'il est là.
            Err(_) if fs::symlink_metadata(long.join(&nom)).is_ok() => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}
