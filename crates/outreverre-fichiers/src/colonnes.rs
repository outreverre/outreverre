//! Colonnes adaptées à ce que contient le dossier.

use std::{path::PathBuf, sync::Arc};

use async_channel::Sender;
use outreverre_core::{Adresse, Entree, Liste};
use outreverre_ipc::DemandeProprietes;

use crate::{
    onglet::Nouvelle,
    reserve::{EN_LIGNE, Reserve},
};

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
}

/// Titre, largeur, et nom de la propriété chez Windows.
type Colonne = (&'static str, f32, &'static str);

impl Genre {
    fn de(ext: &str) -> Self {
        match ext.to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" | "png" | "heic" | "heif" | "tif" | "tiff" | "gif" | "webp" | "bmp"
            | "dng" | "cr2" | "cr3" | "nef" | "arw" => Self::Photos,
            "mp3" | "flac" | "m4a" | "wma" | "ogg" | "opus" | "aac" | "wav" => Self::Musique,
            "mp4" | "mkv" | "mov" | "avi" | "wmv" | "webm" | "m4v" => Self::Videos,
            _ => Self::General,
        }
    }

    /// Le genre de plus de la moitié des fichiers, sinon le genre général.
    pub(crate) fn devine(l: &Liste) -> Self {
        let mut n = [0_usize; 4];
        let mut total = 0;
        for e in (0..l.len().min(APERCU)).filter_map(|r| l.entree(r)) {
            if !e.est_dossier() {
                total += 1;
                if let Some(n) = n.get_mut(Self::de(e.extension()) as usize) {
                    *n += 1;
                }
            }
        }
        [Self::Photos, Self::Musique, Self::Videos]
            .into_iter()
            .find(|g| n.get(*g as usize).is_some_and(|n| n * 2 > total))
            .unwrap_or_default()
    }

    pub(crate) fn colonnes(self) -> &'static [Colonne] {
        match self {
            Self::General => &[],
            Self::Photos => &[
                ("Prise le", 130.0, "System.Photo.DateTaken"),
                ("Dimensions", 110.0, "System.Image.Dimensions"),
            ],
            Self::Musique => &[
                ("Artiste", 140.0, "System.Music.DisplayArtist"),
                ("Album", 140.0, "System.Music.AlbumTitle"),
                ("Durée", 80.0, "System.Media.Duration"),
            ],
            Self::Videos => &[
                ("Durée", 80.0, "System.Media.Duration"),
                ("Hauteur", 80.0, "System.Video.FrameHeight"),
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
        || e.attributs & EN_LIGNE != 0
        || matches!(e.adresse, Some(Adresse::Shell(_)))
    {
        return None;
    }
    let adresse = chemin.to_string_lossy().into_owned();
    p.prends((chemin, e.modifie, genre), || DemandeProprietes {
        adresse,
        noms: genre.colonnes().iter().map(|c| c.2.into()).collect(),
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
    }
}
