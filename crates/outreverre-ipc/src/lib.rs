//! Messages typés entre processus.
//!
//! Tout ce qui arrive d'un autre processus est lu avec bornes : l'hôte charge du code tiers, il
//! peut envoyer n'importe quoi.

#![forbid(unsafe_code)]

pub mod travail;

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

/// Plus long texte accepté, en octets.
const TEXTE_MAX: u32 = 128 * 1024;
/// Plus grand lot d'éléments.
pub const LOT_MAX: usize = 1024;

/// # Errors
/// Si le tuyau est fermé, ou le texte trop long.
pub fn ecrit_texte(w: &mut impl Write, t: &str) -> io::Result<()> {
    let n = u32::try_from(t.len()).unwrap_or(u32::MAX);
    if n > TEXTE_MAX {
        return Err(faux("texte trop long"));
    }
    w.write_all(&n.to_le_bytes())?;
    w.write_all(t.as_bytes())
}

/// # Errors
/// Si le tuyau est fermé, ou le texte trop long.
pub fn lit_texte(r: &mut impl Read) -> io::Result<String> {
    let n = u32::from_le_bytes(lis(r)?);
    if n > TEXTE_MAX {
        return Err(faux("texte trop long"));
    }
    let mut t = vec![0; n as usize];
    r.read_exact(&mut t)?;
    String::from_utf8(t).map_err(|_| faux("texte illisible"))
}

/// Ce qu'est devenu un élément à jeter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Jete {
    /// Dans la Corbeille, à cette adresse.
    Corbeille(String),
    /// La Corbeille ne peut pas le prendre. Il est toujours à sa place.
    SansCorbeille,
    /// `HRESULT` de Windows. Il est toujours à sa place.
    Erreur(i32),
}

impl Jete {
    /// # Errors
    /// Si le tuyau est fermé, ou l'adresse trop longue.
    pub fn ecrit(&self, w: &mut impl Write) -> io::Result<()> {
        let mut t = Vec::new();
        match self {
            Self::Corbeille(ou) => {
                t.push(0);
                ecrit_texte(&mut t, ou)?;
            }
            Self::SansCorbeille => t.push(1),
            Self::Erreur(e) => {
                t.push(2);
                t.extend(e.to_le_bytes());
            }
        }
        w.write_all(&t)?;
        w.flush()
    }

    /// # Errors
    /// Si le tuyau est fermé, ou le message faux.
    pub fn lit(r: &mut impl Read) -> io::Result<Self> {
        Ok(match lis(r)? {
            [0] => Self::Corbeille(lit_texte(r)?),
            [1] => Self::SansCorbeille,
            [2] => Self::Erreur(i32::from_le_bytes(lis(r)?)),
            _ => return Err(faux("élément jeté")),
        })
    }
}

/// Un élément d'un lieu du Shell.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Element {
    pub nom: String,
    pub adresse: String,
    /// L'adresse est un chemin ordinaire.
    pub sur_disque: bool,
    pub taille: u64,
    pub modifie: i64,
    /// `FILE_ATTRIBUTE_*`, réduits à ce que le Shell sait dire.
    pub attributs: u32,
}

/// Réponse à une demande de lecture : des lots, puis une fin ou une erreur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lecture {
    Lot(Vec<Element>),
    Fin,
    /// Après la fin : ce lieu a changé, tout est à relire.
    Change,
    /// Code `HRESULT` de Windows.
    Erreur(i32),
}

impl Lecture {
    /// # Errors
    /// Si le tuyau est fermé, ou le lot trop grand.
    pub fn ecrit(&self, w: &mut impl Write) -> io::Result<()> {
        let mut t = Vec::new();
        match self {
            Self::Fin => t.push(0),
            Self::Change => t.push(3),
            Self::Lot(v) => {
                if v.len() > LOT_MAX {
                    return Err(faux("lot trop grand"));
                }
                t.push(1);
                t.extend((v.len() as u32).to_le_bytes());
                for e in v {
                    ecrit_texte(&mut t, &e.nom)?;
                    ecrit_texte(&mut t, &e.adresse)?;
                    t.push(u8::from(e.sur_disque));
                    t.extend(e.taille.to_le_bytes());
                    t.extend(e.modifie.to_le_bytes());
                    t.extend(e.attributs.to_le_bytes());
                }
            }
            Self::Erreur(c) => {
                t.push(2);
                t.extend(c.to_le_bytes());
            }
        }
        w.write_all(&t)?;
        w.flush()
    }

    /// # Errors
    /// Si le tuyau est fermé, ou le message faux.
    pub fn lit(r: &mut impl Read) -> io::Result<Self> {
        Ok(match lis(r)? {
            [0] => Self::Fin,
            [3] => Self::Change,
            [1] => {
                let n = u32::from_le_bytes(lis(r)?) as usize;
                if n > LOT_MAX {
                    return Err(faux("lot trop grand"));
                }
                let mut v = Vec::with_capacity(n);
                for _ in 0..n {
                    v.push(Element {
                        nom: lit_texte(r)?,
                        adresse: lit_texte(r)?,
                        sur_disque: lis(r)? != [0],
                        taille: u64::from_le_bytes(lis(r)?),
                        modifie: i64::from_le_bytes(lis(r)?),
                        attributs: u32::from_le_bytes(lis(r)?),
                    });
                }
                Self::Lot(v)
            }
            [2] => Self::Erreur(i32::from_le_bytes(lis(r)?)),
            _ => return Err(faux("message inconnu")),
        })
    }
}

/// Demande des propriétés d'un fichier, telles que Windows les affiche.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemandeProprietes {
    pub adresse: String,
    /// Noms canoniques, comme `System.Music.Artist`.
    pub noms: Vec<String>,
}

fn ecrit_textes(w: &mut impl Write, v: &[String]) -> io::Result<()> {
    let n = u8::try_from(v.len()).map_err(|_| faux("trop de textes"))?;
    w.write_all(&[n])?;
    v.iter().try_for_each(|t| ecrit_texte(w, t))
}

fn lit_textes(r: &mut impl Read) -> io::Result<Vec<String>> {
    let [n] = lis(r)?;
    (0..n).map(|_| lit_texte(r)).collect()
}

impl DemandeProprietes {
    /// # Errors
    /// Si le tuyau est fermé, ou un texte trop long.
    pub fn ecrit(&self, w: &mut impl Write) -> io::Result<()> {
        let mut t = Vec::new();
        ecrit_texte(&mut t, &self.adresse)?;
        ecrit_textes(&mut t, &self.noms)?;
        w.write_all(&t)?;
        w.flush()
    }

    /// # Errors
    /// Si le tuyau est fermé, ou le message faux.
    pub fn lit(r: &mut impl Read) -> io::Result<Self> {
        Ok(Self {
            adresse: lit_texte(r)?,
            noms: lit_textes(r)?,
        })
    }
}

/// Valeurs dans l'ordre demandé, vides quand le fichier n'en a pas.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Proprietes(pub Vec<String>);

impl Proprietes {
    /// # Errors
    /// Si le tuyau est fermé, ou un texte trop long.
    pub fn ecrit(&self, w: &mut impl Write) -> io::Result<()> {
        let mut t = Vec::new();
        ecrit_textes(&mut t, &self.0)?;
        w.write_all(&t)?;
        w.flush()
    }

    /// # Errors
    /// Si le tuyau est fermé, ou le message faux.
    pub fn lit(r: &mut impl Read) -> io::Result<Self> {
        lit_textes(r).map(Self)
    }
}

/// Plus grand côté d'un fond d'écran préparé.
const FOND_MAX: u32 = 8192;

/// Demande le fond de l'écran qui contient ce point, préparé pour servir de verre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemandeFond {
    pub x: i32,
    pub y: i32,
    /// Signature du fond déjà reçu, pour ne pas le refaire.
    pub connu: String,
}

/// Fond préparé, BGRA opaque, à une fraction de la taille de l'écran. Sans pixels : rien n'a changé.
///
/// `net` sert au bord du verre, `flou` à son centre.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Fond {
    pub signature: String,
    pub largeur: u32,
    pub hauteur: u32,
    /// Fond clair : le texte doit être sombre.
    pub clair: bool,
    pub net: Vec<u8>,
    pub flou: Vec<u8>,
}

impl DemandeFond {
    /// # Errors
    /// Si le tuyau est fermé, ou la signature trop longue.
    pub fn ecrit(&self, w: &mut impl Write) -> io::Result<()> {
        w.write_all(&self.x.to_le_bytes())?;
        w.write_all(&self.y.to_le_bytes())?;
        ecrit_texte(w, &self.connu)?;
        w.flush()
    }

    /// # Errors
    /// Si le tuyau est fermé, ou le message faux.
    pub fn lit(r: &mut impl Read) -> io::Result<Self> {
        Ok(Self {
            x: i32::from_le_bytes(lis(r)?),
            y: i32::from_le_bytes(lis(r)?),
            connu: lit_texte(r)?,
        })
    }
}

impl Fond {
    /// # Errors
    /// Si le tuyau est fermé.
    pub fn ecrit(&self, w: &mut impl Write) -> io::Result<()> {
        ecrit_texte(w, &self.signature)?;
        w.write_all(&self.largeur.to_le_bytes())?;
        w.write_all(&self.hauteur.to_le_bytes())?;
        w.write_all(&[u8::from(self.clair)])?;
        w.write_all(&self.net)?;
        w.write_all(&self.flou)?;
        w.flush()
    }

    /// # Errors
    /// Si le tuyau est fermé, ou le message faux.
    pub fn lit(r: &mut impl Read) -> io::Result<Self> {
        let signature = lit_texte(r)?;
        let largeur = u32::from_le_bytes(lis(r)?);
        let hauteur = u32::from_le_bytes(lis(r)?);
        if largeur > FOND_MAX || hauteur > FOND_MAX {
            return Err(faux("fond trop grand"));
        }
        let clair = lis::<1>(r)? != [0];
        let taille = largeur as usize * hauteur as usize * 4;
        let (mut net, mut flou) = (vec![0; taille], vec![0; taille]);
        r.read_exact(&mut net)?;
        r.read_exact(&mut flou)?;
        Ok(Self {
            signature,
            largeur,
            hauteur,
            clair,
            net,
            flou,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn fond_aller_et_retour() {
        let d = DemandeFond {
            x: -5,
            y: 9,
            connu: "é".into(),
        };
        let f = Fond {
            signature: "s".into(),
            largeur: 1,
            hauteur: 2,
            clair: true,
            net: (0..8).collect(),
            flou: (8..16).collect(),
        };
        let mut t = Vec::new();
        d.ecrit(&mut t).unwrap();
        f.ecrit(&mut t).unwrap();
        let mut r = t.as_slice();
        assert_eq!(DemandeFond::lit(&mut r).unwrap(), d);
        assert_eq!(Fond::lit(&mut r).unwrap(), f);
        assert!(
            Fond::lit(&mut [0_u8, 0, 0, 0, 255, 255, 255, 255, 1, 0, 0, 0].as_slice()).is_err()
        );
    }

    #[test]
    fn jete_aller_et_retour() {
        let v = [
            Jete::Corbeille("C:\\é".into()),
            Jete::SansCorbeille,
            Jete::Erreur(-5),
        ];
        let mut t = Vec::new();
        for j in &v {
            j.ecrit(&mut t).unwrap();
        }
        let mut r = t.as_slice();
        for j in v {
            assert_eq!(Jete::lit(&mut r).unwrap(), j);
        }
        assert!(Jete::lit(&mut r).is_err());
        assert!(Jete::lit(&mut [3_u8].as_slice()).is_err());
    }

    #[test]
    fn proprietes_aller_et_retour() {
        let d = DemandeProprietes {
            adresse: "C:\\é.jpg".into(),
            noms: vec!["System.Title".into(), String::new()],
        };
        let p = Proprietes(vec!["Été".into(), String::new()]);
        let mut t = Vec::new();
        d.ecrit(&mut t).unwrap();
        p.ecrit(&mut t).unwrap();
        let mut r = t.as_slice();
        assert_eq!(DemandeProprietes::lit(&mut r).unwrap(), d);
        assert_eq!(Proprietes::lit(&mut r).unwrap(), p);
    }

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
        assert!(Lecture::lit(&mut [0xff_u8; 64].as_slice()).is_err());
        assert!(Lecture::lit(&mut [1_u8, 255, 255, 255, 255].as_slice()).is_err());
        assert!(Lecture::lit(&mut [1_u8, 1, 0, 0, 0, 1, 0, 0, 0, 0xff].as_slice()).is_err());
    }

    #[test]
    fn lecture_aller_et_retour() {
        let e = Element {
            nom: "Été".into(),
            adresse: "::{x}\\é".into(),
            sur_disque: true,
            taille: 5,
            modifie: -1,
            attributs: 16,
        };
        for l in [
            Lecture::Lot(vec![e.clone(), e]),
            Lecture::Fin,
            Lecture::Erreur(-5),
        ] {
            let mut t = Vec::new();
            l.ecrit(&mut t).unwrap();
            assert_eq!(Lecture::lit(&mut t.as_slice()).unwrap(), l);
        }
    }
}
