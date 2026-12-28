//! Icônes et vignettes, par `IShellItemImageFactory`.

use std::io::{self, Read, Write};

use outreverre_ipc::{COTE_MAX, DemandeImage, Image};
use windows::{
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::{
            BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS,
            DeleteDC, DeleteObject, GetDIBits, GetObjectW, HBITMAP,
        },
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            Diagnostics::Debug::{
                SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SEM_NOOPENFILEERRORBOX, SetErrorMode,
            },
        },
        UI::Shell::{
            IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY,
            SIIGBF_RESIZETOFIT,
        },
    },
    core::{PCWSTR, Result},
};

pub(crate) fn sert(entree: &mut impl Read, sortie: &mut impl Write) -> io::Result<()> {
    // SAFETY: réglages de ce processus, avant tout autre appel. Aucune boîte d'erreur ne doit
    // s'afficher pour une extension qui plante, ni pour un lecteur vide.
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    loop {
        let d = DemandeImage::lit(entree)?;
        image(d).unwrap_or_default().ecrit(sortie)?;
    }
}

fn image(d: DemandeImage) -> Result<Image> {
    // Pannes provoquées, pour les tests seulement.
    #[cfg(debug_assertions)]
    match String::from_utf16_lossy(&d.chemin).as_str() {
        "?plante" => std::process::abort(),
        "?fige" => std::thread::sleep(std::time::Duration::from_secs(3600)),
        _ => {}
    }
    let mut chemin = d.chemin;
    chemin.push(0);
    let cote = i32::from(d.cote);
    let genre = if d.icone_seule {
        SIIGBF_ICONONLY
    } else {
        SIIGBF_RESIZETOFIT
    };
    // SAFETY: chemin terminé par zéro, COM ouvert par `sert`, bitmap détruit une seule fois.
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(chemin.as_ptr()), None)?;
        let bitmap = f.GetImage(SIZE { cx: cote, cy: cote }, genre)?;
        let i = pixels(bitmap);
        let _ = DeleteObject(bitmap.into());
        Ok(i.unwrap_or_default())
    }
}

fn pixels(bitmap: HBITMAP) -> Option<Image> {
    let mut b = BITMAP::default();
    // SAFETY: structure locale à la bonne taille.
    let lu = unsafe {
        GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut b).cast()),
        )
    };
    let largeur = u16::try_from(b.bmWidth).ok()?;
    let hauteur = u16::try_from(b.bmHeight).ok()?;
    if lu == 0 || largeur > COTE_MAX || hauteur > COTE_MAX {
        return None;
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: i32::from(largeur),
            // Négatif : première ligne en haut.
            biHeight: -i32::from(hauteur),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut p = vec![0_u8; usize::from(largeur) * usize::from(hauteur) * 4];
    // SAFETY: le tampon fait exactement hauteur lignes de largeur pixels de 32 bits.
    let lignes = unsafe {
        let dc = CreateCompatibleDC(None);
        let n = GetDIBits(
            dc,
            bitmap,
            0,
            u32::from(hauteur),
            Some(p.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        n
    };
    if lignes == 0 {
        return None;
    }
    redresse(&mut p);
    Some(Image {
        largeur,
        hauteur,
        pixels: p,
    })
}

/// Le Shell prémultiplie les couleurs par l'alpha, ou laisse un alpha nul aux images opaques.
fn redresse(p: &mut [u8]) {
    let (points, _) = p.as_chunks_mut::<4>();
    if points.iter().all(|[.., a]| *a == 0) {
        for [.., a] in points {
            *a = 255;
        }
        return;
    }
    for [b, v, r, a] in points {
        if *a != 0 && *a != 255 {
            for c in [b, v, r] {
                *c = (u16::from(*c) * 255 / u16::from(*a)).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha() {
        let mut p = [10, 20, 30, 0];
        redresse(&mut p);
        assert_eq!(p, [10, 20, 30, 255]);
        let mut p = [64, 0, 128, 128, 1, 2, 3, 255];
        redresse(&mut p);
        assert_eq!(p, [127, 0, 255, 128, 1, 2, 3, 255]);
    }
}
