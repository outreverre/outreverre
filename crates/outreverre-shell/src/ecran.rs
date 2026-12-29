//! Où est une fenêtre sur son écran, et si Windows permet la transparence.

use windows::{
    Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::{
            ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO,
            MonitorFromWindow,
        },
        System::{
            Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        },
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            WindowsAndMessaging::{
                GetSystemMetrics, SM_REMOTESESSION, SPI_GETHIGHCONTRAST, SystemParametersInfoW,
            },
        },
    },
    core::w,
};

/// Tout est en pixels physiques.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// Coin de la zone dessinée, depuis le coin de l'écran.
    pub x: i32,
    pub y: i32,
    pub largeur: i32,
    pub hauteur: i32,
    /// Coin de l'écran dans le bureau entier.
    pub ecran: (i32, i32),
}

/// `fenetre` est un `HWND`.
#[must_use]
pub fn place(fenetre: isize) -> Option<Place> {
    let h = HWND(fenetre as *mut _);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mut p = POINT::default();
    // SAFETY: sorties locales ; un descripteur mort fait échouer les appels, sans plus.
    unsafe {
        ClientToScreen(h, &mut p).ok().ok()?;
        GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info)
            .ok()
            .ok()?;
    }
    let r = info.rcMonitor;
    Some(Place {
        x: p.x - r.left,
        y: p.y - r.top,
        largeur: r.right - r.left,
        hauteur: r.bottom - r.top,
        ecran: (r.left, r.top),
    })
}

/// Faux si l'utilisateur a coupé la transparence, choisi un contraste élevé, économise sa batterie
/// ou travaille à distance.
#[must_use]
pub fn transparence_permise() -> bool {
    let mut voulue = 1_u32;
    let mut n = size_of::<u32>() as u32;
    let mut contraste = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let mut courant = SYSTEM_POWER_STATUS::default();
    // SAFETY: sorties locales aux tailles annoncées. Un échec laisse la valeur par défaut.
    unsafe {
        let _ = RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut voulue).cast()),
            Some(&mut n),
        );
        let _ = SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contraste.cbSize,
            Some((&raw mut contraste).cast()),
            Default::default(),
        );
        let _ = GetSystemPowerStatus(&mut courant);
        voulue != 0
            && !contraste.dwFlags.contains(HCF_HIGHCONTRASTON)
            && courant.SystemStatusFlag != 1
            && GetSystemMetrics(SM_REMOTESESSION) == 0
    }
}
