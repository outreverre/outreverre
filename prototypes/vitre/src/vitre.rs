//! La vitre : une fenêtre composée par DirectComposition, redessinée quand ce qui est derrière change.

use std::{
    collections::HashSet,
    sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed},
};

use windows::{
    Graphics::DirectX::Direct3D11::IDirect3DDevice,
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Direct3D11::{ID3D11BlendState, ID3D11Buffer, ID3D11SamplerState, ID3D11Texture2D},
            DirectComposition::{
                DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget,
                IDCompositionVisual,
            },
            Dxgi::{
                Common::{
                    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC,
                },
                CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, DXGI_PRESENT, DXGI_SWAP_CHAIN_DESC1,
                DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice,
                IDXGIFactory2, IDXGISwapChain1,
            },
        },
        System::Threading::CreateEventW,
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook},
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE},
            WindowsAndMessaging::{
                CHILDID_SELF, CreateWindowExW, DefWindowProcW, DispatchMessageW,
                EVENT_OBJECT_CLOAKED, EVENT_OBJECT_CREATE, EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
                GetCursorPos, IDC_ARROW, LoadCursorW, MSG, MWMO_INPUTAVAILABLE,
                MsgWaitForMultipleObjectsEx, OBJID_WINDOW, PM_REMOVE, PeekMessageW,
                PostQuitMessage, QS_ALLINPUT, RegisterClassW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
                SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, ShowWindow, WINEVENT_OUTOFCONTEXT,
                WINEVENT_SKIPOWNPROCESS, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
                WM_MOUSEMOVE, WM_QUIT, WM_RBUTTONUP, WNDCLASSW, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
                WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOPMOST, WS_POPUP,
            },
        },
    },
    core::{Interface, w},
};

use crate::{
    derriere::{Direct, fenetres, peripherique},
    gpu::{Chrono, Gpu, Image, Passe, Res},
};

/// La réfraction va chercher au-delà du bord, en pixels à 100 %.
const MARGE: f32 = 72.0;

/// Une fenêtre a bougé, s'est ouverte, fermée ou a changé de rang.
static ORDRE: AtomicBool = AtomicBool::new(true);
/// Déplacement demandé à la souris, depuis la dernière image.
static DX: AtomicI32 = AtomicI32::new(0);
static DY: AtomicI32 = AtomicI32::new(0);
static PRISE: AtomicBool = AtomicBool::new(false);
static SOURIS: [AtomicI32; 2] = [AtomicI32::new(0), AtomicI32::new(0)];

/// Doit rester identique au `cbuffer Zone` de `vitre.hlsl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Zone {
    pose: [f32; 4],
    cible: [f32; 2],
    dpr: f32,
    marge: f32,
}

unsafe extern "system" fn evenement(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    objet: i32,
    enfant: i32,
    _: u32,
    _: u32,
) {
    if objet == OBJID_WINDOW.0 && enfant == CHILDID_SELF as i32 {
        ORDRE.store(true, Relaxed);
    }
}

unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let souris = || {
        let mut p = POINT::default();
        // SAFETY: sortie locale.
        let _ = unsafe { GetCursorPos(&mut p) };
        p
    };
    match m {
        WM_LBUTTONDOWN => {
            let p = souris();
            SOURIS[0].store(p.x, Relaxed);
            SOURIS[1].store(p.y, Relaxed);
            PRISE.store(true, Relaxed);
            // SAFETY: fenêtre de ce fil.
            unsafe { SetCapture(h) };
        }
        WM_MOUSEMOVE if PRISE.load(Relaxed) => {
            let p = souris();
            DX.fetch_add(p.x - SOURIS[0].swap(p.x, Relaxed), Relaxed);
            DY.fetch_add(p.y - SOURIS[1].swap(p.y, Relaxed), Relaxed);
        }
        WM_LBUTTONUP => {
            PRISE.store(false, Relaxed);
            // SAFETY: sans pointeur.
            let _ = unsafe { ReleaseCapture() };
        }
        // SAFETY: sans pointeur.
        WM_DESTROY | WM_RBUTTONUP => unsafe { PostQuitMessage(0) },
        // SAFETY: sans pointeur.
        WM_KEYDOWN if w.0 == usize::from(VK_ESCAPE.0) => unsafe { PostQuitMessage(0) },
        // SAFETY: arguments du message, transmis tels quels.
        _ => return unsafe { DefWindowProcW(h, m, w, l) },
    }
    LRESULT(0)
}

pub(crate) struct Vitre {
    pub(crate) g: Gpu,
    pub(crate) hwnd: HWND,
    pub(crate) rect: RECT,
    pub(crate) directs: Vec<Direct>,
    pub(crate) cible: Image,
    /// Images dessinées, et temps de carte graphique relevé, en millisecondes.
    pub(crate) dessins: u32,
    pub(crate) durees: Vec<f64>,
    pub(crate) refus: HashSet<isize>,
    seulement: Option<Vec<u32>>,
    dpr: f32,
    marge: i32,
    source: Image,
    pose: Passe,
    verre: Passe,
    cb: ID3D11Buffer,
    ech: ID3D11SamplerState,
    melange: ID3D11BlendState,
    chrono: Chrono,
    d: IDirect3DDevice,
    reveil: HANDLE,
    chaine: IDXGISwapChain1,
    _compo: (
        IDCompositionDevice,
        IDCompositionTarget,
        IDCompositionVisual,
    ),
}

pub(crate) fn cree_fenetre(rect: RECT, essai: bool, composee: bool) -> Res<HWND> {
    let mut ex = WS_EX_TOPMOST;
    ex |= if essai {
        WS_EX_NOACTIVATE
    } else {
        WS_EX_APPWINDOW
    };
    if composee {
        ex |= WS_EX_NOREDIRECTIONBITMAP;
    }
    // SAFETY: classe et noms statiques ; un second enregistrement échoue sans conséquence.
    unsafe {
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(procedure),
            lpszClassName: w!("OutreverreVitre"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        let h = CreateWindowExW(
            ex,
            w!("OutreverreVitre"),
            w!("Outreverre, vitre"),
            WS_POPUP,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            None,
            None,
            None,
            None,
        )?;
        for (de, a) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_CREATE, EVENT_OBJECT_LOCATIONCHANGE),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ] {
            SetWinEventHook(
                de,
                a,
                None,
                Some(evenement),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
        }
        Ok(h)
    }
}

/// Traite les messages en attente. Rend faux quand il faut finir.
pub(crate) fn pompe() -> bool {
    let mut m = MSG::default();
    // SAFETY: message local.
    unsafe {
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            if m.message == WM_QUIT {
                return false;
            }
            DispatchMessageW(&m);
        }
    }
    true
}

pub(crate) fn attend(reveil: &[HANDLE], ms: u32) {
    // SAFETY: handles vivants.
    unsafe {
        MsgWaitForMultipleObjectsEx(Some(reveil), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    }
}

pub(crate) fn ordre_change() -> bool {
    ORDRE.swap(false, Relaxed)
}

impl Vitre {
    pub(crate) fn new(rect: RECT, seulement: Option<Vec<u32>>) -> Res<Self> {
        let g = Gpu::new()?;
        let hwnd = cree_fenetre(rect, seulement.is_some(), true)?;
        let (l, h) = (
            (rect.right - rect.left) as u32,
            (rect.bottom - rect.top) as u32,
        );
        // SAFETY: fenêtre de ce fil.
        let dpr = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0;
        let marge = (MARGE * dpr).round() as i32;
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: l,
            Height: h,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        // SAFETY: objets COM gardés par `Vitre` tant que la fenêtre vit.
        let (chaine, compo, reveil) = unsafe {
            let usine: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let dxgi: IDXGIDevice = g.dev.cast()?;
            let chaine = usine.CreateSwapChainForComposition(&dxgi, &desc, None)?;
            let compo: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let cible = compo.CreateTargetForHwnd(hwnd, true)?;
            let visuel = compo.CreateVisual()?;
            visuel.SetContent(&chaine)?;
            cible.SetRoot(&visuel)?;
            compo.Commit()?;
            (
                chaine,
                (compo, cible, visuel),
                CreateEventW(None, false, false, None)?,
            )
        };
        let hlsl = include_str!("vitre.hlsl");
        let (ech, melange) = g.etats()?;
        let mut v = Self {
            hwnd,
            rect,
            directs: Vec::new(),
            dessins: 0,
            durees: Vec::new(),
            refus: HashSet::new(),
            seulement,
            dpr,
            marge,
            cible: g.image(l, h)?,
            source: g.image(l + 2 * marge as u32, h + 2 * marge as u32)?,
            pose: g.passe(hlsl, &[(windows::core::s!("POSE"), windows::core::s!("1"))])?,
            verre: g.passe(hlsl, &[])?,
            cb: g.constantes::<Zone>()?,
            ech,
            melange,
            chrono: Chrono::new(&g, 2)?,
            d: peripherique(&g)?,
            reveil,
            chaine,
            _compo: compo,
            g,
        };
        v.avance(true)?;
        // SAFETY: fenêtre de ce fil.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        Ok(v)
    }

    fn zone(&self) -> RECT {
        let (r, m) = (self.rect, self.marge);
        RECT {
            left: r.left - m,
            top: r.top - m,
            right: r.right + m,
            bottom: r.bottom + m,
        }
    }

    /// Suit l'ordre des fenêtres, prend leurs images neuves et redessine s'il le faut.
    pub(crate) fn avance(&mut self, force: bool) -> Res<bool> {
        let (dx, dy) = (DX.swap(0, Relaxed), DY.swap(0, Relaxed));
        if dx != 0 || dy != 0 {
            self.va(self.rect.left + dx, self.rect.top + dy);
        }
        let mut bouge = force || dx != 0 || dy != 0;
        if ordre_change() || bouge {
            let etat = |v: &[Direct]| v.iter().map(|d| (d.hwnd, d.rect)).collect::<Vec<_>>();
            let ancien = etat(&self.directs);
            let mut avant = std::mem::take(&mut self.directs);
            for (h, r) in fenetres(self.hwnd, self.zone(), self.seulement.as_deref()) {
                if let Some(i) = avant.iter().position(|d| d.hwnd == h) {
                    let mut d = avant.swap_remove(i);
                    d.rect = r;
                    self.directs.push(d);
                } else if !self.refus.contains(&(h.0 as isize)) {
                    match Direct::new(&self.d, h, r, self.reveil) {
                        Ok(d) => self.directs.push(d),
                        Err(_) => {
                            self.refus.insert(h.0 as isize);
                        }
                    }
                }
            }
            // Le curseur d'un texte ou une fenêtre lointaine ne demandent pas de redessiner.
            bouge |= etat(&self.directs) != ancien;
        }
        let mut neuve = false;
        for d in &mut self.directs {
            neuve |= d.avance(&self.g, &self.d)?;
        }
        if bouge || neuve {
            self.dessine()?;
        }
        Ok(bouge || neuve)
    }

    pub(crate) fn va(&mut self, x: i32, y: i32) {
        let r = &mut self.rect;
        let (l, h) = (r.right - r.left, r.bottom - r.top);
        *r = RECT {
            left: x,
            top: y,
            right: x + l,
            bottom: y + h,
        };
        // SAFETY: fenêtre de ce fil.
        let _ = unsafe {
            SetWindowPos(
                self.hwnd,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
    }

    fn dessine(&mut self) -> Res<()> {
        let g = &self.g;
        let z = self.zone();
        self.chrono.debut(g);
        self.chrono.borne(g, 0);
        // SAFETY: vue du même périphérique.
        unsafe {
            g.ctx
                .ClearRenderTargetView(&self.source.rtv, &[0.05, 0.06, 0.12, 1.0])
        };
        let t = [Some(self.cb.clone())];
        for d in self.directs.iter().rev() {
            let (Some(vue), r) = (d.vue(), d.rect) else {
                continue;
            };
            g.remplit(
                &self.cb,
                &Zone {
                    pose: [
                        r.left - z.left,
                        r.top - z.top,
                        r.right - r.left,
                        r.bottom - r.top,
                    ]
                    .map(|v| v as f32),
                    cible: [self.source.l as f32, self.source.h as f32],
                    dpr: self.dpr,
                    marge: 0.0,
                },
            );
            g.dessine_vues(
                &self.pose,
                &self.source,
                [Some(vue), None],
                Some(&self.melange),
                &self.ech,
                &t,
            );
        }
        // SAFETY: la source ne doit plus être une cible au moment de réduire.
        unsafe { g.ctx.OMSetRenderTargets(None, None) };
        g.niveaux(&self.source);
        g.remplit(
            &self.cb,
            &Zone {
                pose: [0.0; 4],
                cible: [self.cible.l as f32, self.cible.h as f32],
                dpr: self.dpr,
                marge: self.marge as f32,
            },
        );
        g.dessine(
            &self.verre,
            &self.cible,
            [Some(&self.source), None],
            None,
            &self.ech,
            &t,
        );
        self.chrono.borne(g, 1);
        // SAFETY: tampon de même taille et de même format que la cible.
        unsafe {
            g.ctx.OMSetRenderTargets(None, None);
            let tampon: ID3D11Texture2D = self.chaine.GetBuffer(0)?;
            g.ctx
                .CopySubresourceRegion(&tampon, 0, 0, 0, 0, &self.cible.tex, 0, None);
            self.chaine.Present(1, DXGI_PRESENT(0)).ok()?;
        }
        // Relire les horodatages attend la carte graphique : une image sur trente suffit.
        if self.dessins % 30 == 5
            && let Some(d) = self.chrono.fin(g)?
        {
            self.durees.extend(d.first());
        }
        self.dessins += 1;
        Ok(())
    }

    pub(crate) fn attend(&self, ms: u32) {
        attend(&[self.reveil], ms);
    }
}

/// La vitre devant les vraies fenêtres, à déplacer à la main.
pub(crate) fn libre() -> Res<()> {
    let mut v = Vitre::new(
        RECT {
            left: 200,
            top: 140,
            right: 1260,
            bottom: 800,
        },
        None,
    )?;
    let depart = std::time::Instant::now();
    while pompe() {
        v.avance(false)?;
        v.attend(1000);
    }
    // Des nombres seulement : jamais le titre ni l'image d'une fenêtre.
    println!(
        "{} fenêtres suivies, {} refusées, {} avec bordure, {} sans image, {} dessins en {:.0} s",
        v.directs.len(),
        v.refus.len(),
        v.directs.iter().filter(|d| d.bordure).count(),
        v.directs.iter().filter(|d| d.vue().is_none()).count(),
        v.dessins,
        depart.elapsed().as_secs_f32()
    );
    Ok(())
}
