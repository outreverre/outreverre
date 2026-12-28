//! La vue de la barre, et son ouverture sur chaque écran.

use std::{
    error::Error,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
};

use gpui::{
    AsyncApp, Bounds, Context, Render, Window, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, div, point, prelude::*, px, rgb, rgba, size,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::HWND;

use crate::scene::Forme;

/// Hauteur logique de la barre, celle de Windows 11.
pub(crate) const HAUTEUR: i32 = 48;

/// Largeurs logiques des trois îlots, communes au verre et à GPUI.
const LARGEURS: [f32; 3] = [140.0, 170.0, 90.0];
const RAYON: f32 = 14.0;

/// Les mêmes îlots, en formes de verre relatives au coin de la barre.
pub(crate) fn formes(largeur: f32) -> [Forme; 3] {
    let [a, b, c] = LARGEURS;
    let jeu = (largeur - 16.0 - a - b - c) / 2.0;
    [(8.0, a), (8.0 + a + jeu, b), (largeur - 8.0 - c, c)]
        .map(|(x, l)| Forme::simple([x, 4.0, l, 40.0], RAYON, 2.5, 0.10))
}

/// Ce que la vue compte, lu par l'essai.
#[derive(Debug, Default)]
pub(crate) struct Compteurs {
    pub(crate) rendus: AtomicU32,
    pub(crate) clics: AtomicU32,
    /// Échelle vue par GPUI au dernier rendu, en centièmes.
    pub(crate) echelle: AtomicU32,
}

#[derive(Debug)]
pub(crate) struct Barre {
    pub(crate) hwnd: HWND,
    pub(crate) compteurs: Arc<Compteurs>,
}

struct Vue {
    /// Le verre est dessous : les îlots GPUI ne peignent plus de fond.
    verre: bool,
    compteurs: Arc<Compteurs>,
}

impl Render for Vue {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.compteurs.rendus.fetch_add(1, Relaxed);
        let echelle = (window.scale_factor() * 100.0).round();
        self.compteurs.echelle.store(echelle as u32, Relaxed);
        let verre = self.verre;
        let [gauche, centre, droite] = LARGEURS;
        let ilot = |largeur: f32| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .h(px(40.0))
                .w(px(largeur))
                .justify_center()
                .rounded(px(RAYON))
                .when(!verre, |s| {
                    s.bg(rgba(0x0c_16_1c_d8))
                        .border_1()
                        .border_color(rgba(0xff_ff_ff_2e))
                })
        };
        let clics = self.compteurs.clics.load(Relaxed);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_between()
            .px_2()
            .text_color(rgb(0xf2_f6_f7))
            .text_size(px(13.0))
            .child(ilot(gauche).child(format!("Écran à {echelle} %")))
            .child(
                // Au centre : c'est là que l'essai clique.
                ilot(centre)
                    .id("compteur")
                    .hover(|s| s.bg(rgba(0xff_ff_ff_24)))
                    .on_click(cx.listener(|vue, _, _, cx| {
                        vue.compteurs.clics.fetch_add(1, Relaxed);
                        cx.notify();
                    }))
                    .child(format!("Clics reçus : {clics}")),
            )
            .child(
                ilot(droite)
                    .id("quitter")
                    .on_click(|_, _, cx| cx.quit())
                    .child("Quitter"),
            )
    }
}

/// Ouvre une barre par écran, en bas de la zone de travail, sans prendre le focus.
pub(crate) async fn ouvre_toutes(
    cx: &mut AsyncApp,
    verre: bool,
) -> Result<Vec<Barre>, Box<dyn Error>> {
    let ecrans = cx.update(|cx| cx.displays());
    let mut barres = Vec::new();
    for ecran in ecrans {
        let zone = ecran.visible_bounds();
        let hauteur = px(HAUTEUR as f32);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(zone.left(), zone.bottom() - hauteur),
                size: size(zone.size.width, hauteur),
            })),
            display_id: Some(ecran.id()),
            titlebar: None,
            focus: false,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let compteurs = Arc::new(Compteurs::default());
        let vue = Vue {
            verre,
            compteurs: compteurs.clone(),
        };
        let ouverte = cx
            .update(|cx| cx.open_window(options, move |_, cx| cx.new(|_| vue)))
            .await?;
        let hwnd = ouverte.update(cx, |_, window, _| {
            match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Win32(h)) => Ok(HWND(h.hwnd.get() as *mut _)),
                autre => Err(format!("pas de HWND : {autre:?}")),
            }
        })??;
        barres.push(Barre { hwnd, compteurs });
    }
    Ok(barres)
}
