//! Le vrai nuanceur, dessiné hors écran par le moteur logiciel de Direct3D : aucune fenêtre, aucune
//! capture, et le même résultat sur toutes les machines.
//!
//! `OUTREVERRE_APERCU=<dossier>` y écrit en plus une image par fond, pour juger à l'œil.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::path::Path;

use windows::Win32::Graphics::{
    Direct3D11::{
        D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC,
        D3D11_USAGE_STAGING,
    },
    Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM,
};

use crate::{
    Reglage,
    fil::{MARGE, Zone},
    gpu::{Gpu, Image},
};

const L: u32 = 640;
const H: u32 = 400;

/// Ce qui est derrière, marge comprise : `largeur` points par ligne.
struct Fond {
    largeur: u32,
    points: Vec<[u8; 4]>,
}

fn fond(l: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 3]) -> Fond {
    let m = MARGE as u32;
    let (l, h) = (l + 2 * m, h + 2 * m);
    Fond {
        largeur: l,
        points: (0..l * h)
            .map(|i| {
                let [r, v, b] = f(i % l, i / l);
                [r, v, b, 255]
            })
            .collect(),
    }
}

fn lit(g: &Gpu, i: &Image) -> Vec<[u8; 4]> {
    let desc = D3D11_TEXTURE2D_DESC {
        MipLevels: 1,
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        MiscFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        ..g.description(i)
    };
    let (mut t, mut m) = (None, D3D11_MAPPED_SUBRESOURCE::default());
    // SAFETY: sorties locales ; chaque ligne est lue dans les limites données par `Map`.
    unsafe {
        g.dev.CreateTexture2D(&desc, None, Some(&mut t)).unwrap();
        let t = t.unwrap();
        g.ctx.CopySubresourceRegion(&t, 0, 0, 0, 0, &i.tex, 0, None);
        g.ctx.Map(&t, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
        let p = (0..i.h as usize)
            .flat_map(|y| {
                let ligne = m.pData.cast::<u8>().add(y * m.RowPitch as usize);
                std::slice::from_raw_parts(ligne.cast::<[u8; 4]>(), i.l as usize)
            })
            .copied()
            .collect();
        g.ctx.Unmap(&t, 0);
        p
    }
}

/// La vitre posée au milieu de ce fond, à 100 %.
fn rend(f: &Fond, clair: bool, flou: f32) -> Vec<[u8; 4]> {
    let g = Gpu::logiciel().unwrap();
    let m = MARGE as u32;
    let (sl, sh) = (f.largeur, f.points.len() as u32 / f.largeur);
    let (source, cible) = (
        g.image(sl, sh).unwrap(),
        g.image(sl - 2 * m, sh - 2 * m).unwrap(),
    );
    // SAFETY: `points` couvre l'image entière, à raison de quatre octets par point.
    unsafe {
        g.ctx
            .UpdateSubresource(&source.tex, 0, None, f.points.as_ptr().cast(), sl * 4, 0);
    }
    g.niveaux(&source);
    let passe = g.passe(include_str!("vitre.hlsl"), &[]).unwrap();
    let cb = g.constantes::<Zone>().unwrap();
    let (ech, _) = g.etats().unwrap();
    let r = Reglage {
        gauche: 204.0,
        haut: 48.0,
        droite: 8.0,
        bas: 8.0,
        flou,
    };
    g.remplit(
        &cb,
        &Zone::vitre([cible.l as f32, cible.h as f32], 1.0, MARGE, &r, clair, 8.0),
    );
    g.dessine(
        &passe,
        &cible,
        [Some(&source), None],
        None,
        &ech,
        &[Some(cb.clone())],
    );
    lit(&g, &cible)
}

fn luminance(p: [u8; 4]) -> f32 {
    let l = |c: u8| {
        let c = f32::from(c) / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * l(p[0]) + 0.7152 * l(p[1]) + 0.0722 * l(p[2])
}

fn contraste(a: f32, b: f32) -> f32 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

type Peintre = fn(u32, u32) -> [u8; 3];

const FONDS: [(&str, Peintre); 7] = [
    ("blanc", |_, _| [255; 3]),
    ("noir", |_, _| [0; 3]),
    ("jaune", |_, _| [255, 255, 0]),
    ("bleu", |_, _| [0, 0, 255]),
    ("rouge", |_, _| [255, 0, 0]),
    ("cyan", |_, _| [0, 255, 255]),
    ("damier", |x, y| {
        [if (x / 40 + y / 40) % 2 == 0 { 255 } else { 0 }; 3]
    }),
];

/// Le texte commence à 8 px du bord : le texte principal se lit partout sur le verre nu, et le texte
/// doux dans la liste, sous son voile de 14 %. Dans les deux ambiances, sur les pires fonds.
#[test]
fn le_texte_se_lit_sur_les_pires_fonds() {
    for (nom, f) in FONDS {
        let fond = fond(L, H, f);
        for clair in [false, true] {
            // Couleurs de `outreverre-fichiers::theme`.
            let (texte, doux, voile) = if clair {
                ([0x1b, 0x14, 0x20, 255], [0x36, 0x30, 0x3e, 255], 255.0)
            } else {
                ([0xf2, 0xf5, 0xfb, 255], [0xcd, 0xd6, 0xec, 255], 0.0)
            };
            let (texte, doux) = (luminance(texte), luminance(doux));
            for (i, p) in rend(&fond, clair, 2.5).into_iter().enumerate() {
                let (x, y) = (i as u32 % L, i as u32 / L);
                if x.min(y).min(L - 1 - x).min(H - 1 - y) < 8 {
                    continue;
                }
                let c = contraste(texte, luminance(p));
                assert!(c >= 4.5, "{nom}, clair {clair}, {x} {y} : {c} sur {p:?}");
                // La liste, comme dans `outreverre-fichiers::verre`.
                if x < 204 || y < 48 {
                    continue;
                }
                let v = p.map(|c| (f32::from(c) + (voile - f32::from(c)) * 0.14) as u8);
                let c = contraste(doux, luminance(v));
                assert!(
                    c >= 4.5,
                    "{nom}, voilé, clair {clair}, {x} {y} : {c} sur {p:?}"
                );
            }
        }
    }
}

/// Écrit les images à comparer, à partir d'une image de fond donnée.
#[test]
fn apercu() {
    let Some(sortie) = std::env::var_os("OUTREVERRE_APERCU") else {
        return;
    };
    let sortie = Path::new(&sortie);
    for nom in ["bureau-nuit", "reglages-aube", "demarrer-soufriere"] {
        let chemin = format!(
            "{}/../../docs/reference/{nom}.png",
            env!("CARGO_MANIFEST_DIR")
        );
        let i = image::open(chemin).unwrap().to_rgba8();
        let l = i.width();
        let f = Fond {
            largeur: l,
            points: i.pixels().map(|p| p.0).collect(),
        };
        let m = MARGE as u32;
        for clair in [false, true] {
            // La vitre remise à sa place, devant ce qu'elle montre.
            let mut o = i.clone();
            for (n, p) in rend(&f, clair, 2.5).into_iter().enumerate() {
                let n = n as u32;
                let (x, y) = (n % (l - 2 * m) + m, n / (l - 2 * m) + m);
                let d = o.get_pixel_mut(x, y);
                let a = 255 - u32::from(p[3]);
                for c in 0..3 {
                    d.0[c] = (u32::from(p[c]) + u32::from(d.0[c]) * a / 255).min(255) as u8;
                }
            }
            let ton = if clair { "clair" } else { "sombre" };
            o.save(sortie.join(format!("{nom}-{ton}.png"))).unwrap();
        }
    }
}
