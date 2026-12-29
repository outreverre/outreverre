//! Lieux que seul le Shell sait lire : réseau, téléphones, bibliothèques, archives.

use std::{
    io::{self, Read, Write},
    time::{Duration, Instant},
};

use outreverre_ipc::{Element, Lecture, lit_texte};
use windows::{
    Win32::{
        Foundation::E_FAIL,
        Storage::EnhancedStorage::{
            PKEY_DateModified, PKEY_FileName, PKEY_Home_IsPinned, PKEY_Size,
        },
        System::{
            Com::CoTaskMemFree,
            SystemServices::{SFGAO_FILESYSTEM, SFGAO_FOLDER, SFGAO_HIDDEN, SFGAO_STREAM},
        },
        UI::{
            Shell::{
                BHID_EnumItems, Common::ITEMIDLIST, IEnumShellItems, IShellItem, IShellItem2,
                SEE_MASK_IDLIST, SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC,
                SHCreateItemFromParsingName, SHELLEXECUTEINFOW, SHGetIDListFromObject, SIGDN,
                SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
                ShellExecuteExW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, Interface, PCWSTR, PWSTR, Result, w},
};

use crate::veille;

const CADENCE: Duration = Duration::from_millis(100);
const LOT: usize = 256;
/// Au-delà, la chaîne des parents tourne en rond.
pub(crate) const PROFONDEUR: usize = 256;

const ACCES_RAPIDE: &str = "shell:::{679F85CB-0220-4080-B29B-5540CC05AAB6}";
/// Délai laissé à Windows pour noter une épingle.
const NOTE: Duration = Duration::from_secs(3);

/// Lit le contenu de l'adresse reçue, par lots, puis signale ses changements.
pub(crate) fn liste(entree: &mut impl Read, sortie: &mut impl Write) -> io::Result<()> {
    let adresse = lit_texte(entree)?;
    crate::panne(&adresse);
    let veille = veille::commence(&adresse);
    match enumere(&adresse, |_| true, sortie) {
        Ok(ecrit) => ecrit?,
        Err(e) => return Lecture::Erreur(e.code().0).ecrit(sortie),
    }
    Lecture::Fin.ecrit(sortie)?;
    if veille.is_ok() {
        veille::continue_(sortie)?;
    }
    Ok(())
}

fn est_epingle(i: &IShellItem) -> bool {
    i.cast::<IShellItem2>()
        // SAFETY: appel COM sur un élément vivant.
        .and_then(|i| unsafe { i.GetBool(&PKEY_Home_IsPinned) })
        .is_ok_and(|b| b.as_bool())
}

/// Dossiers épinglés à l'accès rapide de l'Explorateur, dans leur ordre.
pub(crate) fn epingles(sortie: &mut impl Write) -> io::Result<()> {
    match enumere(ACCES_RAPIDE, est_epingle, sortie) {
        Ok(ecrit) => {
            ecrit?;
            Lecture::Fin
        }
        Err(e) => Lecture::Erreur(e.code().0),
    }
    .ecrit(sortie)
}

/// Rend l'élément désigné, précédé de tous ses parents, le Bureau en tête.
pub(crate) fn resout(entree: &mut impl Read, sortie: &mut impl Write) -> io::Result<()> {
    let adresse = lit_texte(entree)?;
    match trouve(&adresse) {
        Err(e) => return Lecture::Erreur(e.code().0).ecrit(sortie),
        Ok(i) => {
            let mut v = Vec::new();
            let mut ici = Some(i);
            while let Some(i) = ici.filter(|_| v.len() < PROFONDEUR) {
                v.push(element(&i));
                // SAFETY: appel COM sur un élément vivant.
                ici = unsafe { i.GetParent() }.ok();
            }
            v.reverse();
            Lecture::Lot(v).ecrit(sortie)?;
        }
    }
    Lecture::Fin.ecrit(sortie)
}

/// Ouvre un élément avec son application, comme un double-clic.
pub(crate) fn ouvre(adresse: &str) -> Result<()> {
    verbe(&trouve(adresse)?, PCWSTR::null())
}

/// L'épingle d'un dossier dans l'accès rapide, s'il y en a une.
fn epingle_de(dossier: &str) -> Result<Option<IShellItem>> {
    let mut trouvee = None;
    let _ = parcourt(ACCES_RAPIDE, |i| {
        // SAFETY: appel COM sur un élément vivant.
        let chemin = unsafe { i.GetDisplayName(SIGDN_FILESYSPATH) }.map(prends);
        if est_epingle(&i) && chemin.is_ok_and(|c| c.to_lowercase() == dossier.to_lowercase()) {
            trouvee = Some(i);
        }
        Ok(())
    })?;
    Ok(trouvee)
}

/// Épingle un dossier à l'accès rapide, ou l'en retire, comme le menu de l'Explorateur.
pub(crate) fn epingle(dossier: &str, oui: bool) -> Result<()> {
    // Le même verbe défait parfois ce qu'il a fait : on regarde d'abord.
    match (epingle_de(dossier)?, oui) {
        (None, true) => verbe(&trouve(dossier)?, w!("pintohome"))?,
        (Some(i), false) => verbe(&i, w!("unpinfromhome"))?,
        _ => return Ok(()),
    }
    let depart = Instant::now();
    while epingle_de(dossier)?.is_some() != oui {
        if depart.elapsed() > NOTE {
            return Err(E_FAIL.into());
        }
        std::thread::sleep(CADENCE);
    }
    Ok(())
}

/// Exécute un verbe du Shell. Sans nom, celui du double-clic.
fn verbe(i: &IShellItem, nom: PCWSTR) -> Result<()> {
    // SAFETY: la liste d'identifiants vit jusqu'à la fin de l'appel, puis est libérée une fois.
    unsafe {
        let liste: *mut ITEMIDLIST = SHGetIDListFromObject(i)?;
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            // Un verbe d'extension ne se trouve que par le menu de l'élément.
            fMask: SEE_MASK_NOASYNC
                | if nom.is_null() {
                    SEE_MASK_IDLIST
                } else {
                    SEE_MASK_INVOKEIDLIST
                },
            lpVerb: nom,
            lpIDList: liste.cast(),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        let r = ShellExecuteExW(&mut info);
        CoTaskMemFree(Some(liste.cast()));
        r
    }
}

pub(crate) fn trouve(adresse: &str) -> Result<IShellItem> {
    // SAFETY: chaîne terminée par zéro, COM ouvert par `main`.
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(adresse), None) }
}

fn enumere(
    adresse: &str,
    garde: impl Fn(&IShellItem) -> bool,
    sortie: &mut impl Write,
) -> Result<io::Result<()>> {
    let mut lot = Vec::new();
    let mut depart = Instant::now();
    let r = parcourt(adresse, |i| {
        if garde(&i) {
            lot.push(element(&i));
        }
        if lot.len() >= LOT || depart.elapsed() > CADENCE {
            Lecture::Lot(std::mem::take(&mut lot)).ecrit(sortie)?;
            depart = Instant::now();
        }
        Ok(())
    })?;
    Ok(r.and_then(|()| Lecture::Lot(lot).ecrit(sortie)))
}

/// Appelle `f` sur chaque élément d'un lieu, jusqu'à la première erreur de `f`.
fn parcourt(
    adresse: &str,
    mut f: impl FnMut(IShellItem) -> io::Result<()>,
) -> Result<io::Result<()>> {
    // SAFETY: appels COM sur des objets vivants.
    let suite: IEnumShellItems = unsafe { trouve(adresse)?.BindToHandler(None, &BHID_EnumItems)? };
    loop {
        let mut un = [None];
        // SAFETY: une place, et le nombre rendu n'est pas demandé.
        let r = unsafe { suite.Next(&mut un, None) };
        let [Some(i)] = un else {
            // La fin est un succès sans élément.
            r?;
            return Ok(Ok(()));
        };
        if let Err(e) = f(i) {
            return Ok(Err(e));
        }
    }
}

fn element(i: &IShellItem) -> Element {
    // SAFETY: appels COM sur un élément vivant, chaînes libérées par `prends`.
    unsafe {
        let a = i
            .GetAttributes(SFGAO_FOLDER | SFGAO_STREAM | SFGAO_FILESYSTEM | SFGAO_HIDDEN)
            .unwrap_or_default();
        let nom = |s: SIGDN| i.GetDisplayName(s).ok().map(prends);
        let i2 = i.cast::<IShellItem2>().ok();
        // Une archive est à la fois un dossier et un fichier : ici, un fichier.
        let dossier = a.contains(SFGAO_FOLDER) && !a.contains(SFGAO_STREAM);
        let chemin = a
            .contains(SFGAO_FILESYSTEM)
            .then(|| nom(SIGDN_FILESYSPATH))
            .flatten();
        // Le nom affiché perd son extension quand Windows les cache.
        let complet = i2
            .as_ref()
            .filter(|_| !dossier)
            .and_then(|i| i.GetString(&PKEY_FileName).ok())
            .map(prends)
            .filter(|n| !n.is_empty());
        Element {
            nom: complet
                .or_else(|| nom(SIGDN_NORMALDISPLAY))
                .unwrap_or_default(),
            sur_disque: chemin.is_some(),
            adresse: chemin
                .or_else(|| nom(SIGDN_DESKTOPABSOLUTEPARSING))
                .unwrap_or_default(),
            taille: i2
                .as_ref()
                .filter(|_| !dossier)
                .and_then(|i| i.GetUInt64(&PKEY_Size).ok())
                .unwrap_or(0),
            modifie: i2
                .as_ref()
                .and_then(|i| i.GetFileTime(&PKEY_DateModified).ok())
                .map_or(0, |t| {
                    i64::from(t.dwHighDateTime) << 32 | i64::from(t.dwLowDateTime)
                }),
            attributs: if dossier { 0x10 } else { 0 }
                | if a.contains(SFGAO_HIDDEN) { 0x2 } else { 0 },
        }
    }
}

/// Prend un texte alloué par COM et le libère.
pub(crate) fn prends(p: PWSTR) -> String {
    // SAFETY: chaîne terminée par zéro, allouée par COM, copiée puis libérée une fois.
    unsafe {
        let s = String::from_utf16_lossy(p.as_wide());
        CoTaskMemFree(Some(p.0.cast()));
        s
    }
}
