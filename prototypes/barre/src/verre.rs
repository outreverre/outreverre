//! La fenêtre de verre posée sous la barre GPUI, dessinée une seule fois.
//!
//! GPUI n'ouvre pas de passe de nuanceur. Le verre a donc sa propre fenêtre, composée par
//! DirectComposition, qui possède ses formes ; la barre GPUI, transparente, pose texte et
//! clics par-dessus.

use std::{mem::size_of, time::Instant};

use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Direct3D11::{ID3D11Buffer, ID3D11Texture2D},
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
            Gdi::{
                BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
                DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HGDIOBJ, ReleaseDC, SRCCOPY,
                SelectObject,
            },
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, GW_HWNDNEXT, GWLP_HWNDPARENT,
            GetWindow, HWND_TOPMOST, RegisterClassW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE,
            SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos, ShowWindow, WNDCLASSW, WS_EX_LAYERED,
            WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
            WS_EX_TRANSPARENT, WS_POPUP, WindowFromPoint,
        },
    },
    core::{Interface, w},
};

use crate::{
    gpu::{Gpu, Image, Passe, Res},
    scene::{Ambiance, Forme, rvb},
};

/// Portée du flou, de la réfraction et de l'ombre, en pixels logiques.
const MARGE: f32 = 72.0;

/// Doit rester identique au `cbuffer Scene` de `verre.hlsl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct CbScene {
    ecran: [f32; 2],
    dpr: f32,
    refraction: f32,
    origine: [f32; 2],
    source: [f32; 2],
    teinte: [f32; 3],
    claire: f32,
    contenu: [f32; 3],
    densite: f32,
    aplat: u32,
    _vide: [f32; 3],
}

/// Doit rester identique au `cbuffer Soie` de `soie.hlsl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct CbSoie {
    taille: [f32; 2],
    graine: f32,
    claire: f32,
    couleurs: [[f32; 4]; 4],
    fond: u32,
    _vide: [f32; 3],
}

/// Fenêtre inerte : ni activation, ni clic, ni redessin.
#[derive(Debug)]
pub(crate) struct Plaque {
    pub(crate) hwnd: HWND,
    pub(crate) rect: RECT,
    _chaine: IDXGISwapChain1,
    _compo: IDCompositionDevice,
    _cible: IDCompositionTarget,
    _visuel: IDCompositionVisual,
}

impl Drop for Plaque {
    fn drop(&mut self) {
        // SAFETY: fenêtre créée par ce fil, détruite une seule fois.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: appelé par Windows avec les arguments du message, transmis tels quels.
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn taille(r: RECT) -> (u32, u32) {
    (
        (r.right - r.left).max(1) as u32,
        (r.bottom - r.top).max(1) as u32,
    )
}

/// Crée la fenêtre et y présente `image`, une fois. Elle reste cachée jusqu'à `montre`.
fn plaque(g: &Gpu, rect: RECT, image: &Image) -> Res<Plaque> {
    let (l, h) = taille(rect);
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
    // SAFETY: la classe pointe vers une procédure et un nom statiques ; les objets COM sont
    // gardés par `Plaque` tant que la fenêtre vit ; `image` a la taille et le format du tampon.
    unsafe {
        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        // Un second enregistrement échoue sans conséquence : la classe existe déjà.
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: module,
            lpszClassName: w!("OutreverrePlaque"),
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            // `LAYERED` et `TRANSPARENT` ensemble laissent passer les clics vers les autres
            // applications, ombre comprise.
            WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE
                | WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_LAYERED
                | WS_EX_TRANSPARENT,
            w!("OutreverrePlaque"),
            w!("Outreverre, verre"),
            WS_POPUP,
            rect.left,
            rect.top,
            l as i32,
            h as i32,
            None,
            None,
            Some(module),
            None,
        )?;
        let usine: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
        let dxgi: IDXGIDevice = g.dev.cast()?;
        let chaine = usine.CreateSwapChainForComposition(&dxgi, &desc, None)?;
        let tampon: ID3D11Texture2D = chaine.GetBuffer(0)?;
        g.ctx
            .CopySubresourceRegion(&tampon, 0, 0, 0, 0, &image.tex, 0, None);
        chaine.Present(1, DXGI_PRESENT(0)).ok()?;
        let compo: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
        let cible = compo.CreateTargetForHwnd(hwnd, true)?;
        let visuel = compo.CreateVisual()?;
        visuel.SetContent(&chaine)?;
        cible.SetRoot(&visuel)?;
        compo.Commit()?;
        Ok(Plaque {
            hwnd,
            rect,
            _chaine: chaine,
            _compo: compo,
            _cible: cible,
            _visuel: visuel,
        })
    }
}

pub(crate) fn montre(p: &Plaque) {
    // SAFETY: fenêtre de ce fil.
    let _ = unsafe { ShowWindow(p.hwnd, SW_SHOWNOACTIVATE) };
}

/// Fait de la plaque la propriétaire de la barre : Windows garde alors la barre au-dessus.
pub(crate) fn attache(barre: HWND, p: &Plaque) {
    // SAFETY: deux fenêtres de ce fil.
    unsafe { SetWindowLongPtrW(barre, GWLP_HWNDPARENT, p.hwnd.0 as isize) };
}

/// Rend la barre à elle-même, avant de détruire la plaque.
pub(crate) fn detache(barre: HWND) {
    // SAFETY: fenêtre de ce fil.
    unsafe { SetWindowLongPtrW(barre, GWLP_HWNDPARENT, 0) };
}

/// Remonte la plaque tout en haut, comme le ferait un incident d'ordre des fenêtres.
pub(crate) fn remonte(p: &Plaque) -> Res<()> {
    // SAFETY: fenêtre de ce fil.
    unsafe {
        SetWindowPos(
            p.hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )?;
    }
    Ok(())
}

/// Vrai si `haut` se trouve au-dessus de `bas`.
pub(crate) fn au_dessus(haut: HWND, bas: HWND) -> bool {
    let mut h = haut;
    // SAFETY: `GetWindow` rend une erreur en bout de liste ou sur un handle périmé.
    while let Ok(suivante) = unsafe { GetWindow(h, GW_HWNDNEXT) } {
        if suivante == bas {
            return true;
        }
        h = suivante;
    }
    false
}

/// La fenêtre qui recevrait un clic en ce point.
pub(crate) fn sous(x: i32, y: i32) -> HWND {
    // SAFETY: sans pointeur.
    unsafe { WindowFromPoint(POINT { x, y }) }
}

/// Copie une zone de l'écran, en RVBA opaque.
pub(crate) fn prend(r: RECT) -> Res<Vec<u8>> {
    let (l, h) = taille(r);
    let infos = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: l as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: la section DIB fait `l * h * 4` octets et vit jusqu'à la copie ; chaque objet GDI
    // est libéré.
    let mut px = unsafe {
        let ecran = GetDC(None);
        let dc = CreateCompatibleDC(Some(ecran));
        let image = CreateDIBSection(Some(dc), &infos, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let ancien = SelectObject(dc, HGDIOBJ(image.0));
        let copie = BitBlt(
            dc,
            0,
            0,
            l as i32,
            h as i32,
            Some(ecran),
            r.left,
            r.top,
            SRCCOPY,
        );
        let px = std::slice::from_raw_parts(bits.cast::<u8>(), (l * h * 4) as usize).to_vec();
        SelectObject(dc, ancien);
        let _ = DeleteObject(HGDIOBJ(image.0));
        let _ = DeleteDC(dc);
        ReleaseDC(None, ecran);
        copie?;
        px
    };
    for [b, _, r, a] in px.as_chunks_mut::<4>().0 {
        std::mem::swap(b, r);
        *a = 255;
    }
    Ok(px)
}

/// Durées de la pose, en millisecondes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Durees {
    pub(crate) prise: f64,
    pub(crate) pose: f64,
}

pub(crate) struct Atelier {
    g: Gpu,
    verre: Passe,
    soie: Passe,
    cb_scene: ID3D11Buffer,
    cb_forme: ID3D11Buffer,
    cb_soie: ID3D11Buffer,
}

impl Atelier {
    pub(crate) fn new() -> Res<Self> {
        let g = Gpu::new()?;
        Ok(Self {
            verre: g.passe(include_str!("../../verre/src/verre.hlsl"), &[])?,
            soie: g.passe(include_str!("../../verre/src/soie.hlsl"), &[])?,
            cb_scene: g.constantes::<CbScene>()?,
            cb_forme: g.constantes::<Forme>()?,
            cb_soie: g.constantes::<CbSoie>()?,
            g,
        })
    }

    /// Un fond de soie à nous, pour que la capture d'essai ne montre rien du bureau.
    pub(crate) fn fond(&self, ecran: RECT, rect: RECT, a: Ambiance) -> Res<Plaque> {
        let (l, h) = taille(ecran);
        let (ech, _) = self.g.etats()?;
        let entier = self.g.image(l, h)?;
        self.g.remplit(
            &self.cb_soie,
            &CbSoie {
                taille: [l as f32, h as f32],
                graine: a.graine,
                claire: f32::from(u8::from(a.claire)),
                couleurs: a.couleurs.map(|c| {
                    let [r, v, b] = rvb(c);
                    [r, v, b, 1.0]
                }),
                fond: 0,
                _vide: [0.0; 3],
            },
        );
        let t = [Some(self.cb_soie.clone())];
        self.g
            .dessine(&self.soie, &entier, [None, None], None, &ech, &t);
        let (zl, zh) = taille(rect);
        let zone = self.g.image(zl, zh)?;
        let (x, y) = (rect.left - ecran.left, rect.top - ecran.top);
        self.g.preleve(&entier, &zone, x as u32, y as u32);
        plaque(&self.g, rect, &zone)
    }

    /// Prend l'écran sous la barre, puis y taille les îlots. `ilots` est relatif à la barre.
    /// Le bas de la plaque s'arrête à la barre, pour ne pas ombrer celle de l'Explorateur.
    pub(crate) fn verre(
        &self,
        ecran: RECT,
        barre: RECT,
        dpi: u32,
        ilots: &[Forme],
        a: Ambiance,
    ) -> Res<(Plaque, Durees)> {
        let dpr = dpi as f32 / 96.0;
        let marge = (MARGE * dpr).round() as i32;
        let rect = RECT {
            top: (barre.top - marge).max(ecran.top),
            ..barre
        };
        let source = RECT {
            left: (rect.left - marge).max(ecran.left),
            top: (rect.top - marge).max(ecran.top),
            right: (rect.right + marge).min(ecran.right),
            bottom: (rect.bottom + marge).min(ecran.bottom),
        };
        let t = Instant::now();
        let px = prend(source)?;
        let prise = t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        let (sl, sh) = taille(source);
        let nette = self.g.image(sl, sh)?;
        // SAFETY: `px` contient `sh` lignes de `sl * 4` octets, lues avant le retour.
        unsafe {
            self.g
                .ctx
                .UpdateSubresource(&nette.tex, 0, None, px.as_ptr().cast(), sl * 4, 0);
        }
        self.g.niveaux(&nette);
        let (l, h) = taille(rect);
        let cible = self.g.image(l, h)?;
        let (ech, melange) = self.g.etats()?;
        let log = |v: i32| v as f32 / dpr;
        let [teinte, ..] = a.couleurs;
        self.g.remplit(
            &self.cb_scene,
            &CbScene {
                ecran: [l as f32 / dpr, h as f32 / dpr],
                dpr,
                refraction: 1.0,
                origine: [log(source.left - rect.left), log(source.top - rect.top)],
                source: [sl as f32 / dpr, sh as f32 / dpr],
                teinte: rvb(teinte),
                claire: f32::from(u8::from(a.claire)),
                contenu: rvb(teinte),
                densite: 1.0,
                aplat: 0,
                _vide: [0.0; 3],
            },
        );
        // SAFETY: vue valide du même périphérique.
        unsafe { self.g.ctx.ClearRenderTargetView(&cible.rtv, &[0.0; 4]) };
        let tampons = [Some(self.cb_scene.clone()), Some(self.cb_forme.clone())];
        for f in ilots {
            let mut f = *f;
            f.rect[1] += log(barre.top - rect.top);
            self.g.remplit(&self.cb_forme, &f);
            self.g.dessine(
                &self.verre,
                &cible,
                [Some(&nette), None],
                Some(&melange),
                &ech,
                &tampons,
            );
        }
        let p = plaque(&self.g, rect, &cible)?;
        let pose = t.elapsed().as_secs_f64() * 1000.0;
        Ok((p, Durees { prise, pose }))
    }
}
