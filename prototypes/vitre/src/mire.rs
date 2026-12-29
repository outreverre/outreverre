//! Une fenêtre d'essai à nous, à poser derrière la vitre : aucun essai ne lit celles de l'utilisateur.

use std::time::Instant;

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect,
            PAINTSTRUCT, SetBkMode, SetTextColor, TRANSPARENT, TextOutW,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DispatchMessageW, GWLP_USERDATA, GetClientRect,
            GetMessageW, GetWindowLongPtrW, MSG, PostQuitMessage, RegisterClassW,
            SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetTimer,
            SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, ShowWindow,
            WDA_EXCLUDEFROMCAPTURE, WM_DESTROY, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        },
    },
    core::w,
};

use crate::gpu::Res;

/// Ce que fait la mire : `clair`, `sombre`, et entre deux secondes données, `anime` ou `bouge`.
#[derive(Debug, Clone, Default)]
pub(crate) struct Mire {
    pub(crate) rect: [i32; 4],
    pub(crate) clair: bool,
    pub(crate) protege: bool,
    pub(crate) anime: (f32, f32),
    pub(crate) bouge: (f32, f32),
}

impl Mire {
    pub(crate) fn args(&self) -> Vec<String> {
        let r = self.rect;
        let (a, b) = (self.anime, self.bouge);
        [
            r[0],
            r[1],
            r[2],
            r[3],
            i32::from(self.clair),
            i32::from(self.protege),
        ]
        .map(|v| v.to_string())
        .into_iter()
        .chain([a.0, a.1, b.0, b.1].map(|v| v.to_string()))
        .collect()
    }

    pub(crate) fn lit(args: &[String]) -> Option<Self> {
        let n = |i: usize| args.get(i)?.parse::<f32>().ok();
        Some(Self {
            rect: [n(0)? as i32, n(1)? as i32, n(2)? as i32, n(3)? as i32],
            clair: n(4)? > 0.0,
            protege: n(5)? > 0.0,
            anime: (n(6)?, n(7)?),
            bouge: (n(8)?, n(9)?),
        })
    }
}

struct Etat {
    m: Mire,
    depart: Instant,
}

unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: l'état est posé juste après la création et vit autant que le processus.
    unsafe {
        let etat = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Etat;
        let Some(e) = etat.as_ref() else {
            return DefWindowProcW(h, m, w, l);
        };
        let t = e.depart.elapsed().as_secs_f32();
        match m {
            WM_TIMER => {
                if (e.m.anime.0..e.m.anime.1).contains(&t) {
                    let _ = InvalidateRect(Some(h), None, false);
                }
                if (e.m.bouge.0..e.m.bouge.1).contains(&t) {
                    let pas = ((t * 3.0).sin() * 60.0) as i32;
                    let _ = SetWindowPos(
                        h,
                        None,
                        e.m.rect[0] + pas,
                        e.m.rect[1],
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            WM_PAINT => {
                let mut p = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut p);
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                let peint = |r: RECT, c: u32| {
                    let b = CreateSolidBrush(COLORREF(c));
                    FillRect(dc, &r, b);
                    let _ = DeleteObject(b.into());
                };
                let (fond, encre) = if e.m.clair {
                    (0x00ff_ffff, 0x0030_2020)
                } else {
                    (0x0050_2010, 0x00f0_e0d0)
                };
                peint(r, fond);
                for (i, c) in [0x0030_50f0, 0x0040_c080, 0x00f0_9030, 0x0020_c0f0]
                    .into_iter()
                    .enumerate()
                {
                    let x = 30 + i as i32 * 190;
                    peint(
                        RECT {
                            left: x,
                            top: r.bottom - 190,
                            right: x + 150,
                            bottom: r.bottom - 60,
                        },
                        c,
                    );
                }
                let x = 30 + ((t * 300.0) as i32 % (r.right - 160).max(1));
                peint(
                    RECT {
                        left: x,
                        top: 60,
                        right: x + 100,
                        bottom: 110,
                    },
                    0x003a_3af0,
                );
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, COLORREF(encre));
                for y in 0..(r.bottom / 26) {
                    let s: Vec<u16> = format!("Ligne {y} : une fenêtre ordinaire, lue à travers la vitre, reste reconnaissable. 0123456789")
                        .encode_utf16()
                        .collect();
                    let _ = TextOutW(dc, 20, y * 26 + 8, &s);
                }
                let _ = EndPaint(h, &p);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}

pub(crate) fn tourne(m: Mire) -> Res<()> {
    let [x, y, l, h] = m.rect;
    // SAFETY: fenêtre et état de ce fil, gardés jusqu'à la fin du processus.
    unsafe {
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(procedure),
            lpszClassName: w!("OutreverreMire"),
            ..Default::default()
        });
        let f = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("OutreverreMire"),
            w!("Outreverre, mire d'essai"),
            WS_POPUP,
            x,
            y,
            l,
            h,
            None,
            None,
            None,
            None,
        )?;
        if m.protege {
            SetWindowDisplayAffinity(f, WDA_EXCLUDEFROMCAPTURE)?;
        }
        let etat = Box::leak(Box::new(Etat {
            m,
            depart: Instant::now(),
        }));
        SetWindowLongPtrW(f, GWLP_USERDATA, std::ptr::from_ref(etat) as isize);
        let _ = ShowWindow(f, SW_SHOWNOACTIVATE);
        SetTimer(Some(f), 1, 15, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
