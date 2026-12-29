//! Textes que Windows sait mieux écrire que nous : clés de tri et dates.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::{
    Win32::{
        Foundation::{FILETIME, LPARAM, SYSTEMTIME},
        Globalization::{
            DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, LCMAP_SORTKEY, LCMapStringEx,
            NORM_IGNORECASE, SORT_DIGITSASNUMBERS, TIME_NOSECONDS,
        },
        System::{
            SystemInformation::GetSystemTimeAsFileTime,
            Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTimeEx},
        },
    },
    core::PCWSTR,
};

/// Chaîne UTF-16 terminée par zéro.
pub(crate) fn large(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Chemin sans la limite de 260 caractères, et dont Windows ne retouche ni points ni espaces.
pub(crate) fn chemin_large(p: &Path) -> Vec<u16> {
    let brut: Vec<u16> = p.as_os_str().encode_wide().collect();
    const BARRE: u16 = b'\\' as u16;
    let prefixe = match brut.as_slice() {
        [BARRE, BARRE, b, ..] if *b == u16::from(b'?') || *b == u16::from(b'.') => "",
        [BARRE, BARRE, ..] => r"\\?\UNC",
        [_, c, ..] if *c == u16::from(b':') => r"\\?\",
        _ => "",
    };
    let saute = usize::from(prefixe.ends_with("UNC"));
    prefixe
        .encode_utf16()
        .chain(
            brut.into_iter()
                .skip(saute)
                .map(|c| if c == u16::from(b'/') { BARRE } else { c }),
        )
        .chain([0])
        .collect()
}

/// Clé de tri d'un nom dans la langue de l'utilisateur : casse ignorée, nombres par valeur.
#[must_use]
pub fn cle_de_tri(nom: &[u16]) -> Box<[u8]> {
    // Les noms font 255 unités au plus. LCMapStringEx écrit des octets dans ce tampon d'unités.
    let mut tampon = [0_u16; 2048];
    if nom.is_empty() {
        return Box::default();
    }
    // SAFETY: les tranches portent leur longueur, les autres paramètres sont optionnels.
    let n = unsafe {
        LCMapStringEx(
            PCWSTR::null(),
            LCMAP_SORTKEY | NORM_IGNORECASE.0 | SORT_DIGITSASNUMBERS.0,
            nom,
            Some(&mut tampon),
            None,
            None,
            LPARAM(0),
        )
    };
    let n = usize::try_from(n).unwrap_or(0);
    if n == 0 {
        // Repli : l'ordre des unités, moins beau mais toujours total.
        return nom.iter().flat_map(|u| u.to_be_bytes()).collect();
    }
    tampon
        .iter()
        .flat_map(|u| u.to_le_bytes())
        .take(n - 1)
        .collect()
}

/// Date et heure locales au format court de Windows. Vide si la date est absente ou absurde.
#[must_use]
pub fn date_courte(centaines_ns: i64) -> String {
    if centaines_ns <= 0 {
        return String::new();
    }
    let ft = FILETIME {
        dwLowDateTime: centaines_ns as u32,
        dwHighDateTime: (centaines_ns >> 32) as u32,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let (mut jour, mut heure) = ([0_u16; 64], [0_u16; 64]);
    // SAFETY: structures et tampons locaux, longueurs portées par les tranches.
    let (j, h) = unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err()
            || SystemTimeToTzSpecificLocalTimeEx(None, &utc, &mut local).is_err()
        {
            return String::new();
        }
        (
            GetDateFormatEx(
                PCWSTR::null(),
                DATE_SHORTDATE,
                Some(&local),
                PCWSTR::null(),
                Some(&mut jour),
                PCWSTR::null(),
            ),
            GetTimeFormatEx(
                PCWSTR::null(),
                TIME_NOSECONDS,
                Some(&local),
                PCWSTR::null(),
                Some(&mut heure),
            ),
        )
    };
    let texte = |t: &[u16], n: i32| {
        let n = usize::try_from(n - 1).unwrap_or(0);
        String::from_utf16_lossy(t.get(..n).unwrap_or_default())
    };
    format!("{} {}", texte(&jour, j), texte(&heure, h))
}

/// Maintenant, et l'écart entre l'heure locale et l'heure universelle, en centaines de nanosecondes.
#[must_use]
pub fn maintenant() -> (i64, i64) {
    let valeur = |f: FILETIME| i64::from(f.dwHighDateTime) << 32 | i64::from(f.dwLowDateTime);
    // SAFETY: structures locales.
    unsafe {
        let ft = GetSystemTimeAsFileTime();
        let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
        let mut ft_local = FILETIME::default();
        let ecart = FileTimeToSystemTime(&ft, &mut utc)
            .and_then(|()| SystemTimeToTzSpecificLocalTimeEx(None, &utc, &mut local))
            .and_then(|()| SystemTimeToFileTime(&local, &mut ft_local))
            .map_or(0, |()| valeur(ft_local) - valeur(ft));
        (valeur(ft), ecart)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cle(s: &str) -> Box<[u8]> {
        cle_de_tri(&s.encode_utf16().collect::<Vec<_>>())
    }

    #[test]
    fn ordre_de_l_utilisateur() {
        let mut v = ["zèbre", "Image 10", "image 9", "Été", "etage", "fin"];
        v.sort_by_key(|n| cle(n));
        assert_eq!(v, ["etage", "Été", "fin", "image 9", "Image 10", "zèbre"]);
    }

    #[test]
    fn chemins_longs() {
        let c = |p: &str| {
            let v = chemin_large(Path::new(p));
            String::from_utf16_lossy(v.strip_suffix(&[0]).unwrap_or(&v))
        };
        assert_eq!(c(r"C:\a/b"), r"\\?\C:\a\b");
        assert_eq!(c(r"\\serveur\part"), r"\\?\UNC\serveur\part");
        assert_eq!(c(r"\\?\C:\a"), r"\\?\C:\a");
    }

    #[test]
    fn dates() {
        assert_eq!(date_courte(0), "");
        assert_eq!(date_courte(i64::MAX), "");
        assert!(date_courte(133_800_000_000_000_000).contains("2024"));
    }
}
