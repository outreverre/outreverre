//! Icônes et vignettes de Windows.

use std::{os::windows::ffi::OsStrExt, path::PathBuf, sync::Arc};

use async_channel::Sender;
use gpui::RenderImage;
use outreverre_core::{Adresse, Entree};
use outreverre_ipc::{DemandeImage, Image};

use crate::{
    onglet::Nouvelle,
    reserve::{EN_LIGNE, Reserve},
};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Cle {
    /// Tous les fichiers de ce type ont la même icône.
    Type(String, u16),
    /// Ce fichier a la sienne, jusqu'à sa prochaine modification.
    Fichier(PathBuf, i64, u16),
}

/// Rien quand Windows n'a pas d'image.
pub(crate) type Recue = Option<Arc<RenderImage>>;
pub(crate) type Icones = Reserve<Cle, Recue, DemandeImage>;

pub(crate) fn icones(envoi: Sender<Nouvelle>) -> Icones {
    Reserve::new(move |cle, image| {
        let _ = envoi.send_blocking(Nouvelle::Icone(cle, dessinable(image)));
    })
}

/// L'image d'un fichier. Rien tant qu'elle n'est pas arrivée.
pub(crate) fn image(
    icones: &mut Icones,
    e: &Entree,
    chemin: PathBuf,
    cote: u16,
    vignette: bool,
    appareil: bool,
) -> Recue {
    let ext = e.extension().to_ascii_lowercase();
    let en_ligne = e.attributs & EN_LIGNE != 0;
    // Lire une photo d'un téléphone pour sa vignette la transférerait en entier.
    let vignette = vignette && !matches!(e.adresse, Some(Adresse::Shell(_)));
    let propre = appareil || matches!(ext.as_str(), "exe" | "lnk" | "ico" | "url" | "scr" | "cur");
    let cle = if !en_ligne && (vignette || propre) {
        Cle::Fichier(chemin.clone(), e.modifie, cote)
    } else {
        Cle::Type(ext, cote)
    };
    icones
        .prends(cle, || DemandeImage {
            cote,
            icone_seule: en_ligne || !vignette,
            chemin: chemin.as_os_str().encode_wide().collect(),
        })
        .flatten()
}

fn dessinable(i: Image) -> Recue {
    if i.pixels.is_empty() {
        return None;
    }
    // GPUI attend du BGRA dans ce type prévu pour du RGBA.
    let t = image::RgbaImage::from_raw(i.largeur.into(), i.hauteur.into(), i.pixels)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(t)])))
}

pub(crate) fn poids(i: &Recue) -> usize {
    i.as_ref()
        .and_then(|i| i.as_bytes(0))
        .map_or(0, <[u8]>::len)
}
