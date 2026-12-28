//! Où aller, et comment ouvrir un fichier. Ces appels peuvent durer : jamais sur le fil d'interface.

use std::path::{Path, PathBuf};

use windows::{
    Win32::{
        Foundation::HWND,
        Storage::FileSystem::{GetDiskFreeSpaceExW, GetLogicalDrives, GetVolumeInformationW},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
            Environment::ExpandEnvironmentStringsW,
        },
        UI::{
            Shell::{
                FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music,
                FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_Videos, IShellItem, KF_FLAG_DEFAULT,
                SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC, SHCreateItemFromParsingName,
                SHELLEXECUTEINFOW, SHGetKnownFolderPath, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
                ShellExecuteExW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{GUID, PCWSTR, PWSTR, Result, w},
};

use crate::{
    lecture::explique,
    texte::{chemin_large, large},
};

/// Un endroit que la fenêtre sait montrer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lieu {
    /// La liste des disques.
    CePc,
    Dossier(PathBuf),
}

impl Lieu {
    /// Le lieu au-dessus. Rien au-dessus de Ce PC.
    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        match self {
            Self::CePc => None,
            Self::Dossier(p) => Some(
                p.parent()
                    .map_or(Self::CePc, |p| Self::Dossier(p.to_owned())),
            ),
        }
    }

    /// Chaque étape depuis Ce PC, avec son nom affiché.
    #[must_use]
    pub fn etapes(&self) -> Vec<(String, Self)> {
        let mut v = Vec::new();
        let mut ici = Some(self.clone());
        while let Some(l) = ici {
            ici = l.parent();
            v.push((l.nom(), l));
        }
        v.reverse();
        v
    }

    #[must_use]
    pub fn nom(&self) -> String {
        match self {
            Self::CePc => "Ce PC".into(),
            Self::Dossier(p) => p.file_name().map_or_else(
                || p.display().to_string().trim_end_matches('\\').to_owned(),
                |n| n.to_string_lossy().into_owned(),
            ),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Disque {
    pub racine: PathBuf,
    pub nom: String,
    pub libre: u64,
    pub total: u64,
}

/// Les disques qui portent une lettre. Un lecteur sans support reste listé, sans taille.
#[must_use]
pub fn disques() -> Vec<Disque> {
    // SAFETY: aucun paramètre.
    let masque = unsafe { GetLogicalDrives() };
    (b'A'..=b'Z')
        .enumerate()
        .filter(|(i, _)| masque >> i & 1 == 1)
        .map(|(_, c)| {
            let racine = format!("{}:\\", c as char);
            let l = large(&racine);
            let (mut libre, mut total, mut nom) = (0, 0, [0_u16; 261]);
            // SAFETY: racine terminée par zéro, sorties locales.
            unsafe {
                let _ = GetDiskFreeSpaceExW(
                    PCWSTR(l.as_ptr()),
                    Some(&mut libre),
                    Some(&mut total),
                    None,
                );
                let _ = GetVolumeInformationW(
                    PCWSTR(l.as_ptr()),
                    Some(&mut nom),
                    None,
                    None,
                    None,
                    None,
                );
            }
            let nom: Vec<u16> = nom.into_iter().take_while(|&u| u != 0).collect();
            let nom = if nom.is_empty() {
                "Disque local".into()
            } else {
                String::from_utf16_lossy(&nom)
            };
            Disque {
                nom: format!("{nom} ({}:)", c as char),
                racine: racine.into(),
                libre,
                total,
            }
        })
        .collect()
}

/// Prend un texte alloué par COM et le libère.
fn prends(p: PWSTR) -> String {
    // SAFETY: chaîne terminée par zéro, allouée par COM, copiée puis libérée une fois.
    unsafe {
        let s = String::from_utf16_lossy(p.as_wide());
        CoTaskMemFree(Some(p.0.cast()));
        s
    }
}

/// Dossiers personnels existants : nom traduit par Windows, et chemin.
#[must_use]
pub fn dossiers_personnels() -> Vec<(String, PathBuf)> {
    let connus: [&GUID; 7] = [
        &FOLDERID_Profile,
        &FOLDERID_Desktop,
        &FOLDERID_Documents,
        &FOLDERID_Downloads,
        &FOLDERID_Pictures,
        &FOLDERID_Music,
        &FOLDERID_Videos,
    ];
    avec_com(|| {
        connus
            .into_iter()
            .filter_map(|id| {
                // SAFETY: GUID statique, chaîne rendue libérée par `prends`.
                let p = prends(unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.ok()?);
                let l = large(&p);
                // SAFETY: chemin terminé par zéro, COM ouvert par `avec_com`.
                let nom = unsafe {
                    SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(l.as_ptr()), None)
                        .and_then(|i| i.GetDisplayName(SIGDN_NORMALDISPLAY))
                        .map(prends)
                };
                Some((nom.unwrap_or_else(|_| p.clone()), PathBuf::from(p)))
            })
            .collect()
    })
}

/// Exécute `f` avec COM ouvert sur ce fil.
fn avec_com<T>(f: impl FnOnce() -> T) -> T {
    // SAFETY: fermé seulement si l'ouverture a réussi, après la fin de `f`.
    unsafe {
        let ouvert = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let r = f();
        if ouvert {
            CoUninitialize();
        }
        r
    }
}

/// Ce que désigne un texte saisi dans la barre d'adresse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cible {
    Lieu(Lieu),
    Fichier(PathBuf),
}

/// Comprend un chemin, relatif à `ici` ou non, une variable d'environnement, ou `shell:…`.
///
/// # Errors
/// Le message de Windows si le texte ne désigne rien.
pub fn comprend(texte: &str, ici: &Lieu) -> std::result::Result<Cible, String> {
    let texte = texte.trim().trim_matches('"');
    if texte.is_empty() || texte.eq_ignore_ascii_case("ce pc") {
        return Ok(Cible::Lieu(Lieu::CePc));
    }
    let texte = developpe(texte);
    let chemin = match (texte.strip_suffix(':'), ici) {
        // « C: » seul veut dire la racine, pas le dossier courant du disque.
        (Some(l), _) if l.len() == 1 => PathBuf::from(format!("{l}:\\")),
        (_, Lieu::Dossier(d)) if !texte.contains(':') => d.join(&texte),
        _ => PathBuf::from(&texte),
    };
    // `absolute` résout « .. » sans suivre les liens.
    if chemin.is_absolute() {
        let chemin = std::path::absolute(&chemin).unwrap_or(chemin);
        let propre = PathBuf::from(chemin.components().as_path());
        return match std::fs::metadata(&propre) {
            Ok(m) if m.is_dir() => Ok(Cible::Lieu(Lieu::Dossier(propre))),
            Ok(_) => Ok(Cible::Fichier(propre)),
            Err(e) => Err(explique(&windows::core::Error::from(e))),
        };
    }
    let demande = large(&texte);
    avec_com(|| -> Result<Cible> {
        // SAFETY: texte terminé par zéro, COM ouvert par `avec_com`.
        let p = unsafe {
            let i: IShellItem = SHCreateItemFromParsingName(PCWSTR(demande.as_ptr()), None)?;
            prends(i.GetDisplayName(SIGDN_FILESYSPATH)?)
        };
        let p = PathBuf::from(p);
        Ok(if p.is_dir() {
            Cible::Lieu(Lieu::Dossier(p))
        } else {
            Cible::Fichier(p)
        })
    })
    .map_err(|e| explique(&e))
}

fn developpe(texte: &str) -> String {
    let l = large(texte);
    let mut sortie = vec![0_u16; 32 * 1024];
    // SAFETY: entrée terminée par zéro, sortie portée par sa tranche.
    let n = unsafe { ExpandEnvironmentStringsW(PCWSTR(l.as_ptr()), Some(&mut sortie)) } as usize;
    match n.checked_sub(1).and_then(|n| sortie.get(..n)) {
        Some(s) => String::from_utf16_lossy(s),
        None => texte.to_owned(),
    }
}

/// Ouvre un fichier avec son application, ou le dialogue « Ouvrir avec » si le type est inconnu.
///
/// # Errors
/// Le message de Windows. Une annulation par l'utilisateur en est une aussi.
pub fn ouvre(fichier: &Path) -> std::result::Result<(), String> {
    // Les applications ne comprennent pas toutes le préfixe des chemins longs.
    let l = if fichier.as_os_str().len() < 250 {
        large(&fichier.to_string_lossy())
    } else {
        chemin_large(fichier)
    };
    let dossier = fichier
        .parent()
        .map(|p| large(&p.to_string_lossy()))
        .unwrap_or_else(|| vec![0]);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // NOASYNC : ce fil se termine juste après.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_INVOKEIDLIST,
        hwnd: HWND::default(),
        lpVerb: w!(""),
        lpFile: PCWSTR(l.as_ptr()),
        lpDirectory: PCWSTR(dossier.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    info.lpVerb = PCWSTR::null();
    // SAFETY: structure complète, chaînes vivantes pendant l'appel, COM ouvert par `avec_com`.
    avec_com(|| unsafe { ShellExecuteExW(&mut info) }).map_err(|e| explique(&e))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn etapes_d_un_chemin() {
        let noms = |p: &str| -> Vec<String> {
            let l = Lieu::Dossier(p.into());
            l.etapes().into_iter().map(|(n, _)| n).collect()
        };
        assert_eq!(noms(r"C:\a\b"), ["Ce PC", "C:", "a", "b"]);
        assert_eq!(noms(r"\\srv\part\x"), ["Ce PC", r"\\srv\part", "x"]);
    }

    #[test]
    fn saisies() {
        let win = Lieu::Dossier(PathBuf::from(std::env::var_os("SystemRoot").unwrap()));
        let lieu = |t: &str, ici: &Lieu| comprend(t, ici);
        assert_eq!(
            lieu("%SystemRoot%", &Lieu::CePc),
            Ok(Cible::Lieu(win.clone()))
        );
        assert_eq!(
            lieu("System32\\..", &win).map(|_| ()),
            Ok(()),
            "chemin relatif"
        );
        assert_eq!(lieu("", &win), Ok(Cible::Lieu(Lieu::CePc)));
        assert!(matches!(lieu("notepad.exe", &win), Ok(Cible::Fichier(_))));
        assert!(matches!(
            lieu("shell:Windows", &Lieu::CePc),
            Ok(Cible::Lieu(_))
        ));
        assert!(lieu(r"C:\n'existe pas", &win).is_err());
        assert!(lieu("shell:n'existe pas", &win).is_err());
    }

    #[test]
    fn disques_et_dossiers() {
        assert!(disques().iter().any(|d| d.total > 0));
        assert!(!dossiers_personnels().is_empty());
    }
}
