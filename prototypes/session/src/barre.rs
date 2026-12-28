//! Prototype (c) : une fenêtre `Shell_TrayWnd` qui reçoit les icônes, les dessine et rend les clics.

use std::cell::RefCell;

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, CreateSolidBrush, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW,
            EndPaint, FillRect, InvalidateRect, PAINTSTRUCT, SetBkMode, SetTextColor, TRANSPARENT,
        },
        System::{
            DataExchange::COPYDATASTRUCT,
            LibraryLoader::GetModuleHandleW,
            Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent},
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::{
                AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CopyIcon, CreateWindowExW,
                DI_NORMAL, DefWindowProcW, DestroyIcon, DispatchMessageW, DrawIconEx,
                GetClientRect, GetCursorPos, GetMessageW, GetSystemMetrics, GetWindowRect,
                GetWindowThreadProcessId, HICON, HWND_BROADCAST, IsWindow, MA_NOACTIVATE, MSG,
                MSGFLT_ALLOW, PostMessageW, RegisterClassW, RegisterWindowMessageW, SM_CXSCREEN,
                SM_CYSCREEN, SW_SHOWNOACTIVATE, SendNotifyMessageW, SetTimer, ShowWindow,
                TranslateMessage, WINDOW_EX_STYLE, WM_CONTEXTMENU, WM_COPYDATA, WM_LBUTTONDOWN,
                WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER,
                WNDCLASSW, WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
                WS_VISIBLE,
            },
        },
    },
    core::{PCWSTR, w},
};

use crate::{
    journal::note,
    zone::{self, Action, Demande},
};

const HAUTEUR: i32 = 48;
const PAS: i32 = 40;

#[derive(Debug)]
struct Icone {
    fenetre: u32,
    id: u32,
    guid: Option<[u8; 16]>,
    rappel: u32,
    version: u32,
    cachee: bool,
    bulle: String,
    /// Copie à nous : l'application peut détruire la sienne.
    image: Option<HICON>,
}

impl Icone {
    fn est(&self, d: &Demande) -> bool {
        match (self.guid, d.guid) {
            (Some(a), Some(b)) => a == b,
            _ => self.fenetre == d.fenetre && self.id == d.id,
        }
    }

    fn applique(&mut self, d: &Demande) {
        if let Some(r) = d.rappel {
            self.rappel = r;
        }
        if let Some(b) = &d.bulle {
            self.bulle.clone_from(b);
        }
        if let Some(c) = d.cachee {
            self.cachee = c;
        }
        if let Some(i) = d.icone {
            self.jette_image();
            let source = HICON(i as usize as *mut _);
            // SAFETY: une valeur invalide fait échouer l'appel, sans autre effet.
            self.image = unsafe { CopyIcon(source) }.ok();
        }
    }

    fn jette_image(&mut self) {
        if let Some(i) = self.image.take() {
            // SAFETY: copie créée par `CopyIcon`, à nous, détruite une seule fois.
            let _ = unsafe { DestroyIcon(i) };
        }
    }
}

impl Drop for Icone {
    fn drop(&mut self) {
        self.jette_image();
    }
}

thread_local! {
    static ICONES: RefCell<Vec<Icone>> = const { RefCell::new(Vec::new()) };
}

fn poignee(f: u32) -> HWND {
    HWND(f as usize as *mut _)
}

fn programme(f: u32) -> u32 {
    let mut p = 0;
    // SAFETY: `p` vit pendant l'appel ; une fenêtre disparue donne zéro.
    unsafe { GetWindowThreadProcessId(poignee(f), Some(&raw mut p)) };
    p
}

/// Applique une demande et dit si elle a réussi, comme l'attend `Shell_NotifyIcon`.
fn traite(d: &Demande) -> bool {
    note(&format!(
        "ICONE {:?} processus {} fenêtre {:#x} id {} guid {} image {} rappel {:?} bulle {:?} info {:?} version {}",
        d.action,
        programme(d.fenetre),
        d.fenetre,
        d.id,
        d.guid.is_some(),
        d.icone.is_some_and(|i| i != 0),
        d.rappel,
        d.bulle,
        d.info,
        if d.action == Action::Version {
            d.version
        } else {
            0
        },
    ));
    ICONES.with_borrow_mut(|icones| {
        let ou = icones.iter().position(|i| i.est(d));
        match (d.action, ou) {
            (Action::Ajoute, None) => {
                let mut i = Icone {
                    fenetre: d.fenetre,
                    id: d.id,
                    guid: d.guid,
                    rappel: 0,
                    version: 0,
                    cachee: false,
                    bulle: String::new(),
                    image: None,
                };
                i.applique(d);
                icones.push(i);
                true
            }
            (Action::Modifie, Some(n)) => {
                if let Some(i) = icones.get_mut(n) {
                    i.applique(d);
                }
                true
            }
            (Action::Version, Some(n)) => {
                if let Some(i) = icones.get_mut(n) {
                    i.version = d.version;
                }
                true
            }
            (Action::Retire, Some(n)) => {
                icones.remove(n);
                true
            }
            (Action::Focus, Some(_)) => true,
            _ => false,
        }
    })
}

/// Coin haut gauche, puis taille, en pixels de l'écran, dans un seul entier.
fn place(f: HWND, q: &zone::Place) -> Option<isize> {
    let rang = ICONES.with_borrow(|icones| {
        icones
            .iter()
            .filter(|i| !i.cachee)
            .position(|i| match (i.guid, q.guid) {
                (Some(a), Some(b)) => a == b,
                _ => i.fenetre == q.fenetre && i.id == q.id,
            })
    })?;
    let mut r = RECT::default();
    // SAFETY: `r` vit pendant l'appel, `f` est notre fenêtre.
    unsafe { GetWindowRect(f, &raw mut r) }.ok()?;
    let (x, y) = match q.partie {
        1 => (r.left + 8 + i32::try_from(rang).ok()? * PAS, r.top),
        2 => (PAS, HAUTEUR),
        _ => return None,
    };
    isize::try_from((y & 0xFFFF) << 16 | (x & 0xFFFF)).ok()
}

/// Rend un clic à l'application, dans le format de la version qu'elle a demandée.
fn rend_le_clic(x: i32, message: u32) {
    let rang = usize::try_from((x - 8) / PAS).unwrap_or(usize::MAX);
    let cible = ICONES.with_borrow(|icones| {
        icones
            .iter()
            .filter(|i| !i.cachee)
            .nth(rang)
            .map(|i| (i.fenetre, i.id, i.rappel, i.version, i.bulle.clone()))
    });
    let Some((fenetre, id, rappel, version, bulle)) = cible else {
        return;
    };
    note(&format!("CLIC {message:#x} rendu à {bulle:?}"));
    let mut ou = POINT::default();
    // SAFETY: `ou` vit pendant l'appel ; les messages partent sans pointeur, vers une fenêtre qui
    // peut avoir disparu, ce qui les fait seulement échouer.
    unsafe {
        let _ = GetCursorPos(&raw mut ou);
        let _ = AllowSetForegroundWindow(programme(fenetre));
        let envoie = |evenement: u32| {
            let (w, l) = if version >= 4 {
                (
                    ((ou.y & 0xFFFF) << 16 | (ou.x & 0xFFFF)) as usize,
                    ((id & 0xFFFF) << 16 | evenement & 0xFFFF) as isize,
                )
            } else {
                (id as usize, evenement as isize)
            };
            let _ = SendNotifyMessageW(poignee(fenetre), rappel, WPARAM(w), LPARAM(l));
        };
        envoie(message);
        if message == WM_RBUTTONUP && version >= 3 {
            envoie(WM_CONTEXTMENU);
        }
    }
}

fn peint(f: HWND) {
    let mut p = PAINTSTRUCT::default();
    let mut r = RECT::default();
    // SAFETY: `BeginPaint` et `EndPaint` sont appariés, le pinceau est détruit après usage.
    unsafe {
        let dc = BeginPaint(f, &raw mut p);
        let _ = GetClientRect(f, &raw mut r);
        let fond = CreateSolidBrush(COLORREF(0x0030_120A));
        FillRect(dc, &raw const r, fond);
        let _ = DeleteObject(fond.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00FF_FFFF));
        let mut x = 8;
        ICONES.with_borrow(|icones| {
            for i in icones.iter().filter(|i| !i.cachee) {
                if let Some(image) = i.image {
                    let _ = DrawIconEx(dc, x + 4, 12, image, 24, 24, 0, None, DI_NORMAL);
                }
                x += PAS;
            }
            let mut texte: Vec<u16> = format!("Outreverre, essai : {} icônes reçues", icones.len())
                .encode_utf16()
                .collect();
            r.left = x + 16;
            DrawTextW(dc, &mut texte, &raw mut r, DT_SINGLELINE | DT_VCENTER);
        });
        let _ = EndPaint(f, &raw const p);
    }
}

extern "system" fn procedure(f: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let x = i32::from(l.0 as i16);
    match m {
        WM_COPYDATA => {
            // SAFETY: Windows garantit la structure et ses `cbData` octets pendant ce message.
            let (genre, octets) = unsafe {
                let Some(c) = (l.0 as *const COPYDATASTRUCT).as_ref() else {
                    return LRESULT(0);
                };
                if c.lpData.is_null() || c.cbData > 65536 {
                    return LRESULT(0);
                }
                let donnees = std::slice::from_raw_parts(c.lpData.cast::<u8>(), c.cbData as usize);
                (c.dwData, donnees.to_vec())
            };
            if genre == 1
                && let Some(d) = zone::lit(&octets)
            {
                let ok = traite(&d);
                // SAFETY: notre propre fenêtre.
                let _ = unsafe { InvalidateRect(Some(f), None, false) };
                return LRESULT(isize::from(ok));
            }
            // Où est mon icône ? Demandé par `Shell_NotifyIconGetRect` pour placer un menu.
            if genre == 3
                && let Some(v) = zone::lit_place(&octets).and_then(|q| place(f, &q))
            {
                note(&format!("PLACE demandée {octets:02x?}, réponse {v:#x}"));
                return LRESULT(v);
            }
            note(&format!(
                "COPYDATA genre {genre}, {} octets, non traité : {:02x?}",
                octets.len(),
                octets.get(..64).unwrap_or(&octets)
            ));
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP => {
            rend_le_clic(x, m);
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER => {
            // Une application morte ne retire pas son icône.
            let change = ICONES.with_borrow_mut(|icones| {
                let avant = icones.len();
                // SAFETY: accepte n'importe quelle valeur.
                icones.retain(|i| unsafe { IsWindow(Some(poignee(i.fenetre))) }.as_bool());
                avant != icones.len()
            });
            if change {
                note("ICONE retirée : application disparue");
                // SAFETY: notre propre fenêtre.
                let _ = unsafe { InvalidateRect(Some(f), None, false) };
            }
            LRESULT(0)
        }
        WM_PAINT => {
            peint(f);
            LRESULT(0)
        }
        // SAFETY: arguments transmis tels que reçus.
        _ => unsafe { DefWindowProcW(f, m, w, l) },
    }
}

/// Ouvre la barre et tourne jusqu'à la fin de la session.
pub(crate) fn lance() -> windows::core::Result<()> {
    // SAFETY: classes et fenêtres créées et utilisées sur ce seul fil ; noms constants.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(None)?;
        for classe in [w!("Shell_TrayWnd"), w!("TrayNotifyWnd")] {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: instance.into(),
                lpszClassName: classe,
                ..Default::default()
            });
        }
        let (l, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let barre = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            w!("Shell_TrayWnd"),
            PCWSTR::null(),
            WS_POPUP,
            0,
            h - HAUTEUR,
            l,
            HAUTEUR,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        // Des applications cherchent cet enfant pour savoir où sont les icônes.
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("TrayNotifyWnd"),
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE,
            l - 1,
            0,
            1,
            1,
            Some(barre),
            None,
            Some(instance.into()),
            None,
        )?;
        // Une application moins privilégiée doit aussi pouvoir poser son icône.
        ChangeWindowMessageFilterEx(barre, WM_COPYDATA, MSGFLT_ALLOW, None)?;
        SetTimer(Some(barre), 1, 1000, None);
        let _ = ShowWindow(barre, SW_SHOWNOACTIVATE);
        note("BARRE visible");

        // Non documenté : Winlogon attendrait ce signal avant de montrer le bureau.
        match OpenEventW(EVENT_MODIFY_STATE, false, w!("ShellDesktopSwitchEvent")) {
            Ok(e) => note(&format!(
                "SIGNAL ShellDesktopSwitchEvent : {:?}",
                SetEvent(e)
            )),
            Err(e) => note(&format!("SIGNAL ShellDesktopSwitchEvent : absent, {e}")),
        }

        // Les applications déjà ouvertes reposent leur icône.
        let creee = RegisterWindowMessageW(w!("TaskbarCreated"));
        PostMessageW(Some(HWND_BROADCAST), creee, WPARAM(0), LPARAM(0))?;

        let mut m = MSG::default();
        while GetMessageW(&raw mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&raw const m);
            DispatchMessageW(&raw const m);
        }
    }
    Ok(())
}
