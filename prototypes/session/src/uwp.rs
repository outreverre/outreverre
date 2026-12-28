//! Prototype (d) : ouvre une application empaquetée par l'API publique.

use windows::{
    Win32::{
        System::Com::{
            CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        },
        UI::Shell::{AO_NONE, ApplicationActivationManager, IApplicationActivationManager},
    },
    core::HSTRING,
};

pub(crate) fn active(identifiant: &str) -> windows::core::Result<u32> {
    // SAFETY: COM est initialisé sur ce fil avant toute création, et le reste jusqu'à la fin.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let gestionnaire: IApplicationActivationManager =
            CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
        gestionnaire.ActivateApplication(&HSTRING::from(identifiant), None, AO_NONE)
    }
}
