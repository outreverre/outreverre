//! Fond d'écran, préparé une fois pour servir de verre : flou, teinté, assez sombre pour lire.

use std::io::{self, Read, Write};

use outreverre_ipc::{DemandeFond, Fond};
use windows::{
    Win32::{
        Foundation::{GENERIC_READ, POINT, RECT},
        Graphics::{
            Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGR, IWICImagingFactory,
                WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
                WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand, WICRect,
            },
        },
        System::Com::{CLSCTX_ALL, CoCreateInstance},
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
                SetProcessDpiAwarenessContext,
            },
            Shell::{
                DESKTOP_WALLPAPER_POSITION, DWPOS_CENTER, DWPOS_FIT, DWPOS_STRETCH,
                DesktopWallpaper, IDesktopWallpaper,
            },
        },
    },
    core::{HSTRING, Result},
};

use crate::lieux::prends;

/// Presque sans flou, une image réduite se verrait : elle garde tous les pixels de l'écran.
const REDUCTION: u32 = 1;
/// Flou de la fenêtre, en pixels à 100 % : à peine de quoi adoucir, on doit reconnaître le fond.
const FLOU: f32 = 1.2;
const TEINTE: f32 = 0.1;
/// Finesse de la table qui ramène à l'écran.
const RETOUR: usize = 4096;
/// Luminances extrêmes où le texte garde un contraste de 4,5:1, clair sur sombre puis sombre sur
/// clair, compte tenu du voile de 14 % posé sous la liste.
const LUMINANCE_SOMBRE: f32 = 0.145;
const LUMINANCE_CLAIRE: f32 = 0.25;

pub(crate) fn prepare(entree: &mut impl Read, sortie: &mut impl Write) -> io::Result<()> {
    let d = DemandeFond::lit(entree)?;
    // SAFETY: réglage de ce processus, avant toute mesure d'écran.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    fond(&d).unwrap_or_default().ecrit(sortie)
}

fn fond(d: &DemandeFond) -> Result<Fond> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut ppp, mut y) = (96, 96);
    // SAFETY: sorties locales, objets COM vivants, textes libérés par `prends`.
    let (chemin, position, couleur) = unsafe {
        let ecran = MonitorFromPoint(POINT { x: d.x, y: d.y }, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(ecran, &mut info).ok()?;
        let _ = GetDpiForMonitor(ecran, MDT_EFFECTIVE_DPI, &mut ppp, &mut y);
        let f: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        let mut chemin = String::new();
        for i in 0..f.GetMonitorDevicePathCount()? {
            let id = HSTRING::from(prends(f.GetMonitorDevicePathAt(i)?));
            if f.GetMonitorRECT(&id).is_ok_and(|r| r == info.rcMonitor) {
                chemin = f.GetWallpaper(&id).map(prends).unwrap_or_default();
            }
        }
        (chemin, f.GetPosition()?, f.GetBackgroundColor()?.0)
    };
    // Pour essayer un autre fond sans toucher au réglage de l'utilisateur.
    #[cfg(debug_assertions)]
    let chemin = std::env::var("OUTREVERRE_FOND").unwrap_or(chemin);
    let r = info.rcMonitor;
    let modifie = std::fs::metadata(&chemin).and_then(|m| m.modified()).ok();
    let signature = format!("{chemin}|{modifie:?}|{}|{couleur}|{r:?}|{ppp}", position.0);
    if signature == d.connu {
        return Ok(Fond {
            signature,
            ..Default::default()
        });
    }
    let (l, h) = taille(&r);
    let mut p = Vec::with_capacity(l * h * 4);
    let [rouge, vert, bleu, _] = couleur.to_le_bytes();
    p.resize_with(l * h, || [bleu, vert, rouge, 255]);
    // Une image illisible laisse la couleur du bureau, comme Windows.
    if !chemin.is_empty() {
        let _ = pose(&chemin, position, &mut p, l, h);
    }
    let ecart = FLOU * ppp as f32 / 96.0 / REDUCTION as f32;
    // Trois boîtes de rayon r ont un écart type de racine(r² + r).
    let rayon = (((4.0 * ecart * ecart + 1.0).sqrt() - 1.0) / 2.0).round() as usize;
    let mut flou = p.clone();
    for _ in 0..3 {
        floute(&mut flou, l, h, rayon);
    }
    let clair = teinte(&mut p, &mut flou);
    Ok(Fond {
        signature,
        largeur: l as u32,
        hauteur: h as u32,
        clair,
        net: p.into_flattened(),
        flou: flou.into_flattened(),
    })
}

fn taille(r: &RECT) -> (usize, usize) {
    let cote = |a: i32, b: i32| (b.abs_diff(a) / REDUCTION).clamp(1, 4096) as usize;
    (cote(r.left, r.right), cote(r.top, r.bottom))
}

/// Taille de l'image une fois posée sur un écran de `l` par `h`. Elle peut déborder.
fn posee(
    position: DESKTOP_WALLPAPER_POSITION,
    (il, ih): (u32, u32),
    l: usize,
    h: usize,
) -> (u32, u32) {
    let (kl, kh) = (l as f32 / il.max(1) as f32, h as f32 / ih.max(1) as f32);
    let k = match position {
        DWPOS_STRETCH => return (l as u32, h as u32),
        DWPOS_FIT => kl.min(kh),
        DWPOS_CENTER => 1.0 / REDUCTION as f32,
        // La mosaïque et l'image étendue sur plusieurs écrans sont approchées.
        _ => kl.max(kh),
    };
    let cote = |c: u32| ((c as f32 * k).round() as u32).max(1);
    (cote(il), cote(ih))
}

fn pose(
    chemin: &str,
    position: DESKTOP_WALLPAPER_POSITION,
    p: &mut [[u8; 4]],
    l: usize,
    h: usize,
) -> Result<()> {
    // SAFETY: objets COM vivants, tampon de la taille exacte demandée.
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_ALL)?;
        let image = wic
            .CreateDecoderFromFilename(
                &HSTRING::from(chemin),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )?
            .GetFrame(0)?;
        let (mut il, mut ih) = (0, 0);
        image.GetSize(&mut il, &mut ih)?;
        let (pl, ph) = posee(position, (il, ih), l, h);
        let reduite = wic.CreateBitmapScaler()?;
        reduite.Initialize(&image, pl, ph, WICBitmapInterpolationModeFant)?;
        let bgr = wic.CreateFormatConverter()?;
        bgr.Initialize(
            &reduite,
            &GUID_WICPixelFormat32bppBGR,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        // Partie visible de l'image, centrée.
        let (vl, vh) = ((pl as usize).min(l), (ph as usize).min(h));
        let partie = WICRect {
            X: (pl as usize - vl) as i32 / 2,
            Y: (ph as usize - vh) as i32 / 2,
            Width: vl as i32,
            Height: vh as i32,
        };
        let mut t = vec![0_u8; vl * vh * 4];
        bgr.CopyPixels(&partie, vl as u32 * 4, &mut t)?;
        let (gauche, haut) = ((l - vl) / 2, (h - vh) / 2);
        for (ligne, de) in p
            .chunks_exact_mut(l)
            .skip(haut)
            .zip(t.as_chunks::<4>().0.chunks_exact(vl))
        {
            for (a, [b, v, r, _]) in ligne.iter_mut().skip(gauche).zip(de) {
                *a = [*b, *v, *r, 255];
            }
        }
    }
    Ok(())
}

/// Un passage de flou en boîte, dans les deux sens. Trois passages approchent une gaussienne.
fn floute(p: &mut [[u8; 4]], l: usize, h: usize, rayon: usize) {
    let mut sortie = vec![[0; 4]; l.max(h)];
    for ligne in p.chunks_exact_mut(l) {
        glisse(ligne, 0, 1, l, rayon, &mut sortie);
    }
    for x in 0..l {
        glisse(p, x, l, h, rayon, &mut sortie);
    }
}

/// Moyenne glissante de `n` points, de `debut` en `debut + pas`. Le bord se prolonge.
fn glisse(
    p: &mut [[u8; 4]],
    debut: usize,
    pas: usize,
    n: usize,
    rayon: usize,
    sortie: &mut [[u8; 4]],
) {
    let point = |p: &[[u8; 4]], i: isize| {
        let i = i.clamp(0, n as isize - 1) as usize;
        p.get(debut + i * pas).copied().unwrap_or_default()
    };
    let r = rayon as isize;
    let large = (2 * rayon + 1) as u32;
    let mut somme = [0_u32; 4];
    for i in -r..=r {
        for (s, c) in somme.iter_mut().zip(point(p, i)) {
            *s += u32::from(c);
        }
    }
    for (i, s) in sortie.iter_mut().take(n).enumerate() {
        *s = somme.map(|c| (c / large) as u8);
        let i = i as isize;
        for ((s, plus), moins) in somme
            .iter_mut()
            .zip(point(p, i + r + 1))
            .zip(point(p, i - r))
        {
            *s = *s + u32::from(plus) - u32::from(moins);
        }
    }
    for (i, s) in sortie.iter().take(n).enumerate() {
        if let Some(a) = p.get_mut(debut + i * pas) {
            *a = *s;
        }
    }
}

fn lineaire(c: f32) -> f32 {
    let c = c / 255.0;
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Luminance relative, comme la définit le calcul de contraste du W3C.
fn luminance([b, v, r]: [f32; 3]) -> f32 {
    0.0722 * lineaire(b) + 0.7152 * lineaire(v) + 0.2126 * lineaire(r)
}

/// Inverse de [`lineaire`], arrondi.
fn ecran(l: f32) -> u8 {
    let c = if l <= 0.003_130_8 {
        l * 12.92
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    };
    (c * 255.0).round() as u8
}

/// Bleu de l'ambiance « Nuit caraïbe », en BGR : la teinte d'un fond sans couleur.
const NUIT: [f32; 3] = [82.0, 29.0, 15.0];
/// Blanc rosé de l'ambiance « Aube », en BGR.
const AUBE: [f32; 3] = [244.0, 240.0, 250.0];

/// Une ambiance : la couleur vers laquelle tirer, et la luminance que le texte exige.
#[derive(Debug, Clone, Copy)]
struct Ambiance {
    clair: bool,
    /// Couleur profonde, en lumière linéaire.
    teinte: [f32; 3],
}

impl Ambiance {
    fn new(clair: bool, moyenne: [f32; 3]) -> Self {
        let teinte = if clair {
            // Le blanc garde un peu de la couleur du fond.
            let mut t = moyenne.map(|c| 255.0 - (255.0 - c) * 0.15);
            for (t, a) in t.iter_mut().zip(AUBE) {
                *t = (*t + a) / 2.0;
            }
            t
        } else {
            let [bas, haut] =
                [f32::min, f32::max].map(|f| moyenne.into_iter().reduce(f).unwrap_or(0.0));
            let gris = 1.0 - ((haut - bas) / 40.0).min(1.0);
            let mut t = moyenne.map(|c| c * 0.2);
            for (t, nuit) in t.iter_mut().zip(NUIT) {
                *t += (nuit - *t) * gris;
            }
            t
        };
        Self {
            clair,
            teinte: teinte.map(lineaire),
        }
    }

    /// Part de teinte qu'exige ce point pour que le texte se lise. Les points déjà lisibles n'en
    /// reçoivent presque pas, et l'ordre des clartés est gardé : le dessin du fond reste visible.
    fn exige(&self, luminance: f32) -> f32 {
        let l = luminance;
        let voulue = if self.clair {
            let (min, douceur) = (LUMINANCE_CLAIRE, 0.25);
            if l >= min + douceur {
                l
            } else {
                min + douceur * ((l - min - douceur) / douceur).exp()
            }
        } else {
            let (max, douceur) = (LUMINANCE_SOMBRE, 0.07);
            if l <= max - douceur {
                l
            } else {
                max - douceur * ((max - douceur - l) / douceur).exp()
            }
        };
        let t = eclat(self.teinte);
        if (t - l).abs() < 1e-3 {
            0.0
        } else {
            ((voulue - l) / (t - l)).clamp(0.0, 1.0)
        }
    }
}

/// Luminance d'une couleur en lumière linéaire, BGR.
fn eclat([b, v, r]: [f32; 3]) -> f32 {
    0.0722 * b + 0.7152 * v + 0.2126 * r
}

/// Relève la saturation d'un tiers.
fn sature([b, v, r, _]: [u8; 4]) -> [f32; 3] {
    let c = [f32::from(b), f32::from(v), f32::from(r)];
    let gris = eclat(c);
    c.map(|c| (gris + (c - gris) * 1.33).clamp(0.0, 255.0))
}

/// Choisit l'ambiance qui teinte le moins, puis teinte les deux images. Rend « fond clair ».
fn teinte(net: &mut [[u8; 4]], flou: &mut [[u8; 4]]) -> bool {
    let mut somme = [0.0_f64; 3];
    for c in flou.iter() {
        for (s, c) in somme.iter_mut().zip(c) {
            *s += f64::from(*c);
        }
    }
    let n = flou.len().max(1) as f64;
    let moyenne = somme.map(|s| (s / n) as f32);
    let [sombre, clair] = [false, true].map(|c| Ambiance::new(c, moyenne));
    // Après le flou, un point sur sept représente ses voisins.
    let cout = |a: Ambiance| {
        flou.iter()
            .step_by(7)
            .map(|c| a.exige(luminance(sature(*c))))
            .sum::<f32>()
    };
    let a = if cout(clair) < cout(sombre) {
        clair
    } else {
        sombre
    };
    // Les puissances coûtent : deux tables suffisent, aller et retour.
    let table: Vec<f32> = (0..=255_u8).map(|c| lineaire(f32::from(c))).collect();
    let retour: Vec<u8> = (0..=RETOUR)
        .map(|i| ecran(i as f32 / RETOUR as f32))
        .collect();
    let peint = |p: &mut [[u8; 4]], base: f32| {
        for c in p {
            let mut l = sature(*c).map(|c| table.get(c as usize).copied().unwrap_or(1.0));
            let mut tire = |part: f32| {
                for (l, t) in l.iter_mut().zip(a.teinte) {
                    *l += (t - *l) * part;
                }
                eclat(l)
            };
            let eclat = tire(base);
            tire(a.exige(eclat));
            let [b, v, r] = l.map(|c| {
                let i = (c * RETOUR as f32) as usize;
                retour.get(i).copied().unwrap_or(255)
            });
            *c = [b, v, r, 255];
        }
    };
    let coeurs = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    std::thread::scope(|s| {
        for (p, base) in [(net, 0.0), (flou, TEINTE)] {
            let lot = p.len().div_ceil(coeurs).max(1);
            for lot in p.chunks_mut(lot) {
                let peint = &peint;
                s.spawn(move || peint(lot, base));
            }
        }
    });
    a.clair
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contraste(a: [f32; 3], b: [f32; 3]) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Couleurs de la fenêtre, en BGR : texte sur le verre nu, texte doux sous le voile de 14 %.
    #[test]
    fn lisible_sur_les_pires_fonds() {
        let damier = |a: [u8; 4], b: [u8; 4]| {
            let v = (0..10_000).map(move |i| if i / 50 % 2 == 0 { a } else { b });
            v.collect::<Vec<_>>()
        };
        let uni = |c: [u8; 4]| damier(c, c);
        let (blanc, noir) = ([255; 4], [0, 0, 0, 255]);
        let cas = [
            (uni(blanc), true),
            (uni(noir), false),
            (uni([0, 255, 255, 255]), true),
            (uni([255, 0, 0, 255]), false),
            (damier(blanc, noir), true),
            (damier([245, 240, 240, 255], [120, 60, 0, 255]), true),
            (damier([60, 20, 10, 255], blanc), true),
        ];
        for (p, attendu) in cas {
            let (mut net, mut flou) = (p.clone(), p);
            let clair = teinte(&mut net, &mut flou);
            assert!(clair || !attendu, "un fond clair veut l'ambiance claire");
            let (texte, doux, voile) = if clair {
                ([32.0, 20.0, 27.0], [62.0, 48.0, 54.0], 255.0)
            } else {
                ([251.0, 245.0, 242.0], [236.0, 214.0, 205.0], 0.0)
            };
            for [b, v, r, _] in net.into_iter().chain(flou) {
                let f = [b, v, r].map(f32::from);
                assert!(contraste(texte, f) >= 4.5, "{clair} {f:?}");
                let f = f.map(|c| c + (voile - c) * 0.14);
                assert!(contraste(doux, f) >= 4.5, "voilé, {clair} {f:?}");
            }
        }
    }

    /// Un fond déjà lisible n'est presque pas teinté : le verre reste transparent.
    #[test]
    fn un_fond_clair_reste_clair() {
        let mut p = vec![[240, 236, 236, 255]; 1000];
        assert!(teinte(&mut p.clone(), &mut p));
        assert!(p.iter().flatten().all(|c| *c > 230), "{:?}", p[0]);
    }

    #[test]
    fn le_flou_garde_la_moyenne_et_les_aplats() {
        let mut p = vec![[10, 20, 30, 255]; 12 * 9];
        floute(&mut p, 12, 9, 3);
        assert!(p.iter().all(|c| *c == [10, 20, 30, 255]));
        // Un point s'étale sans sortir de l'image.
        p[4 * 12 + 6] = [255; 4];
        floute(&mut p, 12, 9, 1);
        assert_eq!(p[3 * 12 + 5], p[5 * 12 + 7]);
        assert!(p[4 * 12 + 6][0] < 60 && p[0] == [10, 20, 30, 255]);
    }

    #[test]
    fn placement() {
        use windows::Win32::UI::Shell::DWPOS_FILL;
        assert_eq!(posee(DWPOS_FILL, (400, 100), 100, 100), (400, 100));
        assert_eq!(posee(DWPOS_FIT, (400, 100), 100, 100), (100, 25));
        assert_eq!(posee(DWPOS_STRETCH, (400, 100), 100, 100), (100, 100));
        assert_eq!(posee(DWPOS_CENTER, (400, 100), 100, 100), (400, 100));
    }
}
