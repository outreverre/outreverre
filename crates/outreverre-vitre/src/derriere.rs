//! Les fenêtres situées derrière la nôtre, et leur image en direct.

use std::sync::Arc;

use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem,
            GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::{
            Direct3D11::{ID3D11ShaderResourceView, ID3D11Texture2D},
            Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Dxgi::IDXGIDevice,
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
        UI::WindowsAndMessaging::{
            GET_WINDOW_CMD, GW_HWNDNEXT, GW_HWNDPREV, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW,
            IsIconic, IsWindowVisible, WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP,
        },
    },
    core::{Interface, factory},
};

use crate::{
    Partage,
    gpu::{Gpu, Res},
};

fn attribut<T: Default>(h: HWND, a: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE) -> T {
    let mut v = T::default();
    // SAFETY: sortie locale, à la taille annoncée.
    unsafe {
        let _ = DwmGetWindowAttribute(h, a, (&raw mut v).cast(), size_of::<T>() as u32);
    }
    v
}

pub(crate) fn cadre(h: HWND) -> RECT {
    attribut(h, DWMWA_EXTENDED_FRAME_BOUNDS)
}

/// Vrai si la fenêtre se voit : ouverte, ni réduite, ni masquée par Windows.
pub(crate) fn visible(h: HWND) -> bool {
    // SAFETY: lectures seules ; un descripteur mort rend faux.
    let ouverte = unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() };
    ouverte && attribut::<u32>(h, DWMWA_CLOAKED) == 0
}

fn contient(r: &RECT, z: &RECT) -> bool {
    r.left <= z.left && r.right >= z.right && r.top <= z.top && r.bottom >= z.bottom
}

/// Une fenêtre en couches peut être transparente, même si elle couvre tout l'écran.
fn opaque(h: HWND) -> bool {
    // SAFETY: lecture seule.
    let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
    ex & (WS_EX_LAYERED.0 | WS_EX_NOREDIRECTIONBITMAP.0) == 0
}

fn voisines(depart: HWND, sens: GET_WINDOW_CMD) -> impl Iterator<Item = HWND> {
    // SAFETY: `GetWindow` échoue en bout de liste ou sur une fenêtre fermée. La borne protège
    // d'un ordre qui changerait sans cesse pendant le parcours.
    std::iter::successors(Some(depart), move |h| unsafe { GetWindow(*h, sens) }.ok())
        .skip(1)
        .take(4096)
}

/// De la plus proche à la plus lointaine, jusqu'à celle qui cache les suivantes.
pub(crate) fn fenetres(vitre: HWND, zone: RECT) -> Vec<(HWND, RECT)> {
    let mut v = Vec::new();
    for h in voisines(vitre, GW_HWNDNEXT).filter(|h| visible(*h)) {
        let r = cadre(h);
        // Beaucoup de programmes gardent une fenêtre vide, qui refuse la capture.
        let vide = r.right <= r.left || r.bottom <= r.top;
        if !vide
            && r.left < zone.right
            && r.right > zone.left
            && r.top < zone.bottom
            && r.bottom > zone.top
        {
            v.push((h, r));
            if contient(&r, &zone) && opaque(h) {
                break;
            }
        }
    }
    v
}

/// Vrai si une seule fenêtre, devant, cache toute la zone.
pub(crate) fn couverte(fenetre: HWND, zone: RECT) -> bool {
    voisines(fenetre, GW_HWNDPREV).any(|h| visible(h) && opaque(h) && contient(&cadre(h), &zone))
}

pub(crate) struct Direct {
    pub(crate) hwnd: HWND,
    pub(crate) rect: RECT,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    taille: SizeInt32,
    /// L'image reste celle de la réserve : aucune copie.
    image: Option<(Direct3D11CaptureFrame, ID3D11ShaderResourceView)>,
}

impl Drop for Direct {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

pub(crate) fn peripherique(g: &Gpu) -> Res<IDirect3DDevice> {
    // SAFETY: périphérique valide.
    Ok(unsafe { CreateDirect3D11DeviceFromDXGIDevice(&g.dev.cast::<IDXGIDevice>()?)? }.cast()?)
}

pub(crate) fn objet_fenetre(h: HWND) -> Res<GraphicsCaptureItem> {
    let i = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    // SAFETY: une fenêtre fermée fait échouer l'appel, sans plus.
    Ok(unsafe { i.CreateForWindow(h)? })
}

impl Direct {
    pub(crate) fn new(
        d: &IDirect3DDevice,
        hwnd: HWND,
        rect: RECT,
        partage: &Arc<Partage>,
    ) -> Res<Self> {
        Self::de(d, &objet_fenetre(hwnd)?, hwnd, rect, partage)
    }

    pub(crate) fn de(
        d: &IDirect3DDevice,
        item: &GraphicsCaptureItem,
        hwnd: HWND,
        rect: RECT,
        partage: &Arc<Partage>,
    ) -> Res<Self> {
        let taille = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            d,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            taille,
        )?;
        let p = partage.clone();
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            p.reveil.sonne();
            Ok(())
        }))?;
        let session = pool.CreateCaptureSession(item)?;
        session.SetIsCursorCaptureEnabled(false)?;
        // Sans bordure jaune si Windows l'accepte ; un refus la laisse.
        let _ = session.SetIsBorderRequired(false);
        session.StartCapture()?;
        Ok(Self {
            hwnd,
            rect,
            pool,
            session,
            taille,
            image: None,
        })
    }

    /// Prend la dernière image arrivée. Rend vrai s'il y en a une neuve.
    pub(crate) fn avance(&mut self, g: &Gpu, d: &IDirect3DDevice) -> Res<bool> {
        let mut neuve = false;
        while let Ok(f) = self.pool.TryGetNextFrame() {
            let t = f.ContentSize()?;
            let acces: IDirect3DDxgiInterfaceAccess = f.Surface()?.cast()?;
            let mut srv = None;
            // SAFETY: texture de notre périphérique, gardée vivante par l'image.
            unsafe {
                let tex: ID3D11Texture2D = acces.GetInterface()?;
                g.dev.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
            }
            self.image = srv.map(|s| (f, s));
            neuve = true;
            if t != self.taille && t.Width > 0 && t.Height > 0 {
                self.taille = t;
                self.pool
                    .Recreate(d, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, t)?;
                break;
            }
        }
        Ok(neuve)
    }

    pub(crate) fn vue(&self) -> Option<&ID3D11ShaderResourceView> {
        self.image.as_ref().map(|i| &i.1)
    }
}
