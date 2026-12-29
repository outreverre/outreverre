//! Changer de nom, un élément ou toute une série, sans jamais en écraser un.

use std::{
    collections::HashSet,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    disque,
    journal::{Action, Genre, Nature, Note, Ordre},
    moteur::{Journal, Reglages},
};

/// Caractères et noms que Windows réserve.
///
/// # Errors
/// Ce qui ne va pas, à montrer tel quel.
pub fn verifie(nom: &str) -> Result<(), &'static str> {
    let base = nom.split('.').next().unwrap_or_default().trim_end();
    let base = base.to_uppercase();
    let numero = |p: &str| {
        base.strip_prefix(p).is_some_and(|n| {
            n.chars().count() == 1 && n.chars().all(|c| "123456789¹²³".contains(c))
        })
    };
    if nom.trim().is_empty() {
        Err("Il faut un nom")
    } else if nom.chars().any(|c| c < ' ' || r#"\/:*?"<>|"#.contains(c)) {
        Err(r#"Un nom ne contient pas \ / : * ? " < > |"#)
    } else if nom.ends_with(['.', ' ']) {
        Err("Un nom ne finit ni par un point ni par une espace")
    } else if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || numero("COM")
        || numero("LPT")
    {
        Err("Windows réserve ce nom")
    } else if nom.encode_utf16().count() > 255 {
        Err("Ce nom est trop long")
    } else {
        Ok(())
    }
}

/// Donne à chaque élément son nouveau nom, dans son dossier. Des noms peuvent s'échanger.
/// Au premier échec, tout revient comme avant. Rend de quoi annuler, si un nom a changé.
///
/// # Errors
/// Un nom est pris ou demandé deux fois, ou Windows refuse. Rien n'a changé, sauf si le retour
/// échoue aussi : le message le dit.
pub fn renomme(liste: &[(PathBuf, OsString)], r: &Reglages) -> io::Result<Option<String>> {
    let mut paires = Vec::new();
    for (p, nom) in liste {
        let p = disque::long(p)?;
        if p.file_name().is_none() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let finale = p.with_file_name(nom);
        if p != finale {
            paires.push((p, finale));
        }
    }
    let Some(dossier) = paires.first().and_then(|p| p.0.parent()) else {
        return Ok(None);
    };
    let ordre = Ordre {
        genre: Genre::Renommage,
        sources: paires.iter().map(|p| p.0.clone()).collect(),
        vers: dossier.into(),
    };
    let (mut journal, id) = Journal::neuf(&r.journaux, &ordre)?;
    let r = prevoit(&paires, &id).and_then(|v| {
        journal.note_et_inscrit(&Note::Lot(0, v.clone()))?;
        for (i, a) in v.iter().enumerate() {
            let fait = disque::renomme(&a.source, &a.finale, false)
                .and_then(|()| journal.note_et_inscrit(&Note::Fait(i as u64)));
            if let Err(e) = fait {
                // Le geste a pu réussir sans être noté : `defait` regarde le disque.
                defait(v.get(..=i).unwrap_or_default()).map_err(|_| {
                    io::Error::new(e.kind(), format!("{e}. Certains noms n'ont pas pu revenir"))
                })?;
                return Err(e);
            }
        }
        Ok(())
    });
    journal.fin()?;
    r.map(|()| Some(id))
}

fn cle(p: &Path) -> String {
    p.as_os_str().to_string_lossy().to_lowercase()
}

/// Les gestes, dans l'ordre. Un élément qui attend la place d'un autre passe par un nom d'attente.
fn prevoit(paires: &[(PathBuf, PathBuf)], id: &str) -> io::Result<Vec<Action>> {
    let departs: HashSet<_> = paires.iter().map(|p| cle(&p.0)).collect();
    let mut arrivees = HashSet::new();
    let (mut un, mut direct, mut deux) = (Vec::new(), Vec::new(), Vec::new());
    for (i, (source, finale)) in paires.iter().enumerate() {
        if !arrivees.insert(cle(finale)) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Deux éléments auraient le même nom",
            ));
        }
        let meme = cle(source) == cle(finale);
        let attendu = departs.contains(&cle(finale)) && !meme;
        if !attendu && !meme && fs::symlink_metadata(finale).is_ok() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let geste = |source: &Path, finale: &Path| Action {
            nature: Nature::Renomme,
            source: source.into(),
            finale: finale.into(),
            remplace: false,
            habit: None,
        };
        if attendu {
            // Contient le travail de l'utilisateur : jamais l'extension des fichiers que la reprise
            // efface.
            let attente = source.with_file_name(format!("~outreverre-{id}-{i}.nom"));
            un.push(geste(source, &attente));
            deux.push(geste(&attente, finale));
        } else {
            direct.push(geste(source, finale));
        }
    }
    // Les places se libèrent avant de se prendre.
    un.extend(direct);
    un.extend(deux);
    Ok(un)
}

/// Revient en arrière, du dernier geste au premier.
pub(crate) fn defait(gestes: &[Action]) -> io::Result<()> {
    let mut r = Ok(());
    for a in gestes.iter().rev() {
        let la = |p: &Path| fs::symlink_metadata(p).is_ok();
        // Pas encore fait, ou déjà défait. Un simple changement de casse se refait sans dommage.
        if !la(&a.finale) || la(&a.source) && cle(&a.source) != cle(&a.finale) {
            continue;
        }
        if let Err(e) = disque::renomme(&a.finale, &a.source, false) {
            r = Err(e);
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_refuses() {
        for n in [
            "", " ", "a/b", "a:b", "CON", "nul.txt", "com1", "LPT9.x", "a.", "a ", "a\n",
        ] {
            assert!(verifie(n).is_err(), "{n:?}");
        }
        for n in ["a", ".git", "Été 2026.txt", "COM10", "console", "a b"] {
            assert_eq!(verifie(n), Ok(()), "{n:?}");
        }
        assert!(verifie(&"a".repeat(256)).is_err());
    }
}
