//! Le strict nécessaire de Direct3D 11 : cibles et nuanceurs.

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
    D3D_SHADER_MACRO, ID3DBlob,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::core::{PCSTR, s};

pub(crate) type Res<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Debug)]
pub(crate) struct Gpu {
    pub(crate) dev: ID3D11Device,
    pub(crate) ctx: ID3D11DeviceContext,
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
        Self::avec(D3D_DRIVER_TYPE_HARDWARE)
    }

    /// Le moteur logiciel de Windows : lent, mais pareil partout.
    #[cfg(test)]
    pub(crate) fn logiciel() -> Res<Self> {
        Self::avec(windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP)
    }

    fn avec(pilote: D3D_DRIVER_TYPE) -> Res<Self> {
        let (mut dev, mut ctx) = (None, None);
        // SAFETY: les pointeurs de sortie visent des variables locales vivantes.
        unsafe {
            D3D11CreateDevice(
                None,
                pilote,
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
        Ok(Self { dev, ctx })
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

    #[cfg(test)]
    pub(crate) fn description(&self, i: &Image) -> D3D11_TEXTURE2D_DESC {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: sortie locale.
        unsafe { i.tex.GetDesc(&mut d) };
        d
    }

    pub(crate) fn niveaux(&self, i: &Image) {
        // SAFETY: la texture a été créée avec `GENERATE_MIPS`.
        unsafe { self.ctx.GenerateMips(&i.srv) };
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
