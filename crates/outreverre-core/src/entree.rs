//! Un élément de dossier, et l'ordre dans lequel on le montre.

use std::cmp::Ordering;

const CACHE: u32 = 0x2;
const SYSTEME: u32 = 0x4;
const DOSSIER: u32 = 0x10;
/// Hors ligne, à rappeler à l'ouverture, à rappeler à la lecture.
const EN_LIGNE: u32 = 0x1000 | 0x4_0000 | 0x40_0000;

/// Où est un élément que le nom de son dossier ne suffit pas à retrouver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Adresse {
    /// Un chemin ordinaire.
    Disque(Box<str>),
    /// Un nom que seul le Shell comprend : appareil, serveur, contenu d'une archive.
    Shell(Box<str>),
}

/// Un élément tel que lu sur le disque.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entree {
    /// Nom affiché. Un nom Windows mal formé y perd ses unités invalides, d'où `brut`.
    pub nom: Box<str>,
    /// Nom exact en UTF-16, présent seulement si `nom` ne suffit pas à retrouver l'élément.
    pub brut: Option<Box<[u16]>>,
    /// Clé de tri du nom, comparable octet par octet. Voir [`cle_simple`].
    pub cle: Box<[u8]>,
    pub taille: u64,
    /// Date de modification, en centaines de nanosecondes depuis 1601 comme `FILETIME`.
    pub modifie: i64,
    /// Attributs Windows (`FILE_ATTRIBUTE_*`).
    pub attributs: u32,
    /// Présente dans les lieux du Shell, absente dans un dossier ordinaire.
    pub adresse: Option<Adresse>,
}

impl Entree {
    #[must_use]
    pub fn est_dossier(&self) -> bool {
        self.attributs & DOSSIER != 0
    }

    #[must_use]
    pub fn est_cache(&self) -> bool {
        self.attributs & (CACHE | SYSTEME) != 0
    }

    /// Présent en ligne seulement : le lire le téléchargerait.
    #[must_use]
    pub fn est_en_ligne(&self) -> bool {
        self.attributs & EN_LIGNE != 0
    }

    /// Extension sans le point. Rien pour un dossier, ni pour un nom comme `.gitignore`.
    #[must_use]
    pub fn extension(&self) -> &str {
        if self.est_dossier() {
            return "";
        }
        match self.nom.rsplit_once('.') {
            Some((avant, ext)) if !avant.is_empty() => ext,
            _ => "",
        }
    }
}

/// Clé de tri sans Windows : casse ignorée, nombres comparés par valeur.
///
/// La fenêtre utilise celle de Windows, qui connaît aussi les accents. Celle-ci sert aux tests et
/// aux autres systèmes.
#[must_use]
pub fn cle_simple(nom: &str) -> Box<[u8]> {
    let mut cle = Vec::with_capacity(nom.len() + 4);
    let mut reste = nom;
    while let Some(c) = reste.chars().next() {
        if c.is_ascii_digit() {
            let fin = reste
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(reste.len());
            let (nombre, suite) = reste.split_at(fin);
            let utile = nombre.trim_start_matches('0');
            // Un nombre plus long est plus grand : sa longueur passe donc avant ses chiffres.
            cle.push(b'0');
            cle.extend_from_slice(&u32::try_from(utile.len()).unwrap_or(u32::MAX).to_be_bytes());
            cle.extend_from_slice(utile.as_bytes());
            reste = suite;
        } else {
            let mut tampon = [0; 4];
            for m in c.to_lowercase() {
                cle.extend_from_slice(m.encode_utf8(&mut tampon).as_bytes());
            }
            reste = reste.get(c.len_utf8()..).unwrap_or("");
        }
    }
    cle.into()
}

/// Une propriété rangée dans le fichier lui-même, qui coûte une lecture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Propriete {
    PriseLe,
    Dimensions,
    Artiste,
    Album,
    Duree,
    Hauteur,
    Titre,
    Auteur,
    Pages,
}

impl Propriete {
    /// Nom chez Windows.
    #[must_use]
    pub const fn nom(self) -> &'static str {
        match self {
            Self::PriseLe => "System.Photo.DateTaken",
            Self::Dimensions => "System.Image.Dimensions",
            Self::Artiste => "System.Music.DisplayArtist",
            Self::Album => "System.Music.AlbumTitle",
            Self::Duree => "System.Media.Duration",
            Self::Hauteur => "System.Video.FrameHeight",
            Self::Titre => "System.Title",
            Self::Auteur => "System.Author",
            Self::Pages => "System.Document.PageCount",
        }
    }
}

/// Une propriété lue : un nombre en décimal, ou un texte. Vide si le fichier n'en a pas.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Valeur {
    pub texte: Box<str>,
    /// Clé de tri de `texte`.
    pub cle: Box<[u8]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Cle {
    #[default]
    Nom,
    Modifie,
    Type,
    Taille,
    /// Lue dans le fichier par Windows. Voir [`crate::Modele::manquantes`].
    Propriete(Propriete),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sens {
    #[default]
    Croissant,
    Decroissant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tri {
    pub cle: Cle,
    pub sens: Sens,
}

impl Tri {
    /// Ordre total : deux éléments de noms différents ne sont jamais égaux.
    ///
    /// Les dossiers restent en tête dans les deux sens, et le nom départage dans le sens choisi.
    #[must_use]
    pub fn compare(self, a: &Entree, b: &Entree) -> Ordering {
        self.compare_avec((a, None), (b, None))
    }

    /// Le même ordre, avec les propriétés lues. Un fichier qui n'en a pas reste derrière les
    /// autres dans les deux sens.
    #[must_use]
    pub fn compare_avec(
        self,
        (a, va): (&Entree, Option<&Valeur>),
        (b, vb): (&Entree, Option<&Valeur>),
    ) -> Ordering {
        let presente = |v: Option<&Valeur>| v.is_some_and(|v| !v.cle.is_empty());
        let noms = || {
            a.cle
                .cmp(&b.cle)
                .then_with(|| a.nom.cmp(&b.nom))
                .then_with(|| a.brut.cmp(&b.brut))
        };
        let ordre = match self.cle {
            Cle::Nom => noms(),
            Cle::Modifie => a.modifie.cmp(&b.modifie).then_with(noms),
            Cle::Taille => a.taille.cmp(&b.taille).then_with(noms),
            Cle::Propriete(_) => va.map(|v| &v.cle).cmp(&vb.map(|v| &v.cle)).then_with(noms),
            Cle::Type => {
                let (x, y) = (a.extension(), b.extension());
                x.bytes()
                    .map(|o| o.to_ascii_lowercase())
                    .cmp(y.bytes().map(|o| o.to_ascii_lowercase()))
                    .then_with(noms)
            }
        };
        let ordre = match self.sens {
            Sens::Croissant => ordre,
            Sens::Decroissant => ordre.reverse(),
        };
        b.est_dossier()
            .cmp(&a.est_dossier())
            .then_with(|| presente(vb).cmp(&presente(va)))
            .then(ordre)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use proptest::prelude::*;

    pub(crate) fn fichier(nom: &str) -> Entree {
        Entree {
            nom: nom.into(),
            brut: None,
            cle: cle_simple(nom),
            taille: 0,
            modifie: 0,
            attributs: 0,
            adresse: None,
        }
    }

    pub(crate) fn entree() -> impl Strategy<Value = Entree> {
        (
            "[a-cA-C0-2é._ ]{1,8}",
            0_u64..4,
            0_i64..4,
            prop::sample::select(vec![0_u32, 0x2, 0x10, 0x12, 0x20]),
        )
            .prop_map(|(nom, taille, modifie, attributs)| Entree {
                taille,
                modifie,
                attributs,
                ..fichier(&nom)
            })
    }

    pub(crate) fn tri() -> impl Strategy<Value = Tri> {
        (
            prop::sample::select(vec![
                Cle::Nom,
                Cle::Modifie,
                Cle::Type,
                Cle::Taille,
                Cle::Propriete(Propriete::Artiste),
            ]),
            prop::sample::select(vec![Sens::Croissant, Sens::Decroissant]),
        )
            .prop_map(|(cle, sens)| Tri { cle, sens })
    }

    #[test]
    fn les_nombres_se_comparent_par_valeur() {
        let mut noms = ["image 10", "Image 9", "image 100", "image 1", "image"];
        noms.sort_by_key(|n| cle_simple(n));
        assert_eq!(
            noms,
            ["image", "image 1", "Image 9", "image 10", "image 100"]
        );
    }

    #[test]
    fn extension_des_cas_particuliers() {
        let ext = |n: &str| fichier(n).extension().to_owned();
        assert_eq!(ext("a.tar.gz"), "gz");
        assert_eq!(ext(".gitignore"), "");
        assert_eq!(ext("sans"), "");
        let mut d = fichier("dossier.app");
        d.attributs = DOSSIER;
        assert_eq!(d.extension(), "");
    }

    proptest! {
        #[test]
        fn ordre_total(a in entree(), b in entree(), c in entree(), t in tri()) {
            prop_assert_eq!(t.compare(&a, &b), t.compare(&b, &a).reverse());
            prop_assert_eq!(t.compare(&a, &a), Ordering::Equal);
            if a.nom != b.nom {
                prop_assert_ne!(t.compare(&a, &b), Ordering::Equal);
            }
            if t.compare(&a, &b).is_le() && t.compare(&b, &c).is_le() {
                prop_assert!(t.compare(&a, &c).is_le());
            }
        }

        #[test]
        fn les_dossiers_restent_en_tete(mut v in prop::collection::vec(entree(), 0..20), t in tri()) {
            v.sort_by(|a, b| t.compare(a, b));
            prop_assert!(v.is_sorted_by_key(|e| !e.est_dossier()));
        }
    }
}
