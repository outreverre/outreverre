//! Le verre de la fenêtre : le fond d'écran, préparé par l'hôte, recalé à chaque dessin. Le bord,
//! qui réfracte, se recalcule quand la fenêtre bouge ou change de taille.

use std::sync::Arc;

use async_channel::Sender;
use gpui::{App, Div, ObjectFit, RenderImage, Window, div, img, prelude::*, px};
use outreverre_ipc::{DemandeFond, Fond};
use outreverre_shell::{
    ecran::{Place, place, transparence_permise},
    hote,
};
use outreverre_verre::{Image, Vitre, bords};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::onglet::{Nouvelle, ailleurs};

/// Le fond d'un écran, prêt à dessiner.
pub(crate) struct Matiere {
    signature: String,
    clair: bool,
    largeur: usize,
    hauteur: usize,
    net: Vec<u8>,
    flou: Arc<RenderImage>,
}

pub(crate) enum Recu {
    /// Transparence coupée, ou fond illisible : la fenêtre prend un aplat.
    Aucun,
    Inchange,
    Neuf(Box<Matiere>),
}

/// Une image du bord, sa place et sa taille dans la fenêtre, en pixels d'écran.
type Bord = (Arc<RenderImage>, [usize; 4]);

#[derive(Default)]
pub(crate) struct Verre {
    matiere: Option<Box<Matiere>>,
    /// Bord dessiné, et la place pour laquelle il l'est.
    bord: (Option<Vitre>, Vec<Bord>),
    /// Écran pour lequel l'image est demandée.
    ecran: Option<(i32, i32)>,
}

fn ou(window: &Window) -> Option<Place> {
    // Le trait et la fenêtre ont chacun leur `window_handle`.
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => place(h.hwnd.get()),
        _ => None,
    }
}

fn image(largeur: usize, hauteur: usize, pixels: Vec<u8>) -> Option<Arc<RenderImage>> {
    image::RgbaImage::from_raw(largeur as u32, hauteur as u32, pixels)
        .filter(|i| i.width() > 0)
        .map(|i| Arc::new(RenderImage::new(vec![image::Frame::new(i)])))
}

fn recu(f: Fond, connu: &str) -> Recu {
    if f.net.is_empty() && f.signature == connu && !connu.is_empty() {
        return Recu::Inchange;
    }
    let (largeur, hauteur) = (f.largeur as usize, f.hauteur as usize);
    image(largeur, hauteur, f.flou).map_or(Recu::Aucun, |flou| {
        Recu::Neuf(Box::new(Matiere {
            signature: f.signature,
            clair: f.clair,
            largeur,
            hauteur,
            net: f.net,
            flou,
        }))
    })
}

impl Verre {
    /// Vérifie le fond d'écran et les réglages, hors du fil d'interface.
    pub(crate) fn verifie(&mut self, window: &Window, envoi: &Sender<Nouvelle>) {
        let Some(p) = ou(window) else { return };
        self.ecran = Some(p.ecran);
        let connu = self.matiere.as_ref().map(|m| m.signature.clone());
        let d = DemandeFond {
            x: p.ecran.0 + p.largeur / 2,
            y: p.ecran.1 + p.hauteur / 2,
            connu: connu.unwrap_or_default(),
        };
        ailleurs(envoi, move || {
            let fond = transparence_permise()
                .then(|| hote::fond(&hote::programme(), &d))
                .flatten();
            Some(Nouvelle::Verre(
                fond.map_or(Recu::Aucun, |f| recu(f, &d.connu)),
            ))
        });
    }

    /// La fenêtre a bougé : un autre écran a un autre fond.
    pub(crate) fn suit(&mut self, window: &Window, envoi: &Sender<Nouvelle>) {
        if ou(window).is_some_and(|p| Some(p.ecran) != self.ecran) {
            self.verifie(window, envoi);
        }
    }

    /// Libère les images remplacées, mémoire du GPU comprise.
    pub(crate) fn recoit(&mut self, r: Recu, cx: &mut App) {
        let neuf = match r {
            Recu::Inchange => return,
            Recu::Aucun => None,
            Recu::Neuf(m) => Some(m),
        };
        if let Some(m) = std::mem::replace(&mut self.matiere, neuf) {
            cx.drop_image(m.flou, None);
        }
        self.efface_le_bord(cx);
    }

    fn efface_le_bord(&mut self, cx: &mut App) {
        self.bord.0 = None;
        for (i, _) in self.bord.1.drain(..) {
            cx.drop_image(i, None);
        }
    }

    pub(crate) fn present(&self) -> bool {
        self.matiere.is_some()
    }

    /// Le fond est clair : le texte doit être sombre.
    pub(crate) fn clair(&self) -> bool {
        self.matiere.as_ref().is_some_and(|m| m.clair)
    }

    /// Recalcule le bord s'il ne correspond plus à la place de la fenêtre.
    fn suit_le_bord(&mut self, v: Vitre, cx: &mut App) {
        if self.bord.0 == Some(v) {
            return;
        }
        self.efface_le_bord(cx);
        let Some(m) = &self.matiere else { return };
        let vue = |octets| Image {
            largeur: m.largeur,
            hauteur: m.hauteur,
            pixels: <[u8]>::as_chunks(octets).0,
        };
        let flou = m.flou.as_bytes(0).unwrap_or_default();
        self.bord = (
            Some(v),
            bords(&vue(&m.net), &vue(flou), &v)
                .into_iter()
                .filter_map(|b| {
                    let place = [b.x, b.y, b.largeur, b.hauteur];
                    Some((image(b.largeur, b.hauteur, b.pixels)?, place))
                })
                .collect(),
        );
    }

    /// La part du fond d'écran qui se trouve derrière la fenêtre, déviée au bord.
    pub(crate) fn dessin(&mut self, window: &Window, cx: &mut App) -> Option<Div> {
        let flou = self.matiere.as_ref()?.flou.clone();
        let p = ou(window)?;
        let echelle = window.scale_factor();
        let taille = window.viewport_size();
        self.suit_le_bord(
            Vitre {
                x: p.x,
                y: p.y,
                largeur: (f32::from(taille.width) * echelle).round() as usize,
                hauteur: (f32::from(taille.height) * echelle).round() as usize,
                echelle,
                ecran: p.largeur.max(0) as usize,
            },
            cx,
        );
        let l = |v: f32| px(v / echelle);
        let pose = |i, [x, y, largeur, hauteur]: [f32; 4]| {
            img(i)
                .absolute()
                .left(l(x))
                .top(l(y))
                .w(l(largeur))
                .h(l(hauteur))
                .object_fit(ObjectFit::Fill)
        };
        let ecran = [-p.x, -p.y, p.largeur, p.hauteur].map(|v| v as f32);
        let bords = self.bord.1.iter();
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .overflow_hidden()
                .child(pose(flou, ecran))
                .children(bords.map(|(i, place)| pose(i.clone(), place.map(|v| v as f32)))),
        )
    }
}
