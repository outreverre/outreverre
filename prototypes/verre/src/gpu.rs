//! Le strict nécessaire de Direct3D 11 : cibles, nuanceurs, horodatages, relecture.

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP, D3D_SHADER_MACRO, ID3DBlob,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;
use windows::core::{Interface, PCSTR, s};

pub(crate) type Res<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Debug)]
pub(crate) struct Gpu {
    pub(crate) dev: ID3D11Device,
    pub(crate) ctx: ID3D11DeviceContext,
    pub(crate) carte: String,
}

#[derive(Debug)]
pub(crate) struct Image {
    pub(crate) tex: ID3D11Texture2D,
    pub(crate) srv: ID3D11ShaderResourceView,
    pub(crate) rtv: ID3D11RenderTargetView,
    pub(crate) l: u32,
    pub(crate) h: u32,
}

#[derive(Debug)]
pub(crate) struct Passe {
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
}

fn cree<T>(o: Option<T>) -> Res<T> {
    o.ok_or_else(|| "Direct3D n'a pas rendu l'objet demandé".into())
}

impl Gpu {
    pub(crate) fn new() -> Res<Self> {
        let (mut dev, mut ctx) = (None, None);
        // SAFETY: les pointeurs de sortie visent des variables locales vivantes.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut ctx),
            )?;
        }
        let (dev, ctx) = (cree(dev)?, cree(ctx)?);
        // SAFETY: appels COM sans pointeur brut, sur un périphérique valide.
        let desc = unsafe { dev.cast::<IDXGIDevice>()?.GetAdapter()?.GetDesc()? };
        let carte = String::from_utf16_lossy(&desc.Description)
            .trim_end_matches('\0')
            .to_owned();
        Ok(Self { dev, ctx, carte })
    }

    /// Texture servant de cible et de source, avec tous ses niveaux réduits.
    pub(crate) fn image(&self, l: u32, h: u32) -> Res<Image> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: l,
            Height: h,
            MipLevels: 0,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        };
        let (mut tex, mut srv, mut rtv) = (None, None, None);
        // SAFETY: `desc` et les sorties sont des variables locales vivantes ; les vues
        // sont créées sur la texture qui vient de l'être.
        unsafe {
            self.dev.CreateTexture2D(&desc, None, Some(&mut tex))?;
            let t = cree(tex.clone())?;
            self.dev
                .CreateShaderResourceView(&t, None, Some(&mut srv))?;
            self.dev.CreateRenderTargetView(&t, None, Some(&mut rtv))?;
        }
        Ok(Image {
            tex: cree(tex)?,
            srv: cree(srv)?,
            rtv: cree(rtv)?,
            l,
            h,
        })
    }

    pub(crate) fn passe(&self, source: &str, macros: &[(PCSTR, PCSTR)]) -> Res<Passe> {
        let mut defs: Vec<_> = macros
            .iter()
            .map(|(n, v)| D3D_SHADER_MACRO {
                Name: *n,
                Definition: *v,
            })
            .collect();
        defs.push(D3D_SHADER_MACRO::default());
        let (v, p) = (
            compile(source, &defs, s!("vs"), s!("vs_5_0"))?,
            compile(source, &defs, s!("ps"), s!("ps_5_0"))?,
        );
        let (mut vs, mut ps) = (None, None);
        // SAFETY: les tranches viennent du compilateur et vivent jusqu'à la fin du bloc.
        unsafe {
            self.dev
                .CreateVertexShader(octets(&v), None, Some(&mut vs))?;
            self.dev
                .CreatePixelShader(octets(&p), None, Some(&mut ps))?;
        }
        Ok(Passe {
            vs: cree(vs)?,
            ps: cree(ps)?,
        })
    }

    pub(crate) fn constantes<T>(&self) -> Res<ID3D11Buffer> {
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: size_of::<T>() as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let mut b = None;
        // SAFETY: `desc` et la sortie sont des variables locales vivantes.
        unsafe { self.dev.CreateBuffer(&desc, None, Some(&mut b))? };
        cree(b)
    }

    /// `T` est un `repr(C)` de la taille du tampon, créé par `constantes::<T>`.
    pub(crate) fn remplit<T: Copy>(&self, b: &ID3D11Buffer, v: &T) {
        // SAFETY: `v` couvre exactement la taille du tampon, lu avant le retour.
        unsafe {
            self.ctx
                .UpdateSubresource(b, 0, None, std::ptr::from_ref(v).cast(), 0, 0)
        };
    }

    /// Échantillonneur bilinéaire et mélange en alpha prémultiplié.
    pub(crate) fn etats(&self) -> Res<(ID3D11SamplerState, ID3D11BlendState)> {
        let sd = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        let cible = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: D3D11_BLEND_ONE,
            DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        let bd = D3D11_BLEND_DESC {
            RenderTarget: [cible; 8],
            ..Default::default()
        };
        let (mut s, mut b) = (None, None);
        // SAFETY: descriptions et sorties sont des variables locales vivantes.
        unsafe {
            self.dev.CreateSamplerState(&sd, Some(&mut s))?;
            self.dev.CreateBlendState(&bd, Some(&mut b))?;
        }
        Ok((cree(s)?, cree(b)?))
    }

    /// Dessine un quadrilatère. La source est détachée après coup, pour pouvoir
    /// redevenir cible à la passe suivante.
    pub(crate) fn dessine(
        &self,
        passe: &Passe,
        cible: &Image,
        sources: [Option<&Image>; 2],
        melange: Option<&ID3D11BlendState>,
        ech: &ID3D11SamplerState,
        tampons: &[Option<ID3D11Buffer>],
    ) {
        let vues = sources.map(|s| s.map(|s| &s.srv));
        self.dessine_vues(passe, cible, vues, melange, ech, tampons);
    }

    /// Comme `dessine`, avec des sources que nous n'avons pas créées.
    pub(crate) fn dessine_vues(
        &self,
        passe: &Passe,
        cible: &Image,
        sources: [Option<&ID3D11ShaderResourceView>; 2],
        melange: Option<&ID3D11BlendState>,
        ech: &ID3D11SamplerState,
        tampons: &[Option<ID3D11Buffer>],
    ) {
        let vue = D3D11_VIEWPORT {
            Width: cible.l as f32,
            Height: cible.h as f32,
            MaxDepth: 1.0,
            ..Default::default()
        };
        let c = &self.ctx;
        // SAFETY: tous les objets appartiennent à ce périphérique et vivent pendant l'appel ;
        // Direct3D garde ses propres références.
        unsafe {
            c.OMSetRenderTargets(Some(&[Some(cible.rtv.clone())]), None);
            c.OMSetBlendState(melange, None, u32::MAX);
            c.RSSetViewports(Some(&[vue]));
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            c.VSSetShader(&passe.vs, None);
            c.PSSetShader(&passe.ps, None);
            c.VSSetConstantBuffers(0, Some(tampons));
            c.PSSetConstantBuffers(0, Some(tampons));
            c.PSSetSamplers(0, Some(&[Some(ech.clone())]));
            c.PSSetShaderResources(0, Some(&sources.map(|s| s.cloned())));
            c.Draw(4, 0);
            c.PSSetShaderResources(0, Some(&[None, None]));
        }
    }

    pub(crate) fn niveaux(&self, i: &Image) {
        // SAFETY: la texture a été créée avec `GENERATE_MIPS`.
        unsafe { self.ctx.GenerateMips(&i.srv) };
    }

    /// Copie la zone de `de` qui commence en (x, y) et a la taille de `vers`.
    pub(crate) fn preleve(&self, de: &Image, vers: &Image, x: u32, y: u32) {
        let zone = D3D11_BOX {
            left: x,
            top: y,
            front: 0,
            right: (x + vers.l).min(de.l),
            bottom: (y + vers.h).min(de.h),
            back: 1,
        };
        // SAFETY: la zone est bornée par les deux textures, de même format.
        unsafe {
            self.ctx.OMSetRenderTargets(None, None);
            self.ctx
                .CopySubresourceRegion(&vers.tex, 0, 0, 0, 0, &de.tex, 0, Some(&zone));
        }
    }

    /// Relit l'image en RVBA, sans marge de ligne.
    pub(crate) fn relit(&self, i: &Image) -> Res<Vec<u8>> {
        let mut out = Vec::with_capacity((i.l * i.h * 4) as usize);
        // SAFETY: la texture de relecture a la taille de la source ; chaque ligne lue
        // reste dans la zone projetée, qui n'est plus utilisée après `Unmap`.
        unsafe {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            i.tex.GetDesc(&mut d);
            d.MipLevels = 1;
            d.Usage = D3D11_USAGE_STAGING;
            d.BindFlags = 0;
            d.MiscFlags = 0;
            d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut t = None;
            self.dev.CreateTexture2D(&d, None, Some(&mut t))?;
            let t = cree(t)?;
            self.ctx
                .CopySubresourceRegion(&t, 0, 0, 0, 0, &i.tex, 0, None);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&t, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            for y in 0..i.h {
                let ligne = m.pData.cast::<u8>().add((y * m.RowPitch) as usize);
                out.extend_from_slice(std::slice::from_raw_parts(ligne, (i.l * 4) as usize));
            }
            self.ctx.Unmap(&t, 0);
        }
        Ok(out)
    }
}

impl Gpu {
    /// Relit une zone d'une texture BVRA étrangère, en RVBA opaque.
    // Sert au prototype (f), qui reprend ce fichier.
    #[allow(dead_code)]
    pub(crate) fn relit_zone(&self, t: &ID3D11Texture2D, z: RECT) -> Res<(Vec<u8>, u32, u32)> {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: sortie locale.
        unsafe { t.GetDesc(&mut d) };
        let zone = D3D11_BOX {
            left: z.left as u32,
            top: z.top as u32,
            front: 0,
            right: (z.right as u32).min(d.Width),
            bottom: (z.bottom as u32).min(d.Height),
            back: 1,
        };
        let (l, h) = (zone.right - zone.left, zone.bottom - zone.top);
        let copie = self.image(l, h)?;
        d.Width = l;
        d.Height = h;
        d.MipLevels = 1;
        d.Usage = D3D11_USAGE_DEFAULT;
        d.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
        d.MiscFlags = 0;
        d.CPUAccessFlags = 0;
        let mut n = None;
        // SAFETY: zone bornée par la source, destination de cette taille et de ce format.
        unsafe {
            self.dev.CreateTexture2D(&d, None, Some(&mut n))?;
            let n = cree(n.clone())?;
            self.ctx
                .CopySubresourceRegion(&n, 0, 0, 0, 0, t, 0, Some(&zone));
        }
        let mut px = self.relit(&Image {
            tex: cree(n)?,
            ..copie
        })?;
        for [b, _, r, a] in px.as_chunks_mut::<4>().0 {
            std::mem::swap(b, r);
            *a = 255;
        }
        Ok((px, l, h))
    }
}

fn octets(b: &ID3DBlob) -> &[u8] {
    // SAFETY: le blob garantit pointeur et taille tant qu'il vit, et l'emprunt le retient.
    unsafe { std::slice::from_raw_parts(b.GetBufferPointer().cast(), b.GetBufferSize()) }
}

fn compile(src: &str, defs: &[D3D_SHADER_MACRO], entree: PCSTR, profil: PCSTR) -> Res<ID3DBlob> {
    let (mut code, mut err) = (None, None);
    // SAFETY: `defs` se termine par une entrée nulle ; `src` est donné avec sa taille.
    let r = unsafe {
        D3DCompile(
            src.as_ptr().cast::<c_void>(),
            src.len(),
            None,
            Some(defs.as_ptr()),
            None,
            entree,
            profil,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut err),
        )
    };
    if let Err(e) = r {
        let detail = err
            .as_ref()
            .map(|b| String::from_utf8_lossy(octets(b)).into_owned());
        return Err(format!("{e} {}", detail.unwrap_or_default()).into());
    }
    cree(code)
}

/// Horodatages d'une image : N bornes, donc N-1 passes.
#[derive(Debug)]
pub(crate) struct Chrono {
    disjoint: ID3D11Query,
    bornes: Vec<ID3D11Query>,
}

impl Chrono {
    pub(crate) fn new(g: &Gpu, n: usize) -> Res<Self> {
        let q = |t| -> Res<ID3D11Query> {
            let mut o = None;
            let d = D3D11_QUERY_DESC {
                Query: t,
                MiscFlags: 0,
            };
            // SAFETY: description et sortie sont des variables locales vivantes.
            unsafe { g.dev.CreateQuery(&d, Some(&mut o))? };
            cree(o)
        };
        Ok(Self {
            disjoint: q(D3D11_QUERY_TIMESTAMP_DISJOINT)?,
            bornes: (0..n)
                .map(|_| q(D3D11_QUERY_TIMESTAMP))
                .collect::<Res<_>>()?,
        })
    }

    pub(crate) fn debut(&self, g: &Gpu) {
        // SAFETY: requête du même périphérique.
        unsafe { g.ctx.Begin(&self.disjoint) };
    }

    pub(crate) fn borne(&self, g: &Gpu, i: usize) {
        if let Some(q) = self.bornes.get(i) {
            // SAFETY: requête du même périphérique.
            unsafe { g.ctx.End(q) };
        }
    }

    /// Durées en millisecondes, ou `None` si la fréquence a changé pendant l'image.
    pub(crate) fn fin(&self, g: &Gpu) -> Res<Option<Vec<f64>>> {
        // SAFETY: requête du même périphérique.
        unsafe { g.ctx.End(&self.disjoint) };
        let d: D3D11_QUERY_DATA_TIMESTAMP_DISJOINT = attend(
            g,
            &self.disjoint,
            |d: &D3D11_QUERY_DATA_TIMESTAMP_DISJOINT| d.Frequency != 0,
        )?;
        let mut t = Vec::new();
        for q in &self.bornes {
            t.push(attend(g, q, |v: &u64| *v != 0)?);
        }
        if d.Disjoint.as_bool() {
            return Ok(None);
        }
        let ms = |a: u64, b: u64| b.saturating_sub(a) as f64 * 1000.0 / d.Frequency as f64;
        Ok(Some(
            t.iter()
                .zip(t.iter().skip(1))
                .map(|(a, b)| ms(*a, *b))
                .collect(),
        ))
    }
}

/// `GetData` rend `S_FALSE`, donc un succès, tant que la réponse n'est pas prête : on
/// reconnaît une réponse à ce qu'elle remplace la valeur nulle de départ.
fn attend<T: Default + Copy>(g: &Gpu, q: &ID3D11Query, pret: impl Fn(&T) -> bool) -> Res<T> {
    let depart = std::time::Instant::now();
    loop {
        let mut v = T::default();
        // SAFETY: `v` a la taille du résultat attendu pour ce type de requête.
        unsafe {
            g.ctx.GetData(
                q,
                Some(std::ptr::from_mut(&mut v).cast()),
                size_of::<T>() as u32,
                0,
            )?;
        }
        if pret(&v) {
            return Ok(v);
        }
        if depart.elapsed().as_secs() > 5 {
            return Err("le GPU n'a pas répondu en 5 s".into());
        }
        std::hint::spin_loop();
    }
}

fn non_noire(g: &Gpu, tex: &ID3D11Texture2D) -> Res<bool> {
    // SAFETY: texture de relecture de même taille et format ; on lit une ligne sur huit,
    // dans la zone projetée, avant `Unmap`.
    unsafe {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        tex.GetDesc(&mut d);
        d.Usage = D3D11_USAGE_STAGING;
        d.BindFlags = 0;
        d.MiscFlags = 0;
        d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut t = None;
        g.dev.CreateTexture2D(&d, None, Some(&mut t))?;
        let t = cree(t)?;
        g.ctx.CopyResource(&t, tex);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        g.ctx.Map(&t, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        let mut trouve = false;
        for y in (0..d.Height).step_by(8) {
            let ligne = m.pData.cast::<u8>().add((y * m.RowPitch) as usize);
            let ligne = std::slice::from_raw_parts(ligne, (d.Width * 4) as usize);
            trouve |= ligne
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p.iter().take(3).any(|c| *c != 0));
        }
        g.ctx.Unmap(&t, 0);
        Ok(trouve)
    }
}

/// Durée d'une prise unique de l'écran par duplication DXGI, de zéro à la première image
/// non vide. La première image rendue peut être noire : on attend alors la suivante.
/// L'image n'est jamais enregistrée : ne sortent que la durée et le nombre d'images vides.
pub(crate) fn prise_dxgi(g: &Gpu) -> Res<(f64, u32)> {
    let t = std::time::Instant::now();
    // SAFETY: appels COM sur des objets valides ; chaque image acquise est rendue avant
    // d'en demander une autre.
    unsafe {
        let sortie: IDXGIOutput1 = g
            .dev
            .cast::<IDXGIDevice>()?
            .GetAdapter()?
            .EnumOutputs(0)?
            .cast()?;
        let dup = sortie.DuplicateOutput(&g.dev)?;
        for vides in 0..20 {
            let (mut info, mut res) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
            dup.AcquireNextFrame(1000, &mut info, &mut res)?;
            let tex: ID3D11Texture2D = cree(res)?.cast()?;
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            let pleine = non_noire(g, &tex);
            drop(tex);
            dup.ReleaseFrame()?;
            if pleine? {
                return Ok((ms, vides));
            }
        }
    }
    Err("vingt images vides de suite".into())
}

/// Durée d'une prise de la zone de Démarrer (744 x 568) par GDI, jusqu'aux pixels en
/// mémoire. Rend aussi `false` si tout est noir. L'image est jetée.
pub(crate) fn prise_gdi() -> Res<(f64, bool)> {
    const L: i32 = 744;
    const H: i32 = 568;
    let t = std::time::Instant::now();
    let mut px = vec![0u32; (L * H) as usize];
    // SAFETY: les objets GDI sont créés, utilisés et libérés ici ; `px` a la taille
    // annoncée par `bi`, en 32 bits par pixel.
    let (copie, lignes) = unsafe {
        let ecran = GetDC(None);
        let mem = CreateCompatibleDC(Some(ecran));
        let bmp = CreateCompatibleBitmap(ecran, L, H);
        let ancien = SelectObject(mem, bmp.into());
        let copie = BitBlt(mem, 0, 0, L, H, Some(ecran), 0, 400, SRCCOPY);
        SelectObject(mem, ancien);
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = L;
        bi.bmiHeader.biHeight = -H;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let n = GetDIBits(
            mem,
            bmp,
            0,
            H as u32,
            Some(px.as_mut_ptr().cast()),
            &mut bi,
            DIB_RGB_COLORS,
        );
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, ecran);
        (copie, n)
    };
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    copie?;
    Ok((ms, lignes == H && px.iter().any(|p| p & 0x00ff_ffff != 0)))
}
