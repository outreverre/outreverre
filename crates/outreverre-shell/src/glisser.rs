//! Emporter des fichiers vers un autre programme, à la souris.
//!
//! Windows mène ce geste dans une boucle qui ne rend la main qu'au lâcher. Elle tourne donc sur un
//! fil à part, qui partage la souris et le clavier avec celui de la fenêtre.

use std::{mem::ManuallyDrop, path::PathBuf};

use windows::{
    Win32::{
        Foundation::{HWND, POINT},
        System::{
            Com::{
                DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
            },
            Ole::{
                CF_HDROP, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, IDropSource,
                OleInitialize, OleUninitialize, ReleaseStgMedium,
            },
            Threading::{AttachThreadInput, GetCurrentThreadId},
        },
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, VIRTUAL_KEY, VK_LBUTTON, VK_RBUTTON, VK_SHIFT,
            },
            Shell::{SHCreateDataObject, SHDoDragDrop},
            WindowsAndMessaging::{
                GA_ROOT, GetAncestor, GetCursorPos, GetSystemMetrics, SM_SWAPBUTTON,
                WindowFromPoint,
            },
        },
    },
    core::Result,
};

use crate::presse::{alloue, liste};

fn tenue(t: VIRTUAL_KEY) -> bool {
    // SAFETY: simple lecture.
    unsafe { GetAsyncKeyState(t.0.into()) < 0 }
}

/// Maj est-elle enfoncée ? Une fenêtre sans le clavier ne l'apprend pas autrement.
#[must_use]
pub fn maj() -> bool {
    tenue(VK_SHIFT)
}

/// Le bouton principal de la souris est-il vraiment enfoncé ?
fn bouton() -> bool {
    // SAFETY: simple lecture. Ces touches-là sont physiques : un gaucher a pu les échanger.
    let echange = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    tenue(if echange { VK_RBUTTON } else { VK_LBUTTON })
}

/// La souris, bouton tenu, est-elle au-dessus d'une autre fenêtre que celle-ci ?
#[must_use]
pub fn sur_une_autre(fenetre: isize) -> bool {
    if !bouton() {
        return false;
    }
    let mut p = POINT::default();
    // SAFETY: lectures ; une fenêtre disparue entre-temps rend une poignée vide.
    unsafe {
        GetCursorPos(&mut p).is_ok()
            && GetAncestor(WindowFromPoint(p), GA_ROOT) != HWND(fenetre as *mut _)
    }
}

/// À appeler sur le fil de la fenêtre, pour [`emporte`].
#[must_use]
pub fn ce_fil() -> u32 {
    // SAFETY: simple lecture.
    unsafe { GetCurrentThreadId() }
}

/// Des fichiers, sous la forme que comprennent tous les programmes.
fn objet(chemins: &[PathBuf]) -> Result<IDataObject> {
    // SAFETY: un objet vide du Shell, qui accepte n'importe quel format. Il devient propriétaire de
    // la mémoire s'il la prend ; sinon elle est rendue ici.
    unsafe {
        let o: IDataObject = SHCreateDataObject(None, None, None::<&IDataObject>)?;
        let f = FORMATETC {
            cfFormat: CF_HDROP.0,
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0.cast_unsigned(),
            ..Default::default()
        };
        let mut m = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0.cast_unsigned(),
            u: STGMEDIUM_0 {
                hGlobal: alloue(&liste(chemins))?,
            },
            pUnkForRelease: ManuallyDrop::new(None),
        };
        if let Err(e) = o.SetData(&f, &m, true) {
            ReleaseStgMedium(&mut m);
            return Err(e);
        }
        Ok(o)
    }
}

struct Ole;

impl Ole {
    fn new() -> Result<Self> {
        // SAFETY: défait par `Drop`, sur le même fil.
        unsafe { OleInitialize(None) }.map(|()| Self)
    }
}

impl Drop for Ole {
    fn drop(&mut self) {
        // SAFETY: suit un `OleInitialize` réussi sur ce fil.
        unsafe { OleUninitialize() }
    }
}

/// Confie le geste à Windows, jusqu'au lâcher. À appeler sur un fil à soi. `fil` est celui de la
/// fenêtre d'où part le geste.
///
/// Celui qui reçoit fait le travail. S'il demande d'effacer les originaux, rien n'est effacé : il
/// reste une copie de trop, jamais une de moins.
///
/// # Errors
/// Windows refuse le geste.
pub fn emporte(chemins: &[PathBuf], fil: u32) -> Result<()> {
    let _ole = Ole::new()?;
    let o = objet(chemins)?;
    // Lâché pendant la préparation : Windows déposerait aussitôt, là où se trouve la souris.
    if chemins.is_empty() || !bouton() {
        return Ok(());
    }
    // SAFETY: les deux fils vivent jusqu'au détachement ; sans ce lien, le nôtre ne verrait pas le
    // bouton enfoncé.
    unsafe {
        let moi = GetCurrentThreadId();
        AttachThreadInput(moi, fil, true).ok()?;
        let effets = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
        let r = SHDoDragDrop(None, &o, None::<&IDropSource>, effets);
        let _ = AttachThreadInput(moi, fil, false);
        r.map(|_| ())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

    /// Ce que l'autre programme lit est ce qu'on lui donne. Aucun geste n'a lieu.
    #[test]
    fn les_autres_lisent_nos_chemins() {
        let _ole = Ole::new().unwrap();
        let o = objet(&["C:\\é.txt".into(), "D:\\b".into()]).unwrap();
        let f = FORMATETC {
            cfFormat: CF_HDROP.0,
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0.cast_unsigned(),
            ..Default::default()
        };
        // SAFETY: le support vit pendant la lecture, puis est rendu.
        unsafe {
            let mut m = o.GetData(&f).unwrap();
            let h = HDROP(m.u.hGlobal.0);
            assert_eq!(DragQueryFileW(h, u32::MAX, None), 2);
            let mut t = [0; 64];
            let n = DragQueryFileW(h, 0, Some(&mut t)) as usize;
            assert_eq!(String::from_utf16_lossy(t.get(..n).unwrap()), "C:\\é.txt");
            ReleaseStgMedium(&mut m);
        }
    }
}
