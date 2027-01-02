//! Le verre de la fenêtre : le fond d'écran, préparé par l'hôte, recalé à chaque dessin. Le bord,
//! qui réfracte, se recalcule quand la fenêtre bouge ou change de taille.
//!
//! Dès que la vitre d'`outreverre-vitre` est prête, elle prend la place de cette image et montre en
//! direct les fenêtres de derrière. L'image reste là pour les cas où la vitre ne peut pas.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use async_channel::Sender;
use gpui::{
    App, Div, ObjectFit, RenderImage, Window, WindowBackgroundAppearance, div, img, prelude::*, px,
};
use outreverre_ipc::{DemandeFond, Fond};
use outreverre_shell::{
    ecran::{Place, place, transparence_permise},
    hote,
};
use outreverre_verre::{Image, Vitre, bords};
use outreverre_vitre::{Avis, Reglage, Vitre as Vive};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::{
    memoire,
    onglet::{Nouvelle, ailleurs},
};

/// Flou sous la liste, en pixels à 100 % : le moins qui empêche de lire deux textes à la fois.
const FLOU: f32 = 2.5;
/// Temps laissé à la vitre pour arriver avant de dessiner le fond d'écran à sa place. Elle met de
/// 150 à 250 ms.
const ATTENTE: Duration = Duration::from_millis(800);
/// Après tant d'échecs, la fenêtre garde le fond d'écran.
const ESSAIS: u8 = 3;
/// La vue choisie, à côté des onglets retenus.
const RETENUE: &str = "verre.txt";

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

/// Ce qu'on voit à travers la fenêtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Vue {
    /// Les fenêtres de derrière, à peine adoucies sous la liste.
    #[default]
    Adoucie,
    /// Les fenêtres de derrière, nettes partout.
    Nette,
    /// Le fond d'écran seul : rien à craindre d'un partage de cette fenêtre.
    Fond,
}

impl Vue {
    pub(crate) fn suivante(self) -> Self {
        match self {
            Self::Adoucie => Self::Nette,
            Self::Nette => Self::Fond,
            Self::Fond => Self::Adoucie,
        }
    }

    pub(crate) fn nom(self) -> &'static str {
        match self {
            Self::Adoucie => "adouci sous la liste",
            Self::Nette => "net partout",
            Self::Fond => "fond d'écran seul",
        }
    }

    fn mot(self) -> &'static str {
        match self {
            Self::Adoucie => "adouci",
            Self::Nette => "net",
            Self::Fond => "fond",
        }
    }

    /// Un mot inconnu rend le choix de départ.
    fn lit(mot: &str) -> Self {
        [Self::Nette, Self::Fond]
            .into_iter()
            .find(|v| v.mot() == mot.trim())
            .unwrap_or_default()
    }

    /// La zone de la liste : volet d'accès, bandeau et marges, comme dans `fenetre`.
    fn reglage(self) -> Reglage {
        Reglage {
            gauche: 204.0,
            haut: 48.0,
            droite: 8.0,
            bas: 8.0,
            flou: if self == Self::Adoucie { FLOU } else { 0.0 },
        }
    }
}

#[derive(Default)]
pub(crate) struct Verre {
    matiere: Option<Box<Matiere>>,
    /// Bord dessiné, et la place pour laquelle il l'est.
    bord: (Option<Vitre>, Vec<Bord>),
    /// Écran pour lequel l'image est demandée.
    ecran: Option<(i32, i32)>,
    pub(crate) vue: Vue,
    vive: Option<Vive>,
    /// La vitre est à l'écran, sur un fond clair ou sombre.
    direct: Option<bool>,
    transparente: bool,
    /// Heure où la vitre a été demandée, tant qu'elle n'a pas répondu.
    demandee: Option<Instant>,
    /// Vue que la vitre applique.
    posee: Vue,
    pub(crate) permise: bool,
    perdue: bool,
    tour: u32,
    echecs: u8,
}

/// La poignée Windows de cette fenêtre. Une fenêtre d'essai n'en a pas.
pub(crate) fn poignee(window: &Window) -> Option<isize> {
    // Le trait et la fenêtre ont chacun leur `window_handle`.
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

fn ou(window: &Window) -> Option<Place> {
    place(poignee(window)?)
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
        self.perdue = false;
        let connu = self.matiere.as_ref().map(|m| m.signature.clone());
        let d = DemandeFond {
            x: p.ecran.0 + p.largeur / 2,
            y: p.ecran.1 + p.hauteur / 2,
            connu: connu.unwrap_or_default(),
        };
        ailleurs(envoi, move || {
            let permise = transparence_permise();
            let fond = permise
                .then(|| hote::fond(&hote::programme(), &d))
                .flatten();
            Some(Nouvelle::Verre(
                permise,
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

    /// Accorde la vitre à ce qui est voulu. La fenêtre devient transparente une fois la vitre
    /// dessous, et opaque avant qu'on la retire.
    pub(crate) fn accorde(&mut self, window: &Window, envoi: &Sender<Nouvelle>) {
        let voulue = self.permise && self.vue != Vue::Fond && !self.perdue && self.echecs < ESSAIS;
        if !voulue {
            self.direct = None;
            self.demandee = None;
        } else if self.vive.is_none() {
            self.vive = poignee(window).and_then(|h| {
                self.tour += 1;
                let (envoi, tour) = (envoi.clone(), self.tour);
                let avis = move |a| {
                    let _ = envoi.try_send(Nouvelle::Vitre(tour, a));
                };
                Vive::new(h, self.vue.reglage(), avis).ok()
            });
            self.demandee = self.vive.is_some().then(Instant::now);
            // Si elle ne répond pas, il faudra redessiner sans elle.
            ailleurs(envoi, || {
                std::thread::sleep(ATTENTE);
                Some(Nouvelle::Redessine)
            });
        } else if let Some(v) = &self.vive
            && self.posee != self.vue
        {
            v.regle(self.vue.reglage());
        }
        self.posee = self.vue;
        let transparente = self.direct.is_some();
        if self.transparente != transparente {
            self.transparente = transparente;
            window.set_background_appearance(if transparente {
                WindowBackgroundAppearance::Transparent
            } else {
                WindowBackgroundAppearance::Opaque
            });
        }
        if !voulue {
            self.vive = None;
        }
    }

    pub(crate) fn avise(&mut self, tour: u32, a: Avis) {
        if tour != self.tour || self.vive.is_none() {
            return;
        }
        match a {
            Avis::Prete { clair } => {
                self.direct = Some(clair);
                self.demandee = None;
            }
            Avis::Ambiance { clair } => self.direct = self.direct.map(|_| clair),
            Avis::Perdue => {
                self.demandee = None;
                self.perdue = true;
                self.echecs += 1;
            }
        }
    }

    pub(crate) fn en_direct(&self) -> bool {
        self.direct.is_some()
    }

    /// Passe à la vue suivante et la retient.
    pub(crate) fn change(&mut self) {
        self.vue = self.vue.suivante();
        let mot = self.vue.mot();
        // Un essai du clavier ne doit rien écrire chez l'utilisateur.
        if !cfg!(test)
            && let Some(f) = memoire::fichier()
        {
            std::thread::spawn(move || {
                if let Some(d) = f.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                let _ = std::fs::write(f.with_file_name(RETENUE), mot);
            });
        }
    }

    pub(crate) fn new() -> Self {
        let lu = memoire::fichier()
            .filter(|_| !cfg!(test))
            .and_then(|f| std::fs::read_to_string(f.with_file_name(RETENUE)).ok());
        Self {
            vue: lu.map_or_else(Vue::default, |m| Vue::lit(&m)),
            ..Self::default()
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
        self.direct.is_some() || self.matiere.is_some() && !self.vitre_attendue()
    }

    /// La vitre va arriver. Dessiner le fond d'écran pour si peu de temps bloquerait la fenêtre une
    /// vingtaine de millisecondes : son bord se calcule, et toute l'image part au GPU.
    fn vitre_attendue(&self) -> bool {
        self.demandee.is_some_and(|t| t.elapsed() < ATTENTE)
    }

    /// Le fond est clair : le texte doit être sombre.
    pub(crate) fn clair(&self) -> bool {
        self.direct
            .unwrap_or_else(|| self.matiere.as_ref().is_some_and(|m| m.clair))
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
        if self.en_direct() || self.vitre_attendue() {
            return None;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_vue_choisie_se_retient() {
        let mut v = Vue::default();
        for _ in 0..3 {
            assert_eq!(Vue::lit(v.mot()), v);
            v = v.suivante();
        }
        assert_eq!(v, Vue::default());
        assert_eq!(Vue::lit("autre chose"), Vue::default());
    }

    #[test]
    fn seule_la_vue_adoucie_floute() {
        assert!(Vue::Adoucie.reglage().flou > 0.0);
        assert!(Vue::Nette.reglage().flou <= 0.0);
    }

    #[test]
    fn le_fond_n_attend_la_vitre_qu_un_moment() {
        let mut v = Verre {
            demandee: Some(Instant::now()),
            ..Verre::default()
        };
        assert!(v.vitre_attendue());
        v.demandee = Instant::now().checked_sub(ATTENTE);
        assert!(!v.vitre_attendue());
    }

    #[test]
    fn une_vitre_retiree_ne_parle_plus() {
        let mut v = Verre::default();
        v.avise(0, Avis::Prete { clair: true });
        assert!(!v.en_direct());
    }
}
