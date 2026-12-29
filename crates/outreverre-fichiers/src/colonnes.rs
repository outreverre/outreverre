//! Colonnes adaptées à ce que contient le dossier.

use std::{path::PathBuf, sync::Arc};

use async_channel::Sender;
use outreverre_core::{Adresse, Entree, Liste, Propriete};
use outreverre_ipc::DemandeProprietes;

use crate::{onglet::Nouvelle, reserve::Reserve};

/// Éléments regardés pour deviner la nature d'un dossier.
const APERCU: usize = 400;

/// Ce qui domine dans un dossier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) enum Genre {
    #[default]
    General,
    Photos,
    Musique,
    Videos,
    Documents,
}

/// Titre, largeur et propriété.
type Colonne = (&'static str, f32, Propriete);

impl Genre {
    fn de(ext: &str) -> Self {
        match ext.to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" | "png" | "heic" | "heif" | "tif" | "tiff" | "gif" | "webp" | "bmp"
            | "dng" | "cr2" | "cr3" | "nef" | "arw" => Self::Photos,
            "mp3" | "flac" | "m4a" | "wma" | "ogg" | "opus" | "aac" | "wav" => Self::Musique,
            "mp4" | "mkv" | "mov" | "avi" | "wmv" | "webm" | "m4v" => Self::Videos,
            // Pas de PDF : Windows n'en lit rien sans un logiciel de plus, et les colonnes
            // resteraient vides.
            "docx" | "docm" | "doc" | "dotx" | "xlsx" | "xlsm" | "xls" | "pptx" | "pptm"
            | "ppt" => Self::Documents,
            _ => Self::General,
        }
    }

    /// Le genre de plus de la moitié des fichiers, sinon le genre général.
    pub(crate) fn devine(l: &Liste) -> Self {
        let mut n = [0_usize; 5];
        let mut total = 0;
        for e in (0..l.len().min(APERCU)).filter_map(|r| l.entree(r)) {
            if !e.est_dossier() {
                total += 1;
                if let Some(n) = n.get_mut(Self::de(e.extension()) as usize) {
                    *n += 1;
                }
            }
        }
        [Self::Photos, Self::Musique, Self::Videos, Self::Documents]
            .into_iter()
            .find(|g| n.get(*g as usize).is_some_and(|n| n * 2 > total))
            .unwrap_or_default()
    }

    pub(crate) fn colonnes(self) -> &'static [Colonne] {
        match self {
            Self::General => &[],
            Self::Photos => &[
                ("Prise le", 130.0, Propriete::PriseLe),
                ("Dimensions", 110.0, Propriete::Dimensions),
            ],
            Self::Musique => &[
                ("Artiste", 140.0, Propriete::Artiste),
                ("Album", 140.0, Propriete::Album),
                ("Durée", 80.0, Propriete::Duree),
            ],
            Self::Videos => &[
                ("Durée", 80.0, Propriete::Duree),
                ("Hauteur", 80.0, Propriete::Hauteur),
            ],
            Self::Documents => &[
                ("Titre", 160.0, Propriete::Titre),
                ("Auteur", 120.0, Propriete::Auteur),
                ("Pages", 70.0, Propriete::Pages),
            ],
        }
    }
}

pub(crate) type Cle = (PathBuf, i64, Genre);
pub(crate) type Valeurs = Arc<[String]>;
pub(crate) type Proprietes = Reserve<Cle, Valeurs, DemandeProprietes>;

pub(crate) fn proprietes(envoi: Sender<Nouvelle>) -> Proprietes {
    Reserve::new(move |cle, p: outreverre_ipc::Proprietes| {
        let _ = envoi.send_blocking(Nouvelle::Proprietes(cle, p.0.into()));
    })
}

/// Les valeurs d'un fichier. Rien tant qu'elles ne sont pas arrivées, ou si les lire obligerait à
/// transférer le fichier.
pub(crate) fn valeurs(
    p: &mut Proprietes,
    genre: Genre,
    e: &Entree,
    chemin: PathBuf,
) -> Option<Valeurs> {
    if genre == Genre::General
        || e.est_dossier()
        || e.est_en_ligne()
        || matches!(e.adresse, Some(Adresse::Shell(_)))
    {
        return None;
    }
    let adresse = chemin.to_string_lossy().into_owned();
    p.prends((chemin, e.modifie, genre), || DemandeProprietes {
        adresse,
        noms: genre.colonnes().iter().map(|c| c.2.nom().into()).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use outreverre_core::{Modele, Tri};

    fn genre(noms: &[&str]) -> Genre {
        let mut m = Modele::new(Tri::default(), false);
        for n in noms {
            m.ajoute(Entree {
                nom: (*n).into(),
                brut: None,
                cle: n.as_bytes().into(),
                taille: 0,
                modifie: 0,
                attributs: if n.contains('.') { 0 } else { 0x10 },
                adresse: None,
            });
        }
        Genre::devine(&m.liste())
    }

    #[test]
    fn nature_d_un_dossier() {
        assert_eq!(genre(&[]), Genre::General);
        assert_eq!(genre(&["a", "b", "c", "x.JPG"]), Genre::Photos);
        assert_eq!(genre(&["a.mp3", "b.flac", "c.jpg"]), Genre::Musique);
        assert_eq!(genre(&["a.mp4", "b.txt"]), Genre::General);
        assert_eq!(genre(&["a.mkv"]), Genre::Videos);
        assert_eq!(genre(&["a.docx", "b.XLSX", "c.pdf"]), Genre::Documents);
        assert_eq!(genre(&["a.pdf"]), Genre::General);
    }
}
