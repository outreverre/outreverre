//! Propriétés des fichiers, par les gestionnaires installés sur la machine.

use std::io::{self, Read, Write};

use outreverre_ipc::{DemandeProprietes, Proprietes};
use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        System::Variant::{VT_FILETIME, VT_UI1, VT_UI2, VT_UI4, VT_UI8},
        UI::Shell::{
            IShellItem2,
            PropertiesSystem::{PDFF_DEFAULT, PSFormatForDisplayAlloc, PSGetPropertyKeyFromName},
        },
    },
    core::{HSTRING, Interface, Result},
};

use crate::lieux::{prends, trouve};

/// `rend` donne le texte d'une propriété.
pub(crate) fn sert(
    entree: &mut impl Read,
    sortie: &mut impl Write,
    rend: fn(&IShellItem2, &PROPERTYKEY) -> Result<String>,
) -> io::Result<()> {
    loop {
        let d = DemandeProprietes::lit(entree)?;
        crate::panne(&d.adresse);
        let i = trouve(&d.adresse).and_then(|i| i.cast::<IShellItem2>());
        let valeur = |nom: &String| {
            let i = i.as_ref().ok()?;
            let mut cle = PROPERTYKEY::default();
            // SAFETY: nom terminé par zéro, sortie locale.
            unsafe { PSGetPropertyKeyFromName(&HSTRING::from(nom), &mut cle) }.ok()?;
            rend(i, &cle).ok()
        };
        Proprietes(
            d.noms
                .iter()
                .map(|n| valeur(n).unwrap_or_default())
                .collect(),
        )
        .ecrit(sortie)?;
    }
}

/// La valeur telle que Windows la montre.
pub(crate) fn affiche(i: &IShellItem2, cle: &PROPERTYKEY) -> Result<String> {
    // SAFETY: sorties locales, valeur vivante pendant la mise en forme, texte libéré par `prends`.
    let t = unsafe {
        let v = i.GetProperty(cle)?;
        prends(PSFormatForDisplayAlloc(cle, &v, PDFF_DEFAULT)?)
    };
    Ok(sans_marques(&t))
}

/// La valeur à comparer : un nombre ou une date en décimal, sinon un texte.
pub(crate) fn brute(i: &IShellItem2, cle: &PROPERTYKEY) -> Result<String> {
    // SAFETY: appels COM sur un élément vivant, texte libéré par `prends`.
    unsafe {
        let v = i.GetProperty(cle)?;
        Ok(match v.vt() {
            VT_FILETIME => {
                let t = i.GetFileTime(cle)?;
                (u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)).to_string()
            }
            VT_UI1 | VT_UI2 | VT_UI4 | VT_UI8 => i.GetUInt64(cle)?.to_string(),
            _ => sans_marques(&prends(i.GetString(cle)?)),
        })
    }
}

/// Windows glisse des marques de sens d'écriture dans les dates et les dimensions.
fn sans_marques(t: &str) -> String {
    t.chars()
        .filter(|c| !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'))
        .collect()
}
