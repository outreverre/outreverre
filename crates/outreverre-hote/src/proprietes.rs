//! Propriétés des fichiers, par les gestionnaires installés sur la machine.

use std::io::{self, Read, Write};

use outreverre_ipc::{DemandeProprietes, Proprietes};
use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        UI::Shell::{
            IShellItem2,
            PropertiesSystem::{PDFF_DEFAULT, PSFormatForDisplayAlloc, PSGetPropertyKeyFromName},
        },
    },
    core::{HSTRING, Interface, Result},
};

use crate::lieux::{prends, trouve};

pub(crate) fn sert(entree: &mut impl Read, sortie: &mut impl Write) -> io::Result<()> {
    loop {
        let d = DemandeProprietes::lit(entree)?;
        crate::panne(&d.adresse);
        let i = trouve(&d.adresse).and_then(|i| i.cast::<IShellItem2>());
        let valeur = |nom: &String| {
            let i = i.as_ref().ok()?;
            affiche(i, nom).ok()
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

fn affiche(i: &IShellItem2, nom: &str) -> Result<String> {
    let mut cle = PROPERTYKEY::default();
    // SAFETY: sorties locales, valeur vivante pendant la mise en forme, texte libéré par `prends`.
    let t = unsafe {
        PSGetPropertyKeyFromName(&HSTRING::from(nom), &mut cle)?;
        let v = i.GetProperty(&cle)?;
        prends(PSFormatForDisplayAlloc(&cle, &v, PDFF_DEFAULT)?)
    };
    // Windows glisse des marques de sens d'écriture dans les dates et les dimensions.
    Ok(t.chars()
        .filter(|c| !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'))
        .collect())
}
