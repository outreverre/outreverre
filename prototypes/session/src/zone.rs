//! Messages reçus par `Shell_TrayWnd`, lus octet par octet.
//!
//! Le format n'est pas documenté : c'est celui que `shell32` envoie par `WM_COPYDATA`, en champs de
//! 32 bits même sur un Windows 64 bits. Il vient d'un autre processus, donc rien n'est supposé.

/// Signature placée par `shell32` en tête de chaque message d'icône.
const SIGNATURE: u32 = 0x3475_3423;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Ajoute,
    Modifie,
    Retire,
    Focus,
    Version,
}

/// Une demande d'icône. Un champ absent n'a pas été fourni par l'application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Demande {
    pub(crate) action: Action,
    pub(crate) fenetre: u32,
    pub(crate) id: u32,
    pub(crate) guid: Option<[u8; 16]>,
    pub(crate) rappel: Option<u32>,
    pub(crate) icone: Option<u32>,
    pub(crate) bulle: Option<String>,
    pub(crate) cachee: Option<bool>,
    /// Titre et texte d'une notification.
    pub(crate) info: Option<(String, String)>,
    pub(crate) version: u32,
}

fn u32_a(octets: &[u8], ou: usize) -> Option<u32> {
    let morceau = octets.get(ou..ou.checked_add(4)?)?;
    Some(u32::from_le_bytes(morceau.try_into().ok()?))
}

/// Texte UTF-16 de `max` unités au plus, arrêté au premier zéro ou à la fin des données.
fn texte(octets: &[u8], ou: usize, max: usize) -> String {
    let fin = octets.len().min(ou.saturating_add(max.saturating_mul(2)));
    let unites: Vec<u16> = octets
        .get(ou..fin)
        .unwrap_or_default()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| u16::from_le_bytes(*p))
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16_lossy(&unites)
}

/// Lit une demande, ou rien si les données ne ressemblent pas à un message d'icône.
pub(crate) fn lit(octets: &[u8]) -> Option<Demande> {
    if u32_a(octets, 0)? != SIGNATURE {
        return None;
    }
    let action = match u32_a(octets, 4)? {
        0 => Action::Ajoute,
        1 => Action::Modifie,
        2 => Action::Retire,
        3 => Action::Focus,
        4 => Action::Version,
        _ => return None,
    };
    // NOTIFYICONDATAW, version 32 bits.
    let n = octets.get(8..)?;
    let taille = u32_a(n, 0)? as usize;
    let n = n.get(..taille.min(n.len()))?;
    let drapeaux = u32_a(n, 12)?;
    let si = |bit: u32| drapeaux & bit != 0;
    Some(Demande {
        action,
        fenetre: u32_a(n, 4)?,
        id: u32_a(n, 8)?,
        guid: n
            .get(936..952)
            .filter(|_| si(0x20))
            .and_then(|g| g.try_into().ok()),
        rappel: u32_a(n, 16).filter(|_| si(0x01)),
        icone: u32_a(n, 20).filter(|_| si(0x02)),
        bulle: si(0x04).then(|| texte(n, 24, 128)),
        cachee: match (u32_a(n, 280), u32_a(n, 284)) {
            (Some(etat), Some(masque)) if si(0x08) && masque & 1 != 0 => Some(etat & 1 != 0),
            _ => None,
        },
        info: si(0x10).then(|| (texte(n, 804, 64), texte(n, 288, 256))),
        version: u32_a(n, 800).unwrap_or(0),
    })
}

/// Demande de la place d'une icône à l'écran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    /// 1 pour le coin haut gauche, 2 pour la taille.
    pub(crate) partie: u32,
    pub(crate) fenetre: u32,
    pub(crate) id: u32,
    pub(crate) guid: Option<[u8; 16]>,
}

pub(crate) fn lit_place(octets: &[u8]) -> Option<Place> {
    if u32_a(octets, 0)? != SIGNATURE {
        return None;
    }
    let guid: [u8; 16] = octets.get(24..40)?.try_into().ok()?;
    Some(Place {
        partie: u32_a(octets, 4)?,
        fenetre: u32_a(octets, 16)?,
        id: u32_a(octets, 20)?,
        guid: (guid != [0; 16]).then_some(guid),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::{Action, SIGNATURE, lit};

    fn message(action: u32, drapeaux: u32) -> Vec<u8> {
        let mut m = vec![0_u8; 8 + 956];
        let mut pose = |ou: usize, v: u32| m[ou..ou + 4].copy_from_slice(&v.to_le_bytes());
        pose(0, SIGNATURE);
        pose(4, action);
        pose(8, 956);
        pose(12, 0x1234);
        pose(16, 7);
        pose(20, drapeaux);
        pose(24, 0x8001);
        pose(28, 0xABCD);
        for (i, u) in "Été".encode_utf16().enumerate() {
            m[32 + i * 2..34 + i * 2].copy_from_slice(&u.to_le_bytes());
        }
        m
    }

    #[test]
    fn lit_un_ajout() {
        let d = lit(&message(0, 0x07)).unwrap();
        assert_eq!(d.action, Action::Ajoute);
        assert_eq!((d.fenetre, d.id), (0x1234, 7));
        assert_eq!((d.rappel, d.icone), (Some(0x8001), Some(0xABCD)));
        assert_eq!(d.bulle.as_deref(), Some("Été"));
        assert_eq!((d.guid, d.info, d.cachee), (None, None, None));
    }

    #[test]
    fn les_champs_non_annonces_sont_ignores() {
        let d = lit(&message(1, 0)).unwrap();
        assert_eq!((d.rappel, d.icone, d.bulle), (None, None, None));
    }

    #[test]
    fn refuse_ce_qui_n_est_pas_un_message() {
        assert_eq!(lit(&[]), None);
        assert_eq!(lit(&[0; 964]), None);
        assert_eq!(lit(&message(9, 0)), None);
    }

    /// Toute coupure et toute taille annoncée fausse : jamais de panique.
    #[test]
    fn resiste_aux_messages_abimes() {
        let entier = message(0, 0xFF);
        for fin in 0..entier.len() {
            let _ = lit(&entier[..fin]);
        }
        for taille in [0, 1, 23, 400, 955, 957, u32::MAX] {
            let mut m = entier.clone();
            m[8..12].copy_from_slice(&taille.to_le_bytes());
            let _ = lit(&m);
        }
    }
}
