//! Tout ce que GPUI ne fait pas, par des API documentées.

use std::{io::BufWriter, path::Path};

use windows::{
    Win32::{
        Foundation::{FILETIME, HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
            DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GetMonitorInfoW, HDC,
            HGDIOBJ, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
            SelectObject,
        },
        Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
        System::{
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            SystemInformation::GetTickCount,
            Threading::{GetCurrentProcess, GetProcessTimes},
        },
        UI::{
            HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::{
                GetLastInputInfo, INPUT, INPUT_0, INPUT_MOUSE, LASTINPUTINFO, MOUSEEVENTF_LEFTDOWN,
                MOUSEEVENTF_LEFTUP, MOUSEINPUT, SendInput,
            },
            WindowsAndMessaging::{
                GWL_EXSTYLE, GWL_STYLE, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW,
                GetWindowRect, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SendMessageW,
                SetCursorPos, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, WM_DPICHANGED,
                WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE, WindowFromPoint,
            },
        },
    },
    core::{BOOL, Error, Result},
};

use crate::barre::HAUTEUR;

/// `PW_RENDERFULLCONTENT` : sans lui, une fenêtre composée par DirectComposition sort noire.
const RENDU_COMPLET: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);

/// Rectangle physique attendu pour une barre au bas de `travail`.
pub(crate) fn rect_barre(travail: RECT, dpi: u32) -> RECT {
    let hauteur = (HAUTEUR * dpi as i32 + 48) / 96;
    RECT {
        top: travail.bottom - hauteur,
        ..travail
    }
}

#[derive(Debug)]
pub(crate) struct Etat {
    pub(crate) rect: RECT,
    pub(crate) attendu: RECT,
    pub(crate) dpi_ecran: u32,
    pub(crate) dpi_fenetre: u32,
    pub(crate) au_dessus: bool,
    pub(crate) sans_activation: bool,
}

pub(crate) fn etat(hwnd: HWND) -> Result<Etat> {
    let mut rect = RECT::default();
    let mut infos = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi_ecran, mut dpi_y) = (0, 0);
    // SAFETY: `hwnd` est une fenêtre de ce fil ; chaque pointeur vise une variable vivante, et
    // `cbSize` est renseigné.
    let (style, dpi_fenetre) = unsafe {
        GetWindowRect(hwnd, &mut rect)?;
        let ecran = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(ecran, &mut infos).ok()?;
        GetDpiForMonitor(ecran, MDT_EFFECTIVE_DPI, &mut dpi_ecran, &mut dpi_y)?;
        (
            GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32,
            GetDpiForWindow(hwnd),
        )
    };
    Ok(Etat {
        rect,
        attendu: rect_barre(infos.rcWork, dpi_ecran),
        dpi_ecran,
        dpi_fenetre,
        au_dessus: style & WS_EX_TOPMOST.0 != 0,
        sans_activation: style & WS_EX_NOACTIVATE.0 != 0,
    })
}

/// Un écran, avant toute ouverture de fenêtre.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ecran {
    pub(crate) entier: RECT,
    pub(crate) barre: RECT,
    pub(crate) dpi: u32,
}

/// Les écrans, dans l'ordre de Windows, qui est aussi celui de GPUI.
pub(crate) fn ecrans() -> Result<Vec<Ecran>> {
    unsafe extern "system" fn note(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        // SAFETY: `l` est le vecteur passé plus bas, vivant et emprunté par ce seul appel.
        unsafe { (*(l.0 as *mut Vec<HMONITOR>)).push(m) };
        true.into()
    }
    let mut trouves: Vec<HMONITOR> = Vec::new();
    // SAFETY: l'énumération est synchrone ; le vecteur vit plus longtemps qu'elle.
    unsafe {
        EnumDisplayMonitors(None, None, Some(note), LPARAM(&raw mut trouves as isize)).ok()?;
    }
    trouves
        .into_iter()
        .map(|m| {
            let mut infos = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let (mut dpi, mut dpi_y) = (0, 0);
            // SAFETY: pointeurs vers des variables vivantes, `cbSize` renseigné.
            unsafe {
                GetMonitorInfoW(m, &mut infos).ok()?;
                GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y)?;
            }
            Ok(Ecran {
                entier: infos.rcMonitor,
                barre: rect_barre(infos.rcWork, dpi),
                dpi,
            })
        })
        .collect()
}

/// Pose ce que GPUI ne propose pas : ni activation, ni bordure, au pixel près.
///
/// GPUI crée la fenêtre sans `WS_POPUP`. Windows lui ajoute donc une bordure invisible qui
/// déborde de 8 px sur l'écran voisin et sur la barre de l'Explorateur.
pub(crate) fn finit_fenetre(hwnd: HWND) -> Result<()> {
    let attendu = etat(hwnd)?.attendu;
    // SAFETY: `hwnd` appartient à ce fil.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_NOACTIVATE.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as isize);
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            attendu.left,
            attendu.top,
            attendu.right - attendu.left,
            attendu.bottom - attendu.top,
            SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
    }
}
pub(crate) fn premier_plan() -> HWND {
    // SAFETY: sans argument.
    unsafe { GetForegroundWindow() }
}

/// Rend le premier plan à la fenêtre de l'utilisateur. Permis tant qu'on le détient.
pub(crate) fn rend_premier_plan(hwnd: HWND) -> bool {
    // SAFETY: un handle périmé fait seulement échouer l'appel.
    unsafe { SetForegroundWindow(hwnd).as_bool() }
}

/// Millisecondes depuis la dernière saisie de l'utilisateur.
pub(crate) fn inactivite_ms() -> u32 {
    let mut infos = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `infos` est vivante et `cbSize` est renseigné.
    unsafe {
        if !GetLastInputInfo(&mut infos).as_bool() {
            return 0;
        }
        GetTickCount().wrapping_sub(infos.dwTime)
    }
}

/// Clique au centre de la fenêtre. Renvoie la position d'origine du pointeur, ou `None` sans
/// rien cliquer si une autre fenêtre couvre ce point.
pub(crate) fn clique_au_centre(hwnd: HWND) -> Result<Option<POINT>> {
    let mut rect = RECT::default();
    let mut avant = POINT::default();
    let souris = |drapeau| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: drapeau,
                ..Default::default()
            },
        },
    };
    let entrees = [souris(MOUSEEVENTF_LEFTDOWN), souris(MOUSEEVENTF_LEFTUP)];
    // SAFETY: pointeurs vers des variables vivantes ; la taille passée est celle de `INPUT`.
    unsafe {
        GetWindowRect(hwnd, &mut rect)?;
        GetCursorPos(&mut avant)?;
        let centre = POINT {
            x: i32::midpoint(rect.left, rect.right),
            y: i32::midpoint(rect.top, rect.bottom),
        };
        if WindowFromPoint(centre) != hwnd {
            return Ok(None);
        }
        SetCursorPos(centre.x, centre.y)?;
        if SendInput(&entrees, size_of::<INPUT>() as i32) != 2 {
            let erreur = Error::from_thread();
            let _ = SetCursorPos(avant.x, avant.y);
            return Err(erreur);
        }
    }
    Ok(Some(avant))
}

pub(crate) fn remet_pointeur(p: POINT) {
    // SAFETY: sans pointeur.
    let _ = unsafe { SetCursorPos(p.x, p.y) };
}

/// Envoie à notre fenêtre le message que Windows envoie quand l'échelle de l'écran change.
pub(crate) fn simule_echelle(hwnd: HWND, dpi: u32) -> Result<RECT> {
    let e = etat(hwnd)?;
    let travail = RECT {
        bottom: e.attendu.bottom,
        ..e.attendu
    };
    let propose = rect_barre(travail, dpi);
    let w = WPARAM((dpi | (dpi << 16)) as usize);
    // SAFETY: envoi synchrone à une fenêtre de ce fil ; `propose` vit pendant tout l'appel.
    unsafe {
        SendMessageW(
            hwnd,
            WM_DPICHANGED,
            Some(w),
            Some(LPARAM(&raw const propose as isize)),
        );
    }
    Ok(propose)
}

/// Temps processeur consommé (µs) et mémoire (privée, ensemble de travail, en Mo).
pub(crate) fn consommation() -> Result<(u64, f64, f64)> {
    let mut t = [FILETIME::default(); 4];
    let mut m = PROCESS_MEMORY_COUNTERS::default();
    let taille = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let [creation, fin, noyau, usager] = &mut t;
    // SAFETY: pseudo-handle du processus courant, pointeurs vers des variables vivantes.
    unsafe {
        let p = GetCurrentProcess();
        GetProcessTimes(p, creation, fin, noyau, usager)?;
        K32GetProcessMemoryInfo(p, &mut m, taille).ok()?;
    }
    let us = |f: &FILETIME| ((u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)) / 10;
    let mo = |o: usize| o as f64 / 1_048_576.0;
    Ok((
        us(noyau) + us(usager),
        mo(m.PagefileUsage),
        mo(m.WorkingSetSize),
    ))
}

/// Écrit le contenu de notre fenêtre, et rien de ce qui se trouve derrière elle.
pub(crate) fn capture(
    hwnd: HWND,
    chemin: &Path,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let mut rect = RECT::default();
    // SAFETY: pointeur vers une variable vivante.
    unsafe { GetWindowRect(hwnd, &mut rect)? };
    let (l, h) = (rect.right - rect.left, rect.bottom - rect.top);
    let infos = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: l,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let octets = (l * h * 4) as usize;
    // SAFETY: la section DIB fait `l * h * 4` octets et reste vivante jusqu'à la copie ; chaque
    // objet GDI créé est libéré.
    let mut pixels = unsafe {
        let dc = CreateCompatibleDC(None);
        let image = CreateDIBSection(Some(dc), &infos, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let ancien = SelectObject(dc, HGDIOBJ(image.0));
        let ok = PrintWindow(hwnd, dc, RENDU_COMPLET).as_bool();
        let copie = std::slice::from_raw_parts(bits.cast::<u8>(), octets).to_vec();
        SelectObject(dc, ancien);
        let _ = DeleteObject(HGDIOBJ(image.0));
        let _ = DeleteDC(dc);
        if !ok {
            return Err("PrintWindow a échoué".into());
        }
        copie
    };
    for p in pixels.as_chunks_mut::<4>().0 {
        let [b, _, r, a] = p;
        std::mem::swap(b, r);
        *a = 255;
    }
    ecrit_png(chemin, l as u32, h as u32, &pixels)
}

pub(crate) fn ecrit_png(
    chemin: &Path,
    l: u32,
    h: u32,
    rvba: &[u8],
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let fichier = BufWriter::new(std::fs::File::create(chemin)?);
    let mut png = png::Encoder::new(fichier, l, h);
    png.set_color(png::ColorType::Rgba);
    png.write_header()?.write_image_data(rvba)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_barre_suit_l_echelle_et_reste_dans_la_zone() {
        let travail = RECT {
            left: 7,
            top: -1080,
            right: 1927,
            bottom: -48,
        };
        for (dpi, hauteur) in [(96, 48), (120, 60), (144, 72), (168, 84), (192, 96)] {
            let r = rect_barre(travail, dpi);
            assert_eq!((r.left, r.right, r.bottom), (7, 1927, -48));
            assert_eq!(r.bottom - r.top, hauteur);
        }
    }
}
