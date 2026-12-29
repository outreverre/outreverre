//! Icônes et vignettes déjà reçues, et celles qui manquent à l'écran.

use std::{collections::HashMap, os::windows::ffi::OsStrExt, path::PathBuf, sync::Arc};

use async_channel::Sender;
use gpui::{App, RenderImage};
use outreverre_core::{Adresse, Entree};
use outreverre_ipc::{DemandeImage, Image};
use outreverre_shell::{hote, images::Images};

use crate::onglet::Nouvelle;

/// Images gardées par génération. Deux générations vivent à la fois.
const GENERATION: usize = 600;
/// Au-delà, l'extension est tenue pour figée. Une vidéo sur le réseau peut être lente.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(8);

/// Fichier présent en ligne seulement : le lire le téléchargerait.
const EN_LIGNE: u32 = 0x1000 | 0x4_0000 | 0x40_0000;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Cle {
    /// Tous les fichiers de ce type ont la même icône.
    Type(String, u16),
    /// Ce fichier a la sienne, jusqu'à sa prochaine modification.
    Fichier(PathBuf, i64, u16),
}

type Recue = Option<Arc<RenderImage>>;

pub(crate) struct Icones {
    service: Option<Images<Cle>>,
    recentes: HashMap<Cle, Recue>,
    anciennes: HashMap<Cle, Recue>,
    manquantes: Vec<(Cle, DemandeImage)>,
    /// Dernière liste envoyée, pour ne pas répéter la même à chaque image dessinée.
    envoyees: Vec<Cle>,
}

impl Icones {
    /// Sans l'hôte à côté du programme, les icônes dessinées par nous restent.
    pub(crate) fn new(envoi: Sender<Nouvelle>) -> Self {
        let hote = Some(hote::programme()).filter(|p| p.exists());
        Self {
            service: hote.map(|h| {
                Images::new(h, PATIENCE, move |cle, image| {
                    let _ = envoi.send_blocking(Nouvelle::Icone(cle, dessinable(image)));
                })
            }),
            recentes: HashMap::new(),
            anciennes: HashMap::new(),
            manquantes: Vec::new(),
            envoyees: Vec::new(),
        }
    }

    /// Un nouveau dessin commence.
    pub(crate) fn commence(&mut self) {
        self.manquantes.clear();
    }

    /// L'image d'un fichier si elle est arrivée. Sinon elle est notée comme manquante.
    pub(crate) fn prends(
        &mut self,
        e: &Entree,
        chemin: impl FnOnce() -> PathBuf,
        cote: u16,
        vignette: bool,
        appareil: bool,
    ) -> Recue {
        self.service.as_ref()?;
        let ext = e.extension().to_ascii_lowercase();
        let en_ligne = e.attributs & EN_LIGNE != 0;
        // Lire une photo d'un téléphone pour sa vignette la transférerait en entier.
        let vignette = vignette && !matches!(e.adresse, Some(Adresse::Shell(_)));
        let propre =
            appareil || matches!(ext.as_str(), "exe" | "lnk" | "ico" | "url" | "scr" | "cur");
        let chemin = chemin();
        let cle = if !en_ligne && (vignette || propre) {
            Cle::Fichier(chemin.clone(), e.modifie, cote)
        } else {
            Cle::Type(ext, cote)
        };
        if let Some(i) = self.recentes.get(&cle) {
            return i.clone();
        }
        if let Some(i) = self.anciennes.remove(&cle) {
            self.recentes.insert(cle, i.clone());
            return i;
        }
        if self.manquantes.iter().all(|(c, _)| *c != cle) {
            let demande = DemandeImage {
                cote,
                icone_seule: en_ligne || !vignette,
                chemin: chemin.as_os_str().encode_wide().collect(),
            };
            self.manquantes.push((cle, demande));
        }
        None
    }

    /// Demande ce qui manque à l'écran. Ce qui en est sorti n'est plus attendu.
    pub(crate) fn demande(&mut self) {
        let cles: Vec<_> = self.manquantes.iter().map(|(c, _)| c.clone()).collect();
        if cles != self.envoyees
            && let Some(s) = &self.service
        {
            s.demande(self.manquantes.clone());
            self.envoyees = cles;
        }
    }

    pub(crate) fn recoit(&mut self, cle: Cle, image: Recue, cx: &mut App) {
        self.recentes.insert(cle, image);
        if self.recentes.len() > GENERATION {
            let parties =
                std::mem::replace(&mut self.anciennes, std::mem::take(&mut self.recentes));
            // Rend aussi leur place dans la mémoire du GPU.
            for i in parties.into_values().flatten() {
                cx.drop_image(i, None);
            }
        }
    }
}

fn dessinable(i: Image) -> Recue {
    if i.pixels.is_empty() {
        return None;
    }
    // GPUI attend du BGRA dans ce type prévu pour du RGBA.
    let t = image::RgbaImage::from_raw(i.largeur.into(), i.hauteur.into(), i.pixels)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(t)])))
}
