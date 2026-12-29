//! Où aller, et comment ouvrir un fichier. Ces appels peuvent durer : jamais sur le fil d'interface.

use std::path::{Component, Path, PathBuf, Prefix};

use outreverre_ipc::Element;

use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        Storage::FileSystem::{
            FILE_ATTRIBUTE_NORMAL, GetDiskFreeSpaceExW, GetLogicalDrives, GetVolumeInformationW,
        },
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
            Environment::ExpandEnvironmentStringsW,
        },
        UI::{
            Shell::{
                ASSOCF_NONE, ASSOCSTR_PROGID, AssocQueryStringW, FOLDERID_Desktop,
                FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures,
                FOLDERID_Profile, FOLDERID_Videos, IShellItem, KF_FLAG_DEFAULT,
                SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC, SHCreateItemFromParsingName,
                SHELLEXECUTEINFOW, SHFILEINFOW, SHGFI_TYPENAME, SHGFI_USEFILEATTRIBUTES,
                SHGetFileInfoW, SHGetKnownFolderPath, SIGDN_NORMALDISPLAY, ShellExecuteExW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{GUID, PCWSTR, PWSTR, w},
};

use crate::{
    hote,
    lecture::explique,
    texte::{chemin_large, large},
};

/// « Ce PC », tel que le Shell le nomme.
pub const CE_PC: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
pub const RESEAU: &str = "::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}";
pub const BIBLIOTHEQUES: &str = "::{031E4825-7B94-4DC3-B131-E946B44C8DD5}";

/// Un endroit que la fenêtre sait montrer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lieu {
    /// La liste des disques et des appareils.
    CePc,
    Dossier(PathBuf),
    /// Un lieu que seul le Shell sait lire.
    Virtuel(Box<Virtuel>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Virtuel {
    pub parent: Lieu,
    pub nom: String,
    /// Nom que le Shell comprend.
    pub adresse: String,
}

impl Lieu {
    #[must_use]
    pub fn virtuel(parent: Self, nom: &str, adresse: &str) -> Self {
        Self::Virtuel(Box::new(Virtuel {
            parent,
            nom: nom.into(),
            adresse: adresse.into(),
        }))
    }

    #[must_use]
    pub fn reseau() -> Self {
        Self::virtuel(Self::CePc, "Réseau", RESEAU)
    }

    #[must_use]
    pub fn bibliotheques() -> Self {
        Self::virtuel(Self::CePc, "Bibliothèques", BIBLIOTHEQUES)
    }

    /// Ce qu'on peut taper dans la barre d'adresse pour y revenir.
    #[must_use]
    pub fn adresse(&self) -> String {
        match self {
            Self::CePc => String::new(),
            Self::Dossier(p) => p.display().to_string(),
            Self::Virtuel(v) => v.adresse.clone(),
        }
    }

    /// Le lieu au-dessus. Rien au-dessus de Ce PC.
    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        match self {
            Self::CePc => None,
            Self::Dossier(p) => Some(match (p.parent(), partage(p)) {
                (Some(p), _) => Self::Dossier(p.to_owned()),
                (None, Some((serveur, _))) => {
                    Self::virtuel(Self::reseau(), &serveur, &format!(r"\\{serveur}"))
                }
                (None, None) => Self::CePc,
            }),
            Self::Virtuel(v) => Some(v.parent.clone()),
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
            Self::Dossier(p) => match (p.file_name(), partage(p)) {
                (Some(n), _) => n.to_string_lossy().into_owned(),
                (None, Some((_, nom))) => nom,
                (None, None) => p.display().to_string().trim_end_matches('\\').to_owned(),
            },
            Self::Virtuel(v) => v.nom.clone(),
        }
    }
}

/// Serveur et nom de partage d'un chemin réseau.
fn partage(p: &Path) -> Option<(String, String)> {
    match p.components().next()? {
        Component::Prefix(x) => match x.kind() {
            Prefix::UNC(s, n) => Some((s.to_string_lossy().into(), n.to_string_lossy().into())),
            _ => None,
        },
        _ => None,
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
    /// Un fichier que seul le Shell sait ouvrir.
    Element(String),
}

/// Comprend un chemin, relatif à `ici` ou non, une variable d'environnement, ou `shell:…`.
///
/// # Errors
/// Le message de Windows si le texte ne désigne rien.
pub fn comprend(texte: &str, ici: &Lieu, hote: &Path) -> Result<Cible, String> {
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
        match std::fs::metadata(&propre) {
            Ok(m) if m.is_dir() => return Ok(Cible::Lieu(Lieu::Dossier(propre))),
            Ok(_) => return Ok(Cible::Fichier(propre)),
            // L'intérieur d'une archive, ou un serveur sans partage. Sinon, l'erreur du disque est
            // la plus claire.
            Err(e) => {
                return hote::resout(hote, &texte)
                    .and_then(|c| lieu_de(&c))
                    .map_err(|_| explique(&windows::core::Error::from(e)));
            }
        }
    }
    hote::resout(hote, &texte).and_then(|chaine| lieu_de(&chaine))
}

/// Traduit une chaîne de parents du Shell, le Bureau en tête.
fn lieu_de(chaine: &[Element]) -> Result<Cible, String> {
    let (cible, parents) = match chaine {
        // Le Bureau contient tout : il n'est pas une étape, sauf s'il est le but.
        [seul] => (seul, [].as_slice()),
        [_, parents @ .., cible] => (cible, parents),
        [] => return Err("Ce lieu est introuvable.".into()),
    };
    let suite = |ici: Lieu, e: &Element| {
        if e.sur_disque {
            Lieu::Dossier(PathBuf::from(&e.adresse))
        } else if e.adresse.eq_ignore_ascii_case(CE_PC) {
            Lieu::CePc
        } else {
            Lieu::virtuel(ici, &e.nom, &e.adresse)
        }
    };
    let dossier = cible.attributs & 0x10 != 0;
    // Une archive est un fichier pour Windows, mais un parent pour ce qu'elle contient.
    Ok(match (dossier, cible.sur_disque) {
        (true, _) => Cible::Lieu(suite(parents.iter().fold(Lieu::CePc, suite), cible)),
        (false, true) => Cible::Fichier(PathBuf::from(&cible.adresse)),
        (false, false) => Cible::Element(cible.adresse.clone()),
    })
}

/// L'archive vue comme un lieu, si c'est l'Explorateur que Windows lui associe.
#[must_use]
pub fn archive(fichier: &Path) -> Option<Lieu> {
    let ext = large(&format!(".{}", fichier.extension()?.to_string_lossy()));
    let mut type_ = [0_u16; 128];
    let mut n = type_.len() as u32;
    // SAFETY: extension terminée par zéro, sortie locale de `n` unités.
    unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_PROGID,
            PCWSTR(ext.as_ptr()),
            None,
            Some(PWSTR(type_.as_mut_ptr())),
            &mut n,
        )
    }
    .ok()
    .ok()?;
    let type_: Vec<u16> = type_.into_iter().take_while(|&u| u != 0).collect();
    let type_ = String::from_utf16_lossy(&type_);
    if !matches!(type_.as_str(), "CompressedFolder" | "ArchiveFolder") {
        return None;
    }
    Some(Lieu::virtuel(
        Lieu::Dossier(fichier.parent()?.to_owned()),
        &fichier.file_name()?.to_string_lossy(),
        &fichier.to_string_lossy(),
    ))
}

/// Nom que Windows donne à un type de fichier. Rien s'il n'en a qu'un nom générique.
#[must_use]
pub fn nom_du_type(extension: &str) -> Option<String> {
    let l = large(&format!("x.{extension}"));
    let mut info = SHFILEINFOW::default();
    // SAFETY: nom terminé par zéro, sortie locale. USEFILEATTRIBUTES : aucun fichier n'est ouvert.
    let n = avec_com(|| unsafe {
        SHGetFileInfoW(
            PCWSTR(l.as_ptr()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES,
        )
    });
    let nom: Vec<u16> = info
        .szTypeName
        .into_iter()
        .take_while(|&u| u != 0)
        .collect();
    let nom = String::from_utf16_lossy(&nom);
    // « JPG File », « Fichier JPG » : la fenêtre sait le dire dans sa langue.
    let generique = nom
        .split_whitespace()
        .any(|m| !extension.is_empty() && m.eq_ignore_ascii_case(extension))
        && nom.split_whitespace().count() == 2;
    (n != 0 && !nom.is_empty() && !generique && !extension.is_empty()).then_some(nom)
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
pub fn ouvre(fichier: &Path) -> Result<(), String> {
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
    match avec_com(|| unsafe { ShellExecuteExW(&mut info) }) {
        // Le dialogue « Ouvrir avec » refermé sans choix n'est pas une panne.
        Err(e) if e.code() != ERROR_CANCELLED.to_hresult() => Err(explique(&e)),
        _ => Ok(()),
    }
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
        assert_eq!(
            noms(r"\\srv\part\x"),
            ["Ce PC", "Réseau", "srv", "part", "x"]
        );
    }

    #[test]
    fn saisies() {
        let win = Lieu::Dossier(PathBuf::from(std::env::var_os("SystemRoot").unwrap()));
        let lieu = |t: &str, ici: &Lieu| comprend(t, ici, Path::new(""));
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
        assert!(lieu(r"C:\n'existe pas", &win).is_err());
        assert!(lieu("shell:n'existe pas", &win).is_err());
    }

    #[test]
    fn disques_et_dossiers() {
        assert!(disques().iter().any(|d| d.total > 0));
        assert!(!dossiers_personnels().is_empty());
    }

    #[test]
    fn noms_de_types() {
        assert!(nom_du_type("exe").is_some());
        assert_eq!(nom_du_type("qzx9"), None);
        assert_eq!(nom_du_type(""), None);
    }
}
