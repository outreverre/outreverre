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

/// Le flou efface les détails : la moitié des pixels suffit.
const REDUCTION: u32 = 2;
/// Flou de la fenêtre, en pixels à 100 %.
const FLOU: f32 = 7.0;
const TEINTE_MIN: f32 = 0.2;
/// Luminance la plus forte où le texte de la fenêtre garde un contraste de 4,5:1, compte tenu du
/// voile de 34 % posé sous la liste.
const LUMINANCE_MAX: f32 = 0.13;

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
    let rayon = (FLOU * ppp as f32 / 96.0 / REDUCTION as f32).round() as usize;
    for _ in 0..3 {
        floute(&mut p, l, h, rayon);
    }
    teinte(&mut p);
    Ok(Fond {
        signature,
        largeur: l as u32,
        hauteur: h as u32,
        pixels: p.into_flattened(),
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

/// Bleu de l'ambiance « Nuit caraïbe », en BGR : la teinte d'un fond sans couleur.
const NUIT: [f32; 3] = [82.0, 29.0, 15.0];

/// Relève la saturation d'un tiers, puis tire vers la couleur profonde de l'image, juste assez pour
/// que le texte reste lisible sur le point le plus clair.
fn teinte(p: &mut [[u8; 4]]) {
    let mut somme = [0_u64; 3];
    for [b, v, r, _] in p.iter() {
        for (s, c) in somme.iter_mut().zip([b, v, r]) {
            *s += u64::from(*c);
        }
    }
    let n = p.len().max(1) as f32;
    let moyenne = somme.map(|s| s as f32 / n);
    let [bas, haut] = [f32::min, f32::max].map(|f| moyenne.into_iter().reduce(f).unwrap_or(0.0));
    let gris = 1.0 - ((haut - bas) / 40.0).min(1.0);
    let mut profond = moyenne.map(|c| c * 0.2);
    for (p, nuit) in profond.iter_mut().zip(NUIT) {
        *p += (nuit - *p) * gris;
    }
    let change = |[b, v, r, _]: [u8; 4], a: f32| {
        let c = [f32::from(b), f32::from(v), f32::from(r)];
        let gris = 0.0722 * f32::from(b) + 0.7152 * f32::from(v) + 0.2126 * f32::from(r);
        let mut i = c.map(|c| (gris + (c - gris) * 1.33).clamp(0.0, 255.0));
        for (c, q) in i.iter_mut().zip(profond) {
            *c += (q - *c) * a;
        }
        i
    };
    // Après le flou, un point sur sept représente ses voisins.
    let clair = |a: f32| {
        p.iter()
            .step_by(7)
            .map(|c| luminance(change(*c, a)))
            .fold(0.0, f32::max)
    };
    let mut a = TEINTE_MIN;
    while a < 0.98 && clair(a) > LUMINANCE_MAX {
        a += 0.03;
    }
    for c in p.iter_mut() {
        let [b, v, r] = change(*c, a).map(|c| c.round() as u8);
        *c = [b, v, r, 255];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contraste(texte: [f32; 3], fond: [f32; 3]) -> f32 {
        (luminance(texte) + 0.05) / (luminance(fond) + 0.05)
    }

    /// Texte clair sur le verre nu, texte doux sur le verre voilé de 34 %.
    #[test]
    fn lisible_sur_les_pires_fonds() {
        let clair = [251.0, 245.0, 242.0];
        let doux = [208.0, 180.0, 169.0];
        let damier = (0..10_000).map(|i| if i / 50 % 2 == 0 { [255; 4] } else { [0; 4] });
        let fonds: [Vec<[u8; 4]>; 5] = [
            vec![[255; 4]; 10_000],
            vec![[0; 4]; 10_000],
            vec![[0, 255, 255, 255]; 10_000],
            vec![[255, 0, 0, 255]; 10_000],
            damier.collect(),
        ];
        for mut p in fonds {
            teinte(&mut p);
            for [b, v, r, _] in p {
                let f = [b, v, r].map(f32::from);
                assert!(contraste(clair, f) >= 4.5, "{f:?}");
                assert!(contraste(doux, f.map(|c| c * 0.66)) >= 4.5, "{f:?}");
            }
        }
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
        assert_eq!(posee(DWPOS_CENTER, (400, 100), 100, 100), (200, 50));
    }
}
