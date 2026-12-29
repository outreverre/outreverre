//! Mettre à la Corbeille, avec le moteur de Windows.
//!
//! Quand la Corbeille ne peut pas prendre un élément (clé USB, partage, fichier trop gros), Windows
//! l'efface pour de bon. On l'en empêche : c'est à la fenêtre de demander confirmation.

use std::{
    io::{self, Read, Write},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use outreverre_ipc::{Jete, lit_texte};
use windows::{
    Win32::{
        Foundation::{E_ABORT, E_FAIL},
        System::Com::{CLSCTX_ALL, CoCreateInstance},
        UI::Shell::{
            FILEOPERATION_FLAGS, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOFX_ADDUNDORECORD,
            FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IFileOperationProgressSink,
            IFileOperationProgressSink_Impl, IShellItem, SIGDN_DESKTOPABSOLUTEPARSING,
            TSF_DELETE_RECYCLE_IF_POSSIBLE,
        },
    },
    core::{HRESULT, PCWSTR, Ref, Result, implement},
};

use crate::lieux::{prends, trouve};

/// Lit des chemins jusqu'à la fin de l'entrée. Rend un [`Jete`] par chemin, dans l'ordre.
pub(crate) fn jette(entree: &mut impl Read, sortie: &mut impl Write) -> io::Result<()> {
    while let Ok(chemin) = lit_texte(entree) {
        match un(&chemin) {
            Ok(Some(ou)) => Jete::Corbeille(ou),
            Ok(None) => Jete::SansCorbeille,
            Err(e) => Jete::Erreur(e.code().0),
        }
        .ecrit(sortie)?;
    }
    sortie.flush()
}

#[derive(Default)]
struct Vu {
    refuse: bool,
    fini: Option<(HRESULT, Option<String>)>,
}

fn tient(vu: &Mutex<Vu>) -> MutexGuard<'_, Vu> {
    vu.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Rend l'emplacement dans la Corbeille, ou rien si elle ne peut pas prendre l'élément.
/// Dans les deux cas d'échec, il est toujours à sa place.
fn un(chemin: &str) -> Result<Option<String>> {
    let vu = Arc::new(Mutex::new(Vu::default()));
    let i = trouve(chemin)?;
    let temoin: IFileOperationProgressSink = Temoin(vu.clone()).into();
    // SAFETY: appels COM sur des objets vivants, COM ouvert par `main`.
    let r = unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        op.SetOperationFlags(
            FOFX_RECYCLEONDELETE
                | FOFX_ADDUNDORECORD
                | FILEOPERATION_FLAGS(FOF_NOCONFIRMATION.0 | FOF_NOERRORUI.0 | FOF_SILENT.0),
        )?;
        op.DeleteItem(&i, &temoin)?;
        op.PerformOperations()
    };
    let vu = tient(&vu);
    if vu.refuse {
        return Ok(None);
    }
    match &vu.fini {
        Some((h, Some(ou))) if h.is_ok() => Ok(Some(ou.clone())),
        Some((h, _)) if h.is_err() => Err((*h).into()),
        _ => Err(r.err().unwrap_or_else(|| E_FAIL.into())),
    }
}

#[implement(IFileOperationProgressSink)]
struct Temoin(Arc<Mutex<Vu>>);

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Temoin_Impl {
    fn PreDeleteItem(&self, drapeaux: u32, _: Ref<'_, IShellItem>) -> Result<()> {
        if drapeaux & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            tient(&self.0).refuse = true;
            return Err(E_ABORT.into());
        }
        Ok(())
    }

    fn PostDeleteItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        r: HRESULT,
        nouveau: Ref<'_, IShellItem>,
    ) -> Result<()> {
        let ou = nouveau.as_ref().and_then(|i| {
            // SAFETY: appel COM sur un élément vivant, chaîne rendue par `prends`.
            unsafe { i.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) }
                .ok()
                .map(prends)
        });
        tient(&self.0).fini = Some((r, ou));
        Ok(())
    }

    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
    ) -> Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
    ) -> Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}
