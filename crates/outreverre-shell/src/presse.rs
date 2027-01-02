//! Fichiers dans le presse-papiers, sous la forme que comprennent l'Explorateur et les autres.

use std::{
    ffi::OsString,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
                OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{CF_HDROP, DROPEFFECT_COPY, DROPEFFECT_MOVE},
        },
        UI::Shell::{CFSTR_PREFERREDDROPEFFECT, DragQueryFileW, HDROP},
    },
    core::{Error, Result},
};

/// Un autre programme tient souvent le presse-papiers quelques millisecondes.
const ESSAIS: u32 = 20;
const ATTENTE: Duration = Duration::from_millis(10);
/// `DROPFILES` : décalage des noms, point, zone, puis noms en UTF-16.
const TETE: usize = 20;

/// Des fichiers copiés ou coupés.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fichiers {
    pub chemins: Vec<PathBuf>,
    pub coupe: bool,
    /// Change à chaque contenu nouveau du presse-papiers.
    pub numero: u32,
}

struct Ouvert;

impl Ouvert {
    fn new() -> Result<Self> {
        let mut reste = ESSAIS;
        loop {
            // SAFETY: sans fenêtre propriétaire ; refermé par `Drop`, sur le même fil.
            match unsafe { OpenClipboard(None) } {
                Ok(()) => return Ok(Self),
                Err(e) if reste == 0 => return Err(e),
                Err(_) => {
                    reste -= 1;
                    std::thread::sleep(ATTENTE);
                }
            }
        }
    }
}

impl Drop for Ouvert {
    fn drop(&mut self) {
        // SAFETY: ouvert par nous, sur ce fil.
        let _ = unsafe { CloseClipboard() };
    }
}

fn effet() -> u32 {
    // SAFETY: nom constant terminé par zéro.
    unsafe { RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT) }
}

fn numero() -> u32 {
    // SAFETY: simple lecture.
    unsafe { GetClipboardSequenceNumber() }
}

/// `DROPFILES`, puis chaque chemin et son zéro, puis un zéro de plus.
pub(crate) fn liste(chemins: &[PathBuf]) -> Vec<u8> {
    let mut t = vec![0; TETE];
    t.splice(0..4, (TETE as u32).to_le_bytes());
    t.splice(16..20, 1_u32.to_le_bytes());
    for p in chemins {
        t.extend(p.as_os_str().encode_wide().flat_map(u16::to_le_bytes));
        t.extend([0, 0]);
    }
    t.extend([0, 0]);
    t
}

/// Une copie de `t` dans la mémoire que les programmes se passent. À rendre par qui la reçoit.
pub(crate) fn alloue(t: &[u8]) -> Result<HGLOBAL> {
    // SAFETY: mémoire allouée à la bonne taille, remplie pendant qu'elle est verrouillée.
    unsafe {
        let m = GlobalAlloc(GMEM_MOVEABLE, t.len())?;
        let p = GlobalLock(m).cast::<u8>();
        if p.is_null() {
            let e = Error::from_thread();
            let _ = GlobalFree(Some(m));
            return Err(e);
        }
        p.copy_from_nonoverlapping(t.as_ptr(), t.len());
        let _ = GlobalUnlock(m);
        Ok(m)
    }
}

fn pose(format: u32, t: &[u8]) -> Result<()> {
    let m = alloue(t)?;
    // SAFETY: la mémoire appartient au presse-papiers dès qu'il l'accepte, à nous sinon.
    unsafe {
        if let Err(e) = SetClipboardData(format, Some(HANDLE(m.0))) {
            let _ = GlobalFree(Some(m));
            return Err(e);
        }
    }
    Ok(())
}

/// Remplace le contenu du presse-papiers par ces fichiers. Rend son numéro.
///
/// # Errors
/// Un autre programme tient le presse-papiers.
pub fn depose(chemins: &[PathBuf], coupe: bool) -> Result<u32> {
    let ouvert = Ouvert::new()?;
    // SAFETY: presse-papiers ouvert par nous.
    unsafe { EmptyClipboard() }?;
    let e = if coupe {
        DROPEFFECT_MOVE
    } else {
        DROPEFFECT_COPY
    };
    pose(effet(), &e.0.to_le_bytes())?;
    pose(CF_HDROP.0.into(), &liste(chemins))?;
    drop(ouvert);
    Ok(numero())
}

/// Les fichiers du presse-papiers, s'il en contient.
///
/// # Errors
/// Un autre programme tient le presse-papiers.
pub fn lit() -> Result<Option<Fichiers>> {
    let _ouvert = Ouvert::new()?;
    // SAFETY: le presse-papiers reste ouvert tant que ses données servent.
    unsafe {
        let Ok(h) = GetClipboardData(CF_HDROP.0.into()) else {
            return Ok(None);
        };
        let h = HDROP(h.0);
        let n = DragQueryFileW(h, u32::MAX, None);
        let chemins = (0..n)
            .map(|i| {
                let mut t = vec![0; DragQueryFileW(h, i, None) as usize + 1];
                let lus = DragQueryFileW(h, i, Some(&mut t)) as usize;
                OsString::from_wide(t.get(..lus).unwrap_or_default()).into()
            })
            .collect();
        let coupe = GetClipboardData(effet()).is_ok_and(|d| {
            let m = HGLOBAL(d.0);
            let p = GlobalLock(m).cast::<u32>();
            let oui = !p.is_null()
                && GlobalSize(m) >= 4
                && p.read_unaligned() & DROPEFFECT_MOVE.0 != 0
                && p.read_unaligned() & DROPEFFECT_COPY.0 == 0;
            let _ = GlobalUnlock(m);
            oui
        });
        Ok(Some(Fichiers {
            chemins,
            coupe,
            numero: numero(),
        }))
    }
}

/// Vide le presse-papiers s'il contient encore ces fichiers coupés : ils ont changé de place.
pub fn oublie(numero_: u32) {
    if let Ok(_ouvert) = Ouvert::new()
        && numero() == numero_
    {
        // SAFETY: presse-papiers ouvert par nous.
        let _ = unsafe { EmptyClipboard() };
    }
}

/// Un dépôt sur le même disque déplace, ailleurs il copie : la règle de l'Explorateur.
#[must_use]
pub fn deplace_par_defaut(source: &Path, vers: &Path) -> bool {
    let tete = |p: &Path| {
        p.components()
            .next()
            .map(|c| c.as_os_str().to_ascii_lowercase())
    };
    tete(source).is_some() && tete(source) == tete(vers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forme_attendue() {
        let t = liste(&["C:\\é".into()]);
        assert_eq!(t.len(), TETE + 2 * 5 + 2);
        assert_eq!(t.get(..4), Some([20, 0, 0, 0].as_slice()));
        assert_eq!(t.get(TETE..TETE + 2), Some([67, 0].as_slice()));
        assert!(t.ends_with(&[0xe9, 0, 0, 0, 0, 0]));
    }

    #[test]
    fn meme_disque() {
        let d = |a: &str, b: &str| deplace_par_defaut(a.as_ref(), b.as_ref());
        assert!(d("C:\\a", "c:\\b"));
        assert!(!d("C:\\a", "D:\\b"));
        assert!(d(r"\\s\p\a", r"\\s\p\b"));
        assert!(!d(r"\\s\p\a", r"\\s\q\b"));
    }
}
