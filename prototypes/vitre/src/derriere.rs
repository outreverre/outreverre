//! Les fenêtres situées derrière la nôtre, et leur image en direct.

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
        Foundation::{HANDLE, HWND, RECT},
        Graphics::{
            Direct3D11::{ID3D11ShaderResourceView, ID3D11Texture2D},
            Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Dxgi::IDXGIDevice,
            Gdi::HMONITOR,
        },
        System::{
            Threading::SetEvent,
            WinRT::{
                Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
                Graphics::Capture::IGraphicsCaptureItemInterop,
            },
        },
        UI::WindowsAndMessaging::{
            GW_HWNDNEXT, GetWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        },
    },
    core::{Interface, factory},
};

use crate::gpu::{Gpu, Res};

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

/// De la plus proche à la plus lointaine. `seulement` limite aux processus d'essai.
pub(crate) fn fenetres(vitre: HWND, zone: RECT, seulement: Option<&[u32]>) -> Vec<(HWND, RECT)> {
    let mut v = Vec::new();
    let mut h = vitre;
    // SAFETY: `GetWindow` échoue en bout de liste ou sur une fenêtre fermée.
    while let Ok(suivante) = unsafe { GetWindow(h, GW_HWNDNEXT) } {
        h = suivante;
        let mut pid = 0;
        // SAFETY: lectures seules, sortie locale.
        let visible = unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
            IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool()
        };
        if !visible
            || seulement.is_some_and(|s| !s.contains(&pid))
            || attribut::<u32>(h, DWMWA_CLOAKED) != 0
        {
            continue;
        }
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
            // Rien ne se voit derrière une fenêtre qui couvre toute la zone.
            if r.left <= zone.left
                && r.right >= zone.right
                && r.top <= zone.top
                && r.bottom >= zone.bottom
            {
                break;
            }
        }
    }
    v
}

pub(crate) struct Direct {
    pub(crate) hwnd: HWND,
    pub(crate) rect: RECT,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    taille: SizeInt32,
    /// L'image reste celle de la réserve : aucune copie.
    image: Option<(Direct3D11CaptureFrame, ID3D11ShaderResourceView)>,
    pub(crate) images: u32,
    pub(crate) bordure: bool,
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

pub(crate) fn objet_ecran(m: HMONITOR) -> Res<GraphicsCaptureItem> {
    let i = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    // SAFETY: un écran débranché fait échouer l'appel, sans plus.
    Ok(unsafe { i.CreateForMonitor(m)? })
}

impl Direct {
    pub(crate) fn new(d: &IDirect3DDevice, hwnd: HWND, rect: RECT, reveil: HANDLE) -> Res<Self> {
        Self::de(d, &objet_fenetre(hwnd)?, hwnd, rect, reveil)
    }

    pub(crate) fn de(
        d: &IDirect3DDevice,
        item: &GraphicsCaptureItem,
        hwnd: HWND,
        rect: RECT,
        reveil: HANDLE,
    ) -> Res<Self> {
        let taille = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            d,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            taille,
        )?;
        let r = reveil.0 as isize;
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            // SAFETY: l'événement vit autant que le processus.
            unsafe { SetEvent(HANDLE(r as *mut _)) }
        }))?;
        let session = pool.CreateCaptureSession(item)?;
        session.SetIsCursorCaptureEnabled(false)?;
        // Sans demander l'accord de l'utilisateur : l'essai note si Windows l'accepte.
        let _ = session.SetIsBorderRequired(false);
        let bordure = session.IsBorderRequired().unwrap_or(true);
        session.StartCapture()?;
        Ok(Self {
            hwnd,
            rect,
            pool,
            session,
            taille,
            image: None,
            images: 0,
            bordure,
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
            self.images += 1;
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

    pub(crate) fn texture(&self) -> Option<ID3D11Texture2D> {
        let acces: IDirect3DDxgiInterfaceAccess =
            self.image.as_ref()?.0.Surface().ok()?.cast().ok()?;
        // SAFETY: texture gardée vivante par l'image.
        unsafe { acces.GetInterface() }.ok()
    }

    pub(crate) fn vue(&self) -> Option<&ID3D11ShaderResourceView> {
        self.image.as_ref().map(|i| &i.1)
    }
}
