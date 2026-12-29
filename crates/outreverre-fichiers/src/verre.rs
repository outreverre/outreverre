//! Le verre de la fenêtre : le fond d'écran, préparé par l'hôte, recalé à chaque dessin.

use std::sync::Arc;

use async_channel::Sender;
use gpui::{Div, ObjectFit, RenderImage, Window, div, img, prelude::*, px};
use outreverre_ipc::DemandeFond;
use outreverre_shell::{
    ecran::{Place, place, transparence_permise},
    hote,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::onglet::{Nouvelle, ailleurs};

pub(crate) enum Recu {
    /// Transparence coupée, ou fond illisible : la fenêtre prend un aplat.
    Aucun,
    Inchange,
    Neuf(String, Arc<RenderImage>),
}

#[derive(Default)]
pub(crate) struct Verre {
    image: Option<Arc<RenderImage>>,
    signature: String,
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

impl Verre {
    /// Vérifie le fond d'écran et les réglages, hors du fil d'interface.
    pub(crate) fn verifie(&mut self, window: &Window, envoi: &Sender<Nouvelle>) {
        let Some(p) = ou(window) else { return };
        self.ecran = Some(p.ecran);
        let d = DemandeFond {
            x: p.ecran.0 + p.largeur / 2,
            y: p.ecran.1 + p.hauteur / 2,
            connu: self.signature.clone(),
        };
        ailleurs(envoi, move || {
            let recu = if transparence_permise() {
                hote::fond(&hote::programme(), &d).map_or(Recu::Aucun, |f| {
                    if f.pixels.is_empty() && f.signature == d.connu && !f.signature.is_empty() {
                        return Recu::Inchange;
                    }
                    image::RgbaImage::from_raw(f.largeur, f.hauteur, f.pixels)
                        .filter(|i| i.width() > 0)
                        .map_or(Recu::Aucun, |i| {
                            let i = RenderImage::new(vec![image::Frame::new(i)]);
                            Recu::Neuf(f.signature, Arc::new(i))
                        })
                })
            } else {
                Recu::Aucun
            };
            Some(Nouvelle::Verre(recu))
        });
    }

    /// La fenêtre a bougé : un autre écran a un autre fond.
    pub(crate) fn suit(&mut self, window: &Window, envoi: &Sender<Nouvelle>) {
        if ou(window).is_some_and(|p| Some(p.ecran) != self.ecran) {
            self.verifie(window, envoi);
        }
    }

    /// Rend l'image remplacée, à retirer de la mémoire du GPU.
    pub(crate) fn recoit(&mut self, r: Recu) -> Option<Arc<RenderImage>> {
        match r {
            Recu::Inchange => None,
            Recu::Aucun => {
                self.signature.clear();
                self.image.take()
            }
            Recu::Neuf(s, i) => {
                self.signature = s;
                self.image.replace(i)
            }
        }
    }

    pub(crate) fn present(&self) -> bool {
        self.image.is_some()
    }

    /// La part du fond d'écran qui se trouve derrière la fenêtre.
    pub(crate) fn dessin(&self, window: &Window) -> Option<Div> {
        let i = self.image.clone()?;
        let p = ou(window)?;
        let l = |v: i32| px(v as f32 / window.scale_factor());
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .overflow_hidden()
                .child(
                    img(i)
                        .absolute()
                        .left(l(-p.x))
                        .top(l(-p.y))
                        .w(l(p.largeur))
                        .h(l(p.hauteur))
                        .object_fit(ObjectFit::Fill),
                ),
        )
    }
}
