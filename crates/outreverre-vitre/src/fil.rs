//! Le fil de la vitre : suivre la fenêtre, suivre ce qui est derrière, dessiner s'il le faut.

use std::{
    cell::Cell,
    collections::HashSet,
    sync::{Arc, PoisonError},
    time::{Duration, Instant},
};

use windows::{
    Graphics::DirectX::Direct3D11::IDirect3DDevice,
    Win32::{
        Foundation::{
            CloseHandle, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WAIT_OBJECT_0,
            WPARAM,
        },
        Graphics::{
            Direct3D11::{
                D3D11_CPU_ACCESS_READ, D3D11_MAP_FLAG_DO_NOT_WAIT, D3D11_MAP_READ,
                D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
                ID3D11BlendState, ID3D11Buffer, ID3D11SamplerState, ID3D11Texture2D,
            },
            DirectComposition::{
                DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget,
                IDCompositionVisual,
            },
            Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute},
            Dxgi::{
                Common::{
                    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_UNKNOWN,
                    DXGI_SAMPLE_DESC,
                },
                CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, DXGI_PRESENT, DXGI_SWAP_CHAIN_DESC1,
                DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
                DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice,
                IDXGIFactory2, IDXGISwapChain2,
            },
            Gdi::ClientToScreen,
        },
        System::{LibraryLoader::GetModuleHandleW, Threading::WaitForSingleObject},
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::{
                CHILDID_SELF, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
                EVENT_OBJECT_CLOAKED, EVENT_OBJECT_CREATE, EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
                GW_HWNDNEXT, GetClientRect, GetWindow, IsWindow, IsZoomed, MSG,
                MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, OBJID_WINDOW, PM_REMOVE,
                PeekMessageW, QS_ALLINPUT, RegisterClassW, SW_HIDE, SWP_NOACTIVATE,
                SWP_NOOWNERZORDER, SWP_SHOWWINDOW, SetWindowPos, ShowWindow, WINEVENT_OUTOFCONTEXT,
                WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
                WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
    core::{BOOL, Interface, s, w},
};

use crate::{
    Avis, Etat, Partage, Reglage,
    derriere::{Direct, couverte, fenetres, peripherique, visible},
    gpu::{Gpu, Image, Passe, Res},
};

/// La réfraction va chercher au-delà du bord, en pixels à 100 %.
pub(crate) const MARGE: f32 = 72.0;
/// Coins que Windows 11 donne aux fenêtres, en pixels à 100 %.
const COIN: f32 = 8.0;
/// Une fenêtre neuve a ce temps pour donner une image ; ensuite, on dessine sans elle.
const PATIENCE: Duration = Duration::from_millis(300);
/// Clarté moyenne, linéaire, où l'ambiance change. L'écart évite d'hésiter entre les deux.
const DEVIENT_CLAIR: f32 = 0.27;
const DEVIENT_SOMBRE: f32 = 0.17;

thread_local! {
    static VITRE: Cell<isize> = const { Cell::new(0) };
    /// Une fenêtre a bougé, s'est ouverte, fermée ou a changé de rang.
    static ORDRE: Cell<bool> = const { Cell::new(true) };
}

/// Doit rester identique au `cbuffer Zone` de `vitre.hlsl`.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Zone {
    pose: [f32; 4],
    cible: [f32; 2],
    dpr: f32,
    marge: f32,
    doux: [f32; 4],
    flou: f32,
    clair: f32,
    coin: f32,
    _vide: f32,
}

impl Zone {
    /// La passe du verre : `cible` et `marge` en pixels d'écran, le reste à 100 %.
    pub(crate) fn vitre(
        cible: [f32; 2],
        dpr: f32,
        marge: f32,
        regle: &Reglage,
        clair: bool,
        coin: f32,
    ) -> Self {
        let [l, h] = cible;
        Self {
            pose: [0.0; 4],
            cible,
            dpr,
            marge,
            doux: [
                regle.gauche,
                regle.haut,
                l / dpr - regle.gauche - regle.droite,
                h / dpr - regle.haut - regle.bas,
            ],
            flou: regle.flou,
            clair: f32::from(u8::from(clair)),
            coin,
            _vide: 0.0,
        }
    }
}

unsafe extern "system" fn evenement(
    _: HWINEVENTHOOK,
    _: u32,
    h: HWND,
    objet: i32,
    enfant: i32,
    _: u32,
    _: u32,
) {
    // Nos propres déplacements ne nous réveillent pas.
    if objet == OBJID_WINDOW.0 && enfant == CHILDID_SELF as i32 && h.0 as isize != VITRE.get() {
        ORDRE.set(true);
    }
}

unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: arguments du message, transmis tels quels.
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn taille(r: RECT) -> (u32, u32) {
    (
        (r.right - r.left).max(1) as u32,
        (r.bottom - r.top).max(1) as u32,
    )
}

/// Windows anime une fenêtre qu'on réduit ou qu'on agrandit, mais pas la vitre dessous : sans
/// animation, les deux restent ensemble.
fn anime(h: HWND, oui: bool) {
    let coupe = BOOL::from(!oui);
    // SAFETY: valeur locale, à la taille annoncée.
    unsafe {
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&raw const coupe).cast(),
            size_of::<BOOL>() as u32,
        );
    }
}

/// La zone que la fenêtre dessine, sur le bureau.
fn dedans(h: HWND) -> Option<RECT> {
    let (mut r, mut p) = (RECT::default(), POINT::default());
    // SAFETY: sorties locales ; une fenêtre fermée fait échouer les appels.
    unsafe {
        GetClientRect(h, &mut r).ok()?;
        ClientToScreen(h, &mut p).ok().ok()?;
    }
    (r.right > 0 && r.bottom > 0).then_some(RECT {
        left: p.x,
        top: p.y,
        right: p.x + r.right,
        bottom: p.y + r.bottom,
    })
}

/// La fenêtre posée, les crochets et ce que DirectComposition doit garder vivant.
struct Plaque {
    hwnd: HWND,
    crochets: Vec<HWINEVENTHOOK>,
    chaine: IDXGISwapChain2,
    /// Sonne quand une nouvelle image peut être présentée sans attendre.
    cadence: HANDLE,
    _compo: (
        IDCompositionDevice,
        IDCompositionTarget,
        IDCompositionVisual,
    ),
}

impl Drop for Plaque {
    fn drop(&mut self) {
        // SAFETY: tout a été créé par ce fil et se libère une fois.
        unsafe {
            for c in self.crochets.drain(..) {
                let _ = UnhookWinEvent(c);
            }
            let _ = CloseHandle(self.cadence);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

impl Plaque {
    fn new(g: &Gpu, r: RECT) -> Res<Self> {
        let (l, h) = taille(r);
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
            Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
            ..Default::default()
        };
        // SAFETY: classe et noms statiques ; les objets COM sont gardés par `Plaque`.
        unsafe {
            let module: HINSTANCE = GetModuleHandleW(None)?.into();
            // Un second enregistrement échoue sans conséquence.
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: module,
                lpszClassName: w!("OutreverreVitre"),
                ..Default::default()
            });
            let hwnd = CreateWindowExW(
                // `LAYERED` et `TRANSPARENT` ensemble laissent passer les clics.
                WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT,
                w!("OutreverreVitre"),
                w!(""),
                WS_POPUP,
                r.left,
                r.top,
                l as i32,
                h as i32,
                None,
                None,
                Some(module),
                None,
            )?;
            VITRE.set(hwnd.0 as isize);
            let crochets = [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND),
                (EVENT_OBJECT_CREATE, EVENT_OBJECT_LOCATIONCHANGE),
                (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
            ]
            .map(|(de, a)| {
                SetWinEventHook(de, a, None, Some(evenement), 0, 0, WINEVENT_OUTOFCONTEXT)
            })
            .into();
            let usine: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let dxgi: IDXGIDevice = g.dev.cast()?;
            let chaine: IDXGISwapChain2 = usine
                .CreateSwapChainForComposition(&dxgi, &desc, None)?
                .cast()?;
            chaine.SetMaximumFrameLatency(1)?;
            let compo: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let cible = compo.CreateTargetForHwnd(hwnd, true)?;
            let visuel = compo.CreateVisual()?;
            visuel.SetContent(&chaine)?;
            cible.SetRoot(&visuel)?;
            compo.Commit()?;
            Ok(Self {
                hwnd,
                crochets,
                cadence: chaine.GetFrameLatencyWaitableObject(),
                chaine,
                _compo: (compo, cible, visuel),
            })
        }
    }
}

struct Fil<'a> {
    // Les captures et la plaque partent avant la carte graphique.
    directs: Vec<Direct>,
    p: Plaque,
    fenetre: HWND,
    partage: &'a Arc<Partage>,
    avis: &'a dyn Fn(Avis),
    g: Gpu,
    d: IDirect3DDevice,
    refus: HashSet<isize>,
    rect: RECT,
    dpr: f32,
    marge: i32,
    source: Image,
    cible: Image,
    moyenne: ID3D11Texture2D,
    pose: Passe,
    verre: Passe,
    cb: ID3D11Buffer,
    ech: ID3D11SamplerState,
    melange: ID3D11BlendState,
    clair: Option<bool>,
    /// La couleur moyenne est en route depuis la carte graphique.
    mesure: bool,
    montree: bool,
    annoncee: bool,
    neuve: Instant,
}

fn images(g: &Gpu, r: RECT, marge: i32) -> Res<(Image, Image, ID3D11Texture2D)> {
    let (l, h) = taille(r);
    let source = g.image(l + 2 * marge as u32, h + 2 * marge as u32)?;
    let mut d = D3D11_TEXTURE2D_DESC::default();
    let mut t = None;
    // SAFETY: description et sortie locales.
    unsafe {
        source.tex.GetDesc(&mut d);
        d.Width = 1;
        d.Height = 1;
        d.MipLevels = 1;
        d.Usage = D3D11_USAGE_STAGING;
        d.BindFlags = 0;
        d.MiscFlags = 0;
        d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        g.dev.CreateTexture2D(&d, None, Some(&mut t))?;
    }
    Ok((
        source,
        g.image(l, h)?,
        t.ok_or("aucune texture de lecture")?,
    ))
}

fn echelle(h: HWND) -> f32 {
    // SAFETY: lecture seule ; zéro pour une fenêtre fermée.
    (unsafe { GetDpiForWindow(h) }.max(96)) as f32 / 96.0
}

pub(crate) fn tourne(fenetre: isize, partage: &Arc<Partage>, avis: &dyn Fn(Avis)) -> Res<()> {
    let fenetre = HWND(fenetre as *mut _);
    let g = Gpu::new()?;
    let rect = dedans(fenetre).unwrap_or(RECT {
        left: 0,
        top: 0,
        right: 16,
        bottom: 16,
    });
    let dpr = echelle(fenetre);
    let marge = (MARGE * dpr).round() as i32;
    let hlsl = include_str!("vitre.hlsl");
    let (ech, melange) = g.etats()?;
    let (source, cible, moyenne) = images(&g, rect, marge)?;
    let mut f = Fil {
        directs: Vec::new(),
        p: Plaque::new(&g, rect)?,
        fenetre,
        partage,
        avis,
        d: peripherique(&g)?,
        refus: HashSet::new(),
        rect,
        dpr,
        marge,
        source,
        cible,
        moyenne,
        pose: g.passe(hlsl, &[(s!("POSE"), s!("1"))])?,
        verre: g.passe(hlsl, &[])?,
        cb: g.constantes::<Zone>()?,
        ech,
        melange,
        clair: None,
        mesure: false,
        montree: false,
        annoncee: false,
        neuve: Instant::now(),
        g,
    };
    anime(fenetre, false);
    let r = f.boucle();
    anime(fenetre, true);
    r
}

impl Fil<'_> {
    fn boucle(&mut self) -> Res<()> {
        #[cfg(debug_assertions)]
        let depart = Instant::now();
        let mut regle = Reglage::default();
        let (mut sale, mut libre) = (true, false);
        loop {
            // Pour essayer le repli : `OUTREVERRE_PANNE` fait échouer la vitre au bout de deux secondes.
            #[cfg(debug_assertions)]
            if depart.elapsed().as_secs() >= 2 && std::env::var_os("OUTREVERRE_PANNE").is_some() {
                return Err("panne d'essai".into());
            }
            let mut m = MSG::default();
            // SAFETY: message local ; les crochets sont appelés d'ici.
            unsafe {
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            }
            let Etat { reglage, fini } = *self
                .partage
                .etat
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            // SAFETY: lecture seule.
            if fini || !unsafe { IsWindow(Some(self.fenetre)) }.as_bool() {
                return Ok(());
            }
            sale |= std::mem::replace(&mut regle, reglage) != reglage;
            if ORDRE.replace(false) {
                sale |= self.suit()?;
            }
            for d in &mut self.directs {
                sale |= d.avance(&self.g, &self.d)?;
            }
            sale |= self.ambiance();
            let voit = !self.directs.is_empty();
            let attend =
                self.directs.iter().any(|d| d.vue().is_none()) && self.neuve.elapsed() < PATIENCE;
            if sale && voit && !attend {
                // SAFETY: attente nulle sur un objet à nous.
                libre |= unsafe { WaitForSingleObject(self.p.cadence, 0) } == WAIT_OBJECT_0;
                if libre {
                    self.dessine(regle)?;
                    (sale, libre) = (false, false);
                }
            }
            let mut objets = vec![self.partage.reveil.0];
            if sale && voit && !attend {
                objets.push(self.p.cadence);
            }
            let ms = if attend || self.mesure { 15 } else { 1000 };
            // SAFETY: objets vivants. La cadence, si elle sonne ici, est notée aussitôt.
            let r = unsafe {
                MsgWaitForMultipleObjectsEx(Some(&objets), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
            };
            libre |= objets.len() == 2 && r.0 == WAIT_OBJECT_0.0 + 1;
        }
    }

    /// Reprend la place de la fenêtre et la liste de ce qui est derrière. Rend vrai si l'image
    /// ne convient plus.
    fn suit(&mut self) -> Res<bool> {
        let place = dedans(self.fenetre).filter(|_| visible(self.fenetre));
        let Some(r) = place else {
            self.directs.clear();
            if self.montree {
                self.montree = false;
                // SAFETY: fenêtre de ce fil.
                let _ = unsafe { ShowWindow(self.p.hwnd, SW_HIDE) };
            }
            return Ok(false);
        };
        let dpr = echelle(self.fenetre);
        let bouge = r != self.rect;
        let change = taille(r) != taille(self.rect) || dpr != self.dpr;
        self.rect = r;
        if change {
            self.dpr = dpr;
            self.marge = (MARGE * dpr).round() as i32;
            let (l, h) = taille(r);
            (self.source, self.cible, self.moyenne) = images(&self.g, r, self.marge)?;
            self.mesure = false;
            // SAFETY: plus aucune vue sur les tampons : `dessine` rend les siennes.
            unsafe {
                self.p.chaine.ResizeBuffers(
                    0,
                    l,
                    h,
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
                )?;
            }
        }
        if self.montree || self.annoncee {
            // De retour à l'écran : la dernière image sert en attendant la suivante.
            let revient = !std::mem::replace(&mut self.montree, true);
            self.place(bouge || revient);
        }
        if couverte(self.fenetre, r) {
            // Les captures reprennent dès que la fenêtre se découvre.
            self.directs.clear();
            return Ok(false);
        }
        let m = self.marge;
        let zone = RECT {
            left: r.left - m,
            top: r.top - m,
            right: r.right + m,
            bottom: r.bottom + m,
        };
        // Avant d'être montrée, la vitre n'a pas encore son rang.
        let depuis = if self.montree {
            self.p.hwnd
        } else {
            self.fenetre
        };
        let etat = |v: &[Direct]| v.iter().map(|d| (d.hwnd, d.rect)).collect::<Vec<_>>();
        let ancien = etat(&self.directs);
        let mut avant = std::mem::take(&mut self.directs);
        for (h, r) in fenetres(depuis, zone) {
            if h == self.p.hwnd {
                continue;
            }
            if let Some(i) = avant.iter().position(|d| d.hwnd == h) {
                let mut d = avant.swap_remove(i);
                d.rect = r;
                self.directs.push(d);
            } else if !self.refus.contains(&(h.0 as isize)) {
                match Direct::new(&self.d, h, r, self.partage) {
                    Ok(d) => {
                        self.neuve = Instant::now();
                        self.directs.push(d);
                    }
                    Err(_) => {
                        self.refus.insert(h.0 as isize);
                    }
                }
            }
        }
        Ok(bouge || change || etat(&self.directs) != ancien)
    }

    /// Pose la vitre juste sous la fenêtre.
    fn place(&self, bouge: bool) {
        // SAFETY: lecture seule.
        let dessous = unsafe { GetWindow(self.fenetre, GW_HWNDNEXT) }.ok();
        if !bouge && dessous == Some(self.p.hwnd) {
            return;
        }
        let r = self.rect;
        let (l, h) = taille(r);
        // SAFETY: fenêtre de ce fil ; l'autre ne sert que de repère.
        unsafe {
            let _ = SetWindowPos(
                self.p.hwnd,
                Some(self.fenetre),
                r.left,
                r.top,
                l as i32,
                h as i32,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
            );
        }
    }

    /// Lit la couleur moyenne quand elle est arrivée. Rend vrai si l'ambiance change.
    fn ambiance(&mut self) -> bool {
        if !self.mesure {
            return false;
        }
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        let c = &self.g.ctx;
        // SAFETY: texture d'un pixel de quatre octets, lue avant `Unmap`.
        let [r, v, b, _] = unsafe {
            let sans_attendre = D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32;
            if c.Map(
                &self.moyenne,
                0,
                D3D11_MAP_READ,
                sans_attendre,
                Some(&mut m),
            )
            .is_err()
            {
                return false;
            }
            let p = m.pData.cast::<[u8; 4]>().read();
            c.Unmap(&self.moyenne, 0);
            p
        };
        self.mesure = false;
        let l = |x: u8| (f32::from(x) / 255.0).powf(2.2);
        let e = 0.2126 * l(r) + 0.7152 * l(v) + 0.0722 * l(b);
        let clair = match self.clair {
            Some(true) => e > DEVIENT_SOMBRE,
            Some(false) => e > DEVIENT_CLAIR,
            None => e > (DEVIENT_CLAIR + DEVIENT_SOMBRE) / 2.0,
        };
        let change = self.clair != Some(clair);
        self.clair = Some(clair);
        if change && self.annoncee {
            (self.avis)(Avis::Ambiance { clair });
        }
        change
    }

    fn dessine(&mut self, regle: Reglage) -> Res<()> {
        let g = &self.g;
        let base = Zone {
            pose: [0.0; 4],
            cible: [self.source.l as f32, self.source.h as f32],
            dpr: self.dpr,
            marge: 0.0,
            doux: [0.0; 4],
            flou: 0.0,
            clair: 0.0,
            coin: 0.0,
            _vide: 0.0,
        };
        let t = [Some(self.cb.clone())];
        let (gauche, haut) = (self.rect.left - self.marge, self.rect.top - self.marge);
        // SAFETY: vue du même périphérique.
        unsafe {
            g.ctx
                .ClearRenderTargetView(&self.source.rtv, &[0.05, 0.06, 0.12, 1.0])
        };
        for d in self.directs.iter().rev() {
            let (Some(vue), r) = (d.vue(), d.rect) else {
                continue;
            };
            let pose = [
                r.left - gauche,
                r.top - haut,
                r.right - r.left,
                r.bottom - r.top,
            ];
            g.remplit(
                &self.cb,
                &Zone {
                    pose: pose.map(|v| v as f32),
                    ..base
                },
            );
            let vues = [Some(vue), None];
            g.dessine_vues(
                &self.pose,
                &self.source,
                vues,
                Some(&self.melange),
                &self.ech,
                &t,
            );
        }
        // SAFETY: la source ne doit plus être une cible au moment de la réduire.
        unsafe { g.ctx.OMSetRenderTargets(None, None) };
        g.niveaux(&self.source);
        if !self.mesure {
            let dernier = self.source.l.max(self.source.h).ilog2();
            // SAFETY: le dernier niveau d'une image fait un pixel, comme la destination.
            unsafe {
                g.ctx.CopySubresourceRegion(
                    &self.moyenne,
                    0,
                    0,
                    0,
                    0,
                    &self.source.tex,
                    dernier,
                    None,
                );
            }
            self.mesure = true;
        }
        let (l, h) = (self.cible.l as f32, self.cible.h as f32);
        // SAFETY: lecture seule.
        let plein = unsafe { IsZoomed(self.fenetre) }.as_bool();
        g.remplit(
            &self.cb,
            &Zone::vitre(
                [l, h],
                self.dpr,
                self.marge as f32,
                &regle,
                self.clair.unwrap_or_default(),
                if plein { 0.0 } else { COIN },
            ),
        );
        g.dessine(
            &self.verre,
            &self.cible,
            [Some(&self.source), None],
            None,
            &self.ech,
            &t,
        );
        // SAFETY: tampon de même taille et de même format que la cible, rendu avant la suite.
        unsafe {
            g.ctx.OMSetRenderTargets(None, None);
            let tampon: ID3D11Texture2D = self.p.chaine.GetBuffer(0)?;
            g.ctx
                .CopySubresourceRegion(&tampon, 0, 0, 0, 0, &self.cible.tex, 0, None);
            self.p.chaine.Present(0, DXGI_PRESENT(0)).ok()?;
        }
        // La toute première image attend de connaître l'ambiance.
        if let Some(clair) = self.clair
            && !self.montree
        {
            self.montree = true;
            self.place(true);
            if !self.annoncee {
                self.annoncee = true;
                (self.avis)(Avis::Prete { clair });
            }
        }
        Ok(())
    }
}
