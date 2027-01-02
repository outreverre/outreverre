//! Suppression définitive. Un lien s'efface lui-même, jamais ce qu'il montre.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    disque,
    journal::{Genre, Ordre},
    moteur::{Bilan, Controle, Echec, Journal, Reaction, Reglages, Suivi},
};

/// Efface pour de bon. L'interface doit l'avoir fait confirmer.
///
/// # Errors
/// Le journal ne peut pas s'écrire, ou un disque entier est demandé. Rien n'a été effacé.
pub fn supprime(
    sources: &[PathBuf],
    r: &Reglages,
    suivi: &mut dyn Suivi,
    controle: &Controle,
) -> io::Result<Bilan> {
    let sources = effacables(sources)?;
    let ordre = Ordre {
        genre: Genre::Suppression,
        sources: sources.clone(),
        vers: PathBuf::new(),
    };
    let (journal, id) = Journal::neuf(&r.journaux, &ordre)?;
    let mut b = Bilan {
        id,
        ..Bilan::default()
    };
    // Vrai une fois le contenu du dossier empilé : il ne reste que lui.
    let mut pile: Vec<(PathBuf, bool)> = sources.into_iter().rev().map(|p| (p, false)).collect();
    while let Some((p, vide)) = pile.pop() {
        if !controle.continue_() {
            b.arretee = true;
            break;
        }
        let r = if vide {
            disque::efface_dossier_vide(&p).map(|_| None)
        } else {
            ouvre_ou_efface(&p)
        };
        match r {
            Ok(None) => {
                b.faits += 1;
                controle.compte();
            }
            Ok(Some(enfants)) => {
                pile.push((p, true));
                pile.extend(enfants.into_iter().map(|e| (e, false)));
            }
            Err(cause) => {
                let e = Echec {
                    source: p.clone(),
                    finale: PathBuf::new(),
                    cause,
                };
                match suivi.echec(&e) {
                    Reaction::Reessaie => pile.push((p, vide)),
                    Reaction::Passe => b.echecs.push(e),
                    // Rien à reprendre ici : ce qui existe encore reste à supprimer.
                    Reaction::Cede => {
                        b.arretee = true;
                        b.cedee = true;
                        break;
                    }
                    Reaction::Arrete => {
                        b.echecs.push(e);
                        b.arretee = true;
                        break;
                    }
                }
            }
        }
    }
    journal.fin()?;
    Ok(b)
}

/// Sort un élément de la Corbeille, vers sa place d'avant.
///
/// Windows y range `$Rxxx`, l'élément, et `$Ixxx`, son ancienne place.
///
/// # Errors
/// La place est prise, son dossier n'existe plus, ou l'adresse n'est pas celle d'un élément jeté.
/// L'élément reste alors dans la Corbeille.
pub fn restaure(ou: &Path, avant: &Path) -> io::Result<()> {
    let nom = ou.file_name().and_then(|n| n.to_str());
    let Some(fin) = nom.and_then(|n| n.strip_prefix("$R")) else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let ou = disque::long(ou)?;
    disque::renomme(&ou, &disque::long(avant)?, false)?;
    // Sans son élément, cette fiche ne montre plus rien. Qu'elle reste n'est pas une perte.
    let _ = disque::efface_element(&ou.with_file_name(format!("$I{fin}")));
    Ok(())
}

/// Les chemins complets, sauf si l'un d'eux est un disque entier.
fn effacables(sources: &[PathBuf]) -> io::Result<Vec<PathBuf>> {
    let v: Vec<PathBuf> = sources
        .iter()
        .map(|p| disque::long(p))
        .collect::<io::Result<_>>()?;
    if v.iter().any(|p| p.file_name().is_none()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Un disque entier ne s'efface pas",
        ));
    }
    Ok(v)
}

/// Le contenu d'un vrai dossier. Tout le reste s'efface sur-le-champ.
fn ouvre_ou_efface(p: &Path) -> io::Result<Option<Vec<PathBuf>>> {
    let m = fs::symlink_metadata(p)?;
    if m.is_dir() && !m.file_type().is_symlink() {
        return fs::read_dir(p)?
            .map(|e| e.map(|e| e.path()))
            .collect::<io::Result<_>>()
            .map(Some);
    }
    disque::efface_element(p).map(|()| None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ne vérifie que la garde : aucun chemin n'est ouvert.
    #[test]
    fn jamais_un_disque_entier() {
        for p in ["Z:\\", "Z:\\a\\..", r"\\?\Z:\", r"\\serveur\partage\"] {
            assert!(effacables(&[p.into()]).is_err(), "{p}");
        }
        assert!(effacables(&["Z:\\a".into()]).is_ok());
    }
}
