//! L'autre voie : les miniatures de DWM. Windows les tient à jour lui-même, sans rien copier
//! chez nous. On ne peut que les découper et les étirer : la réfraction se fait par bandes, et
//! la teinte ne peut pas suivre ce qu'il y a dessous.

use std::collections::HashMap;

use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Dwm::{
        DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE,
        DWM_TNP_VISIBLE, DwmRegisterThumbnail, DwmUnregisterThumbnail,
        DwmUpdateThumbnailProperties,
    },
    UI::WindowsAndMessaging::{
        SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, ShowWindow,
    },
};

use crate::{derriere::fenetres, gpu::Res, vitre};

const BANDES: i32 = 13;
const PAS: i32 = 2;

pub(crate) struct Miniatures {
    pub(crate) hwnd: HWND,
    pub(crate) rect: RECT,
    seulement: Vec<u32>,
    /// Par fenêtre : le centre, puis les bandes du haut et du bas.
    posees: HashMap<isize, Vec<isize>>,
    ordre: Vec<isize>,
}

impl Miniatures {
    pub(crate) fn new(rect: RECT, seulement: Vec<u32>) -> Res<Self> {
        let hwnd = vitre::cree_fenetre(rect, true, false)?;
        // SAFETY: fenêtre de ce fil.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        let mut m = Self {
            hwnd,
            rect,
            seulement,
            posees: HashMap::new(),
            ordre: Vec::new(),
        };
        m.pose()?;
        Ok(m)
    }

    fn retire(&mut self) {
        for t in self.posees.drain().flat_map(|(_, v)| v) {
            // SAFETY: miniature enregistrée par nous, retirée une fois.
            let _ = unsafe { DwmUnregisterThumbnail(t) };
        }
    }

    /// Les miniatures s'empilent dans l'ordre où on les enregistre.
    pub(crate) fn pose(&mut self) -> Res<()> {
        let mut v = fenetres(self.hwnd, self.rect, Some(&self.seulement));
        v.reverse();
        let ordre: Vec<isize> = v.iter().map(|(h, _)| h.0 as isize).collect();
        if ordre != self.ordre {
            self.retire();
            self.ordre = ordre;
        }
        let l = self.rect.right - self.rect.left;
        let h = self.rect.bottom - self.rect.top;
        let b = BANDES * PAS;
        // (haut, hauteur, décalage de la source)
        let mut bandes = vec![(b, h - 2 * b, 0)];
        for i in 0..BANDES {
            let u = 1.0 - (i as f32 + 0.5) / BANDES as f32;
            let d = (44.0 * u * u * u) as i32;
            bandes.push((i * PAS, PAS, d));
            bandes.push((h - (i + 1) * PAS, PAS, -d));
        }
        for (f, r) in v {
            let liste = self.posees.entry(f.0 as isize).or_default();
            for (i, (y, haut, d)) in bandes.iter().enumerate() {
                let t = match liste.get(i) {
                    Some(t) => *t,
                    None => {
                        // SAFETY: deux fenêtres de premier niveau, la première à nous.
                        let t = unsafe { DwmRegisterThumbnail(self.hwnd, f)? };
                        liste.push(t);
                        t
                    }
                };
                // Zone de la fenêtre vue par cette bande, dans le repère de la vitre.
                let haut_vu = (r.top - self.rect.top).max(y + d);
                let bas_vu = (r.bottom - self.rect.top).min(y + d + haut);
                let g = (r.left - self.rect.left).max(0);
                let dr = (r.right - self.rect.left).min(l);
                let visible = bas_vu > haut_vu && dr > g;
                let p = DWM_THUMBNAIL_PROPERTIES {
                    // Un rectangle vide est refusé : une bande cachée ne donne que sa visibilité.
                    dwFlags: if visible {
                        DWM_TNP_RECTDESTINATION
                            | DWM_TNP_RECTSOURCE
                            | DWM_TNP_VISIBLE
                            | DWM_TNP_OPACITY
                    } else {
                        DWM_TNP_VISIBLE
                    },
                    rcDestination: RECT {
                        left: g,
                        top: haut_vu - d,
                        right: dr,
                        bottom: bas_vu - d,
                    },
                    rcSource: RECT {
                        left: g + self.rect.left - r.left,
                        top: haut_vu + self.rect.top - r.top,
                        right: dr + self.rect.left - r.left,
                        bottom: bas_vu + self.rect.top - r.top,
                    },
                    opacity: 255,
                    fVisible: visible.into(),
                    fSourceClientAreaOnly: false.into(),
                };
                // SAFETY: propriétés locales.
                unsafe { DwmUpdateThumbnailProperties(t, &p)? };
            }
        }
        Ok(())
    }

    pub(crate) fn va(&mut self, x: i32, y: i32) -> Res<()> {
        let r = &mut self.rect;
        let (l, h) = (r.right - r.left, r.bottom - r.top);
        *r = RECT {
            left: x,
            top: y,
            right: x + l,
            bottom: y + h,
        };
        // SAFETY: fenêtre de ce fil.
        unsafe {
            SetWindowPos(
                self.hwnd,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )?;
        }
        self.pose()
    }
}

impl Drop for Miniatures {
    fn drop(&mut self) {
        self.retire();
    }
}
