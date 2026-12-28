//! Messages typés entre processus.
//!
//! Tout ce qui arrive d'un autre processus est lu avec bornes : l'hôte charge du code tiers, il
//! peut envoyer n'importe quoi.

#![forbid(unsafe_code)]

use std::io::{self, Read, Write};

/// Plus grand côté d'une image. Au-delà, le message est faux.
pub const COTE_MAX: u16 = 512;
/// Plus long chemin que Windows accepte, en unités UTF-16.
const CHEMIN_MAX: u32 = 32_767;

/// Demande l'image d'un fichier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemandeImage {
    pub cote: u16,
    /// L'icône du type, sans ouvrir le fichier pour en tirer une vignette.
    pub icone_seule: bool,
    pub chemin: Vec<u16>,
}

/// Une image BGRA, alpha non prémultiplié. Vide si Windows n'en a pas.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Image {
    pub largeur: u16,
    pub hauteur: u16,
    pub pixels: Vec<u8>,
}

fn faux(quoi: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, quoi)
}

fn lis<const N: usize>(r: &mut impl Read) -> io::Result<[u8; N]> {
    let mut t = [0; N];
    r.read_exact(&mut t)?;
    Ok(t)
}

impl DemandeImage {
    /// # Errors
    /// Si le tuyau est fermé, ou le chemin trop long.
    pub fn ecrit(&self, w: &mut impl Write) -> io::Result<()> {
        let n = u32::try_from(self.chemin.len()).unwrap_or(u32::MAX);
        if n > CHEMIN_MAX {
            return Err(faux("chemin trop long"));
        }
        let mut t = Vec::with_capacity(7 + self.chemin.len() * 2);
        t.extend(self.cote.to_le_bytes());
        t.push(u8::from(self.icone_seule));
        t.extend(n.to_le_bytes());
        t.extend(self.chemin.iter().flat_map(|u| u.to_le_bytes()));
        w.write_all(&t)?;
        w.flush()
    }

    /// # Errors
    /// Si le tuyau est fermé, ou le message faux.
    pub fn lit(r: &mut impl Read) -> io::Result<Self> {
        let cote = u16::from_le_bytes(lis(r)?);
        let [icone] = lis(r)?;
        let n = u32::from_le_bytes(lis(r)?);
        if cote == 0 || cote > COTE_MAX || n > CHEMIN_MAX {
            return Err(faux("demande d'image"));
        }
        let mut t = vec![0; n as usize * 2];
        r.read_exact(&mut t)?;
        Ok(Self {
            cote,
            icone_seule: icone != 0,
            chemin: t
                .as_chunks()
                .0
                .iter()
                .map(|u| u16::from_le_bytes(*u))
                .collect(),
        })
    }
}

impl Image {
    fn octets(largeur: u16, hauteur: u16) -> usize {
        usize::from(largeur) * usize::from(hauteur) * 4
    }

    /// # Errors
    /// Si le tuyau est fermé, ou l'image incohérente.
    pub fn ecrit(&self, w: &mut impl Write) -> io::Result<()> {
        if self.pixels.len() != Self::octets(self.largeur, self.hauteur) {
            return Err(faux("taille d'image"));
        }
        w.write_all(&self.largeur.to_le_bytes())?;
        w.write_all(&self.hauteur.to_le_bytes())?;
        w.write_all(&self.pixels)?;
        w.flush()
    }

    /// # Errors
    /// Si le tuyau est fermé, ou l'image trop grande.
    pub fn lit(r: &mut impl Read) -> io::Result<Self> {
        let largeur = u16::from_le_bytes(lis(r)?);
        let hauteur = u16::from_le_bytes(lis(r)?);
        if largeur > COTE_MAX || hauteur > COTE_MAX {
            return Err(faux("image trop grande"));
        }
        let mut pixels = vec![0; Self::octets(largeur, hauteur)];
        r.read_exact(&mut pixels)?;
        Ok(Self {
            largeur,
            hauteur,
            pixels,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn aller_et_retour() {
        let d = DemandeImage {
            cote: 96,
            icone_seule: true,
            chemin: "C:\\été.png".encode_utf16().collect(),
        };
        let i = Image {
            largeur: 2,
            hauteur: 1,
            pixels: (0..8).collect(),
        };
        let mut t = Vec::new();
        d.ecrit(&mut t).unwrap();
        i.ecrit(&mut t).unwrap();
        Image::default().ecrit(&mut t).unwrap();
        let mut r = t.as_slice();
        assert_eq!(DemandeImage::lit(&mut r).unwrap(), d);
        assert_eq!(Image::lit(&mut r).unwrap(), i);
        assert_eq!(Image::lit(&mut r).unwrap(), Image::default());
        assert!(r.is_empty());
    }

    #[test]
    fn les_messages_faux_sont_refuses() {
        assert!(Image::lit(&mut [0xff_u8; 64].as_slice()).is_err());
        assert!(DemandeImage::lit(&mut [0xff_u8; 64].as_slice()).is_err());
        assert!(Image::lit(&mut [2_u8, 0, 2, 0, 1].as_slice()).is_err());
        assert!(DemandeImage::lit(&mut [].as_slice()).is_err());
    }
}
