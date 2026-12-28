//! La fenêtre de fichiers. Elle ne touche ni disque ni COM : tout passe par des fils à part.

use std::{
    ffi::OsString,
    ops::Range,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, Entity, FocusHandle, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, NavigationDirection, Pixels, ScrollStrategy,
    Stateful, Subscription, TitlebarOptions, UniformListScrollHandle, Window, WindowBounds,
    WindowControlArea, WindowOptions, div, point, prelude::*, px, size, uniform_list,
};
use outreverre_core::{Cle, Entree, Historique, Liste, Modele, Selection, Sens, Tri};
use outreverre_shell::{
    Dossier, Etat, Lieu, Vue,
    lieux::{self, Cible, Disque},
    texte::{cle_de_tri, date_courte},
};

use crate::{
    saisie::{Geste, Saisie},
    theme,
};

const LIGNE: f32 = 32.0;
/// Au-delà, une nouvelle lettre commence une nouvelle recherche.
const FRAPPE: Duration = Duration::from_millis(1000);

/// Ce que les fils rapportent à la fenêtre.
enum Nouvelle {
    /// Vue d'un dossier, avec le numéro de l'ouverture qui l'a demandée.
    Vue(u64, Vue),
    Disques(Vec<Disque>),
    Personnels(Vec<(String, PathBuf)>),
    Cible(Result<Cible, String>),
    Echec(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Liste,
    Adresse,
    Filtre,
}

struct Fenetre {
    lieux: Historique<Lieu>,
    /// Compte les ouvertures : une vue en retard d'un dossier quitté est ignorée.
    ouverture: u64,
    dossier: Option<Dossier>,
    vue: Vue,
    disques: Vec<Disque>,
    personnels: Vec<(String, PathBuf)>,
    selection: Selection,
    /// Élément à choisir dès qu'il apparaît : le dossier d'où l'on remonte.
    attendu: Option<String>,
    tri: Tri,
    caches: bool,
    filtre: String,
    mode: Mode,
    saisie: Entity<Saisie>,
    focus: FocusHandle,
    defilement: UniformListScrollHandle,
    /// Écart entre la souris et le haut du curseur de défilement, pendant qu'on le tire.
    tire: Option<Pixels>,
    frappe: (String, Option<Instant>),
    message: Option<String>,
    envoi: Sender<Nouvelle>,
    _abonnements: Vec<Subscription>,
}

/// Ouvre une fenêtre. Sans dossier, elle montre Ce PC.
pub(crate) fn ouvre(depart: Option<String>, focus: bool, cx: &mut App) {
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1060.0), px(660.0)),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some("Outreverre".into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_min_size: Some(size(px(560.0), px(320.0))),
        focus,
        ..Default::default()
    };
    cx.open_window(options, |window, cx| {
        cx.new(|cx| Fenetre::new(depart, window, cx))
    })
    .detach();
}

/// Lance un travail qui peut durer, hors du fil d'interface.
fn ailleurs(envoi: &Sender<Nouvelle>, f: impl FnOnce() -> Option<Nouvelle> + Send + 'static) {
    let envoi = envoi.clone();
    std::thread::spawn(move || {
        if let Some(n) = f() {
            let _ = envoi.send_blocking(n);
        }
    });
}

impl Fenetre {
    fn new(depart: Option<String>, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let (envoi, reception) = async_channel::unbounded();
        let saisie = cx.new(Saisie::new);
        let abonnement = cx.subscribe_in(&saisie, window, Self::saisi);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.spawn(async move |f, cx| Self::ecoute(reception, &f, cx).await)
            .detach();
        ailleurs(&envoi, || {
            Some(Nouvelle::Personnels(lieux::dossiers_personnels()))
        });
        ailleurs(&envoi, || Some(Nouvelle::Disques(lieux::disques())));
        if let Some(d) = depart {
            ailleurs(&envoi, move || {
                Some(Nouvelle::Cible(lieux::comprend(&d, &Lieu::CePc)))
            });
        }
        Self {
            lieux: Historique::new(Lieu::CePc),
            ouverture: 0,
            dossier: None,
            vue: Vue {
                liste: Arc::default(),
                etat: Etat::EnCours,
            },
            disques: Vec::new(),
            personnels: Vec::new(),
            selection: Selection::default(),
            attendu: None,
            tri: Tri::default(),
            caches: false,
            filtre: String::new(),
            mode: Mode::Liste,
            saisie,
            focus,
            defilement: UniformListScrollHandle::new(),
            tire: None,
            frappe: (String::new(), None),
            message: None,
            envoi,
            _abonnements: vec![abonnement],
        }
    }

    async fn ecoute(
        reception: Receiver<Nouvelle>,
        f: &gpui::WeakEntity<Self>,
        cx: &mut gpui::AsyncApp,
    ) {
        while let Ok(n) = reception.recv().await {
            if f.update(cx, |f, cx| f.apprend(n, cx)).is_err() {
                return;
            }
        }
    }

    fn apprend(&mut self, n: Nouvelle, cx: &mut Context<'_, Self>) {
        match n {
            Nouvelle::Vue(o, v) if o == self.ouverture => self.recoit(v),
            Nouvelle::Vue(..) => return,
            Nouvelle::Personnels(p) => self.personnels = p,
            Nouvelle::Disques(d) => {
                self.disques = d;
                if *self.lieux.actuel() == Lieu::CePc {
                    self.montre_les_disques();
                }
            }
            Nouvelle::Cible(Ok(Cible::Lieu(l))) => self.va(l),
            Nouvelle::Cible(Ok(Cible::Fichier(p))) => self.lance(p),
            Nouvelle::Cible(Err(m)) | Nouvelle::Echec(m) => self.message = Some(m),
        }
        cx.notify();
    }

    fn recoit(&mut self, v: Vue) {
        self.selection.suit(&self.vue.liste, &v.liste);
        self.vue = v;
        if let Some(nom) = &self.attendu {
            let l = &self.vue.liste;
            let trouve = (0..l.len()).find(|&i| l.entree(i).is_some_and(|e| *e.nom == **nom));
            if let Some(i) = trouve {
                self.attendu = None;
                self.selection.seul(l, i);
                self.defilement.scroll_to_item(i, ScrollStrategy::Center);
            } else if self.vue.etat != Etat::EnCours {
                self.attendu = None;
            }
        }
    }

    /// Ce PC est une liste comme une autre : le clavier et la sélection y marchent pareil.
    fn montre_les_disques(&mut self) {
        let mut m = Modele::new(self.tri, true);
        m.filtre(&self.filtre);
        for d in &self.disques {
            let nom: Vec<u16> = d.nom.encode_utf16().collect();
            m.ajoute(Entree {
                cle: cle_de_tri(&nom),
                nom: d.nom.as_str().into(),
                brut: None,
                taille: d.total,
                modifie: 0,
                attributs: 0x10,
            });
        }
        let liste = Arc::new(m.liste());
        self.recoit(Vue {
            liste,
            etat: Etat::Pret,
        });
    }

    // Navigation

    fn va(&mut self, l: Lieu) {
        if *self.lieux.actuel() == l {
            return self.relit();
        }
        self.lieux.va(l);
        self.charge();
    }

    fn charge(&mut self) {
        self.ouverture += 1;
        self.dossier = None;
        self.selection = Selection::default();
        self.filtre.clear();
        self.mode = Mode::Liste;
        self.message = None;
        self.frappe.0.clear();
        self.vue = Vue {
            liste: Arc::default(),
            etat: Etat::EnCours,
        };
        self.defilement.scroll_to_item(0, ScrollStrategy::Top);
        let Lieu::Dossier(p) = self.lieux.actuel() else {
            self.montre_les_disques();
            let envoi = &self.envoi;
            return ailleurs(envoi, || Some(Nouvelle::Disques(lieux::disques())));
        };
        let (envoi, o) = (self.envoi.clone(), self.ouverture);
        let d = Dossier::ouvre(p.clone(), self.tri, self.caches, move |v| {
            let _ = envoi.send_blocking(Nouvelle::Vue(o, v));
        });
        match d {
            Ok(d) => self.dossier = Some(d),
            Err(e) => self.vue.etat = Etat::Erreur(e.to_string()),
        }
    }

    fn remonte(&mut self) {
        let ici = self.lieux.actuel();
        let Some(parent) = ici.parent() else { return };
        let nom = match (ici, &parent) {
            (Lieu::Dossier(p), Lieu::CePc) => self
                .disques
                .iter()
                .find(|d| d.racine == *p)
                .map(|d| d.nom.clone()),
            _ => Some(ici.nom()),
        };
        self.attendu = nom;
        self.lieux.va(parent);
        self.charge();
    }

    fn recule(&mut self) {
        let ici = self.lieux.actuel().clone();
        if self.lieux.precedent() {
            if ici.parent().as_ref() == Some(self.lieux.actuel()) {
                self.attendu = Some(ici.nom());
            }
            self.charge();
        }
    }

    fn avance(&mut self) {
        if self.lieux.suivant() {
            self.charge();
        }
    }

    fn relit(&mut self) {
        match &self.dossier {
            Some(d) => d.relit(),
            None => ailleurs(&self.envoi, || Some(Nouvelle::Disques(lieux::disques()))),
        }
    }

    fn lance(&mut self, p: PathBuf) {
        self.message = None;
        ailleurs(&self.envoi, move || {
            lieux::ouvre(&p).err().map(Nouvelle::Echec)
        });
    }

    fn ouvre_rang(&mut self, rang: usize) {
        let Some(e) = self.vue.liste.entree(rang).cloned() else {
            return;
        };
        let Lieu::Dossier(ici) = self.lieux.actuel() else {
            if let Some(d) = self.disques.iter().find(|d| *d.nom == *e.nom) {
                self.va(Lieu::Dossier(d.racine.clone()));
            }
            return;
        };
        let nom = match &e.brut {
            Some(b) => OsString::from_wide(b),
            None => OsString::from(&*e.nom),
        };
        let p = ici.join(nom);
        if e.est_dossier() {
            self.va(Lieu::Dossier(p));
        } else {
            self.lance(p);
        }
    }

    // Affichage

    fn trie_par(&mut self, cle: Cle) {
        let sens = match (self.tri.cle == cle, self.tri.sens) {
            (true, Sens::Croissant) => Sens::Decroissant,
            _ => Sens::Croissant,
        };
        self.tri = Tri { cle, sens };
        match &self.dossier {
            Some(d) => d.trie(self.tri),
            None => self.montre_les_disques(),
        }
    }

    fn filtre_par(&mut self, texte: &str) {
        if self.filtre != texte {
            self.filtre = texte.to_owned();
            match &self.dossier {
                Some(d) => d.filtre(self.filtre.clone()),
                None => self.montre_les_disques(),
            }
        }
    }

    fn edite(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.mode = mode;
        let texte = match (mode, self.lieux.actuel()) {
            (Mode::Adresse, Lieu::Dossier(p)) => p.display().to_string(),
            (Mode::Filtre, _) => self.filtre.clone(),
            _ => String::new(),
        };
        self.saisie.update(cx, |s, cx| {
            s.remplit(texte, cx);
            window.focus(&s.focus, cx);
        });
        cx.notify();
    }

    fn saisi(
        &mut self,
        saisie: &Entity<Saisie>,
        geste: &Geste,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let texte = saisie.read(cx).texte().to_owned();
        match (self.mode, geste) {
            (Mode::Filtre, Geste::Change) => self.filtre_par(&texte),
            (_, Geste::Change) => {}
            (mode, fin) => {
                if mode == Mode::Adresse && *fin == Geste::Valide {
                    let ici = self.lieux.actuel().clone();
                    ailleurs(&self.envoi, move || {
                        Some(Nouvelle::Cible(lieux::comprend(&texte, &ici)))
                    });
                } else if mode == Mode::Filtre && *fin == Geste::Annule {
                    self.filtre_par("");
                }
                self.mode = Mode::Liste;
                window.focus(&self.focus, cx);
            }
        }
        cx.notify();
    }

    fn rang_actif(&self) -> Option<usize> {
        self.selection
            .actif()
            .and_then(|id| self.vue.liste.rang(id))
    }

    fn par_page(&self) -> usize {
        let h = self.defilement.0.borrow().base_handle.bounds().size.height;
        ((h / px(LIGNE)) as usize).saturating_sub(1).max(1)
    }

    /// Raccourcis valables partout dans la fenêtre.
    fn touche_generale(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let m = e.keystroke.modifiers;
        match (e.keystroke.key.as_str(), m.control, m.alt) {
            ("left", false, true) => self.recule(),
            ("right", false, true) => self.avance(),
            ("up", false, true) => self.remonte(),
            ("f5", ..) => self.relit(),
            ("l", true, false) | ("d", false, true) | ("f4", false, false) => {
                self.edite(Mode::Adresse, window, cx);
            }
            ("f" | "e", true, false) | ("f3", ..) => self.edite(Mode::Filtre, window, cx),
            ("h", true, false) => {
                self.caches = !self.caches;
                if let Some(d) = &self.dossier {
                    d.montre_les_caches(self.caches);
                }
            }
            ("n", true, false) => {
                let ici = match self.lieux.actuel() {
                    Lieu::Dossier(p) => Some(p.display().to_string()),
                    Lieu::CePc => None,
                };
                cx.defer(move |cx| ouvre(ici, true, cx));
            }
            ("w", true, false) => window.remove_window(),
            _ => return,
        }
        // Un chargement quitte la saisie : le clavier doit suivre.
        if self.mode == Mode::Liste {
            window.focus(&self.focus, cx);
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Déplacements et choix dans la liste.
    fn touche_liste(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let m = e.keystroke.modifiers;
        if m.alt || m.platform {
            return;
        }
        let dernier = self.vue.liste.len().saturating_sub(1);
        let actif = self.rang_actif();
        let page = self.par_page();
        let depuis = |f: &dyn Fn(usize) -> usize| actif.map_or(0, f).min(dernier);
        let cherche = !self.frappe.0.is_empty() && self.frappe_recente();
        let but = match e.keystroke.key.as_str() {
            "down" => depuis(&|r| r + 1),
            "up" => depuis(&|r| r.saturating_sub(1)),
            "pagedown" => depuis(&|r| r + page),
            "pageup" => depuis(&|r| r.saturating_sub(page)),
            "home" => 0,
            "end" => dernier,
            "enter" => {
                if let Some(r) = actif {
                    self.ouvre_rang(r);
                }
                cx.stop_propagation();
                return cx.notify();
            }
            "backspace" => {
                self.recule();
                cx.stop_propagation();
                return cx.notify();
            }
            "escape" => {
                self.selection.vide();
                self.message = None;
                self.filtre_par("");
                return cx.notify();
            }
            "a" if m.control => {
                self.selection.tout(&self.vue.liste);
                return cx.notify();
            }
            "space" if !cherche => {
                if let Some(r) = actif {
                    if m.control {
                        self.selection.bascule(&self.vue.liste, r);
                    } else {
                        self.selection.seul(&self.vue.liste, r);
                    }
                }
                return cx.notify();
            }
            _ if m.control => return,
            _ => return self.frappe(e, actif, cx),
        };
        let l = &self.vue.liste;
        match (m.shift, m.control) {
            (true, _) => self.selection.etend(l, but),
            (_, true) => self.selection.deplace(l, but),
            _ => self.selection.seul(l, but),
        }
        self.defilement.scroll_to_item(but, ScrollStrategy::Nearest);
        cx.stop_propagation();
        cx.notify();
    }

    fn frappe_recente(&self) -> bool {
        self.frappe.1.is_some_and(|t| t.elapsed() < FRAPPE)
    }

    /// Taper un début de nom y va. Répéter une lettre passe au suivant.
    fn frappe(&mut self, e: &KeyDownEvent, actif: Option<usize>, cx: &mut Context<'_, Self>) {
        let Some(c) = e.keystroke.key_char.as_ref() else {
            return;
        };
        if c.chars().any(char::is_control) {
            return;
        }
        if !self.frappe_recente() {
            self.frappe.0.clear();
        }
        self.frappe.1 = Some(Instant::now());
        let repete = self.frappe.0 == *c;
        if !repete {
            self.frappe.0.push_str(c);
        }
        let suivant = repete || self.frappe.0 == *c;
        let depuis = actif.map_or(0, |r| if suivant { r + 1 } else { r });
        if let Some(r) = self.vue.liste.cherche(&self.frappe.0, depuis) {
            self.selection.seul(&self.vue.liste, r);
            self.defilement.scroll_to_item(r, ScrollStrategy::Nearest);
        }
        cx.stop_propagation();
        cx.notify();
    }

    // Morceaux de la fenêtre

    fn bouton(
        id: &'static str,
        glyphe: &'static str,
        nom: &'static str,
        actif: bool,
        cx: &mut Context<'_, Self>,
        f: fn(&mut Self),
    ) -> Stateful<Div> {
        div()
            .id(id)
            .aria_label(nom)
            .size(px(32.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.0))
            .child(theme::glyphe(glyphe))
            .when(!actif, |d| d.opacity(0.35))
            .when(actif, |d| {
                d.hover(|s| s.bg(theme::survol()))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        f(v);
                        cx.notify();
                    }))
            })
    }

    fn chemin(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        if self.mode == Mode::Adresse {
            return div()
                .flex_1()
                .min_w_0()
                .px_3()
                .py(px(5.0))
                .rounded(px(8.0))
                .bg(theme::contenu())
                .border_1()
                .border_color(theme::lumiere())
                .child(self.saisie.clone())
                .into_any_element();
        }
        let etapes = self.lieux.actuel().etapes();
        let n = etapes.len();
        // Un chemin profond garde ses dernières étapes, les plus utiles.
        let saute = n.saturating_sub(5);
        div()
            .id("chemin")
            .flex_1()
            .min_w_0()
            .h(px(32.0))
            .flex()
            .items_center()
            .overflow_hidden()
            .when(saute > 0, |d| {
                d.child(div().text_color(theme::doux()).child("…"))
            })
            .children(
                etapes
                    .into_iter()
                    .enumerate()
                    .skip(saute)
                    .map(|(i, (nom, l))| {
                        div()
                            .flex()
                            .items_center()
                            .min_w_0()
                            .when(i > 0, |d| {
                                d.child(
                                    theme::glyphe("\u{e76c}")
                                        .text_size(px(9.0))
                                        .px_1()
                                        .text_color(theme::doux()),
                                )
                            })
                            .child(
                                div()
                                    .id(("etape", i))
                                    .px(px(6.0))
                                    .py(px(3.0))
                                    .rounded(px(6.0))
                                    .truncate()
                                    .hover(|s| s.bg(theme::survol()))
                                    .when(i + 1 == n, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))
                                    .child(nom)
                                    .on_click(cx.listener(move |f, _, _, cx| {
                                        f.va(l.clone());
                                        cx.stop_propagation();
                                        cx.notify();
                                    })),
                            )
                    }),
            )
            // Le vide à droite du chemin sert à le saisir.
            .on_click(cx.listener(|f, _, window, cx| f.edite(Mode::Adresse, window, cx)))
            .into_any_element()
    }

    fn entete(&self, window: &Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let controle = |id: &'static str, glyphe, nom: &'static str, zone, rouge: bool| {
            div()
                .id(id)
                .aria_label(nom)
                .w(px(46.0))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .child(theme::glyphe(glyphe).text_size(px(10.0)))
                .hover(move |s| {
                    s.bg(if rouge {
                        gpui::rgb(0xc4_2b_1c)
                    } else {
                        theme::survol()
                    })
                })
                .window_control_area(zone)
        };
        let plein = window.is_maximized();
        div()
            .h(px(48.0))
            .flex_none()
            .flex()
            .items_center()
            .child(
                theme::gras(div())
                    .w(px(204.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .pl_4()
                    .window_control_area(WindowControlArea::Drag)
                    .child("Outreverre"),
            )
            .child(Self::bouton(
                "precedent",
                "\u{e72b}",
                "Précédent",
                self.lieux.a_un_precedent(),
                cx,
                Self::recule,
            ))
            .child(Self::bouton(
                "suivant",
                "\u{e72a}",
                "Suivant",
                self.lieux.a_un_suivant(),
                cx,
                Self::avance,
            ))
            .child(Self::bouton(
                "parent",
                "\u{e74a}",
                "Dossier parent",
                *self.lieux.actuel() != Lieu::CePc,
                cx,
                Self::remonte,
            ))
            .child(div().w_2())
            .child(self.chemin(cx))
            .child(
                div()
                    .w(px(60.0))
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(controle(
                "reduire",
                "\u{e921}",
                "Réduire",
                WindowControlArea::Min,
                false,
            ))
            .child(controle(
                "agrandir",
                if plein { "\u{e923}" } else { "\u{e922}" },
                if plein { "Restaurer" } else { "Agrandir" },
                WindowControlArea::Max,
                false,
            ))
            .child(controle(
                "fermer",
                "\u{e8bb}",
                "Fermer",
                WindowControlArea::Close,
                true,
            ))
    }

    fn acces(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let ici = self.lieux.actuel();
        let entrees = [("Ce PC".to_owned(), Lieu::CePc)].into_iter().chain(
            self.personnels
                .iter()
                .map(|(n, p)| (n.clone(), Lieu::Dossier(p.clone()))),
        );
        div()
            .id("acces")
            .w(px(204.0))
            .flex_none()
            .px_2()
            .overflow_y_scroll()
            .children(entrees.enumerate().map(|(i, (nom, l))| {
                let actuel = l == *ici;
                div()
                    .id(("acces", i))
                    .h(px(36.0))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded(px(10.0))
                    .when(actuel, |d| {
                        d.bg(gpui::rgba(0xff_ff_ff_1f))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                    })
                    .when(!actuel, |d| d.hover(|s| s.bg(theme::survol())))
                    .child(theme::dossier())
                    .child(div().truncate().child(nom))
                    .on_click(cx.listener(move |f, _, window, cx| {
                        f.va(l.clone());
                        window.focus(&f.focus, cx);
                        cx.notify();
                    }))
            }))
    }

    fn colonnes(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let colonne = |id: &'static str, nom: &'static str, cle: Cle| {
            let fleche = (self.tri.cle == cle).then_some(match self.tri.sens {
                Sens::Croissant => "\u{e70e}",
                Sens::Decroissant => "\u{e70d}",
            });
            div()
                .id(id)
                .h_full()
                .px_2()
                .flex()
                .items_center()
                .gap_2()
                .rounded(px(6.0))
                .hover(|s| s.bg(theme::survol()))
                .child(nom)
                .children(fleche.map(|f| theme::glyphe(f).text_size(px(8.0))))
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.trie_par(cle);
                    cx.notify();
                }))
        };
        let ce_pc = *self.lieux.actuel() == Lieu::CePc;
        div()
            .h(px(28.0))
            .flex_none()
            .flex()
            .pl_1()
            .pr_4()
            .text_size(px(12.0))
            .text_color(theme::doux())
            .child(colonne("nom", "Nom", Cle::Nom).flex_1())
            .when(!ce_pc, |d| {
                d.child(colonne("modifie", "Modifié le", Cle::Modifie).w(px(150.0)))
                    .child(colonne("type", "Type", Cle::Type).w(px(130.0)))
            })
            .child(
                colonne("taille", "Taille", Cle::Taille)
                    .w(px(100.0))
                    .justify_end(),
            )
    }

    fn lignes(
        &mut self,
        rangs: Range<usize>,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Vec<Stateful<Div>> {
        let ce_pc = *self.lieux.actuel() == Lieu::CePc;
        rangs
            .filter_map(|r| Some((r, self.vue.liste.id(r)?, self.vue.liste.entree(r)?.clone())))
            .map(|(r, id, e)| self.ligne(r, id, &e, ce_pc, cx))
            .collect()
    }

    fn ligne(
        &self,
        rang: usize,
        id: u32,
        e: &Entree,
        ce_pc: bool,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let choisi = self.selection.contient(id);
        let actif = self.selection.actif() == Some(id);
        let cellule = |l: f32, t: String| {
            div()
                .w(px(l))
                .flex_none()
                .px_2()
                .truncate()
                .text_color(theme::doux())
                .child(t)
        };
        let nature = match e.extension() {
            _ if e.est_dossier() => "Dossier".to_owned(),
            "" => "Fichier".to_owned(),
            x => format!("Fichier {}", x.to_uppercase()),
        };
        let taille = if e.est_dossier() && !ce_pc || ce_pc && e.taille == 0 {
            String::new()
        } else {
            taille_lisible(e.taille)
        };
        div()
            .id(("ligne", id))
            .aria_selected(choisi)
            .h(px(LIGNE))
            .w_full()
            .pl_1()
            .pr_4()
            .flex()
            .items_center()
            .rounded(px(8.0))
            .border_1()
            .border_color(if actif {
                gpui::rgba(0x7a_a5_ff_80)
            } else {
                gpui::rgba(0)
            })
            .when(choisi, |d| d.bg(theme::choisi()))
            .when(!choisi, |d| d.hover(|s| s.bg(theme::survol())))
            .when(e.est_cache(), |d| d.opacity(0.6))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(if e.est_dossier() {
                        theme::dossier()
                    } else {
                        theme::feuille(e.extension())
                    })
                    .child(div().flex_1().min_w_0().truncate().child(e.nom.to_string())),
            )
            .when(!ce_pc, |d| {
                d.child(cellule(150.0, date_courte(e.modifie)))
                    .child(cellule(130.0, nature))
            })
            .child(cellule(100.0, taille).text_right())
            // À l'appui, comme Windows : attendre le relâchement paraît lent.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |f, e: &MouseDownEvent, window, cx| {
                    let l = &f.vue.liste;
                    // Une rafale a pu déplacer la ligne depuis son dessin.
                    let Some(rang) = l.rang(id) else { return };
                    match (e.modifiers.shift, e.modifiers.control) {
                        (true, _) => f.selection.etend(l, rang),
                        (_, true) => f.selection.bascule(l, rang),
                        _ => f.selection.seul(l, rang),
                    }
                    window.focus(&f.focus, cx);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |f, e: &ClickEvent, _, cx| {
                if e.click_count() == 2 {
                    let rang = f.vue.liste.rang(id).unwrap_or(rang);
                    f.ouvre_rang(rang);
                    cx.notify();
                }
            }))
    }

    /// Hauteur de la vue, place et hauteur du curseur. Rien si tout tient.
    fn curseur(&self) -> Option<(Pixels, Pixels, Pixels)> {
        let etat = self.defilement.0.borrow();
        let vue = etat.base_handle.bounds().size.height;
        let total = px(LIGNE) * self.vue.liste.len() as f32;
        if vue <= px(0.0) || total <= vue {
            return None;
        }
        let haut = (vue * (vue / total)).max(px(36.0));
        let part = (-etat.base_handle.offset().y / (total - vue)).clamp(0.0, 1.0);
        Some((vue, (vue - haut) * part, haut))
    }

    fn defile_vers(&mut self, y: Pixels) {
        let Some((vue, _, haut)) = self.curseur() else {
            return;
        };
        let total = px(LIGNE) * self.vue.liste.len() as f32;
        let part = (y / (vue - haut)).clamp(0.0, 1.0);
        let etat = self.defilement.0.borrow();
        let x = etat.base_handle.offset().x;
        etat.base_handle.set_offset(point(x, -(total - vue) * part));
    }

    fn ascenseur(&self, cx: &mut Context<'_, Self>) -> Option<impl IntoElement + use<>> {
        let (_, place, haut) = self.curseur()?;
        Some(
            div()
                .absolute()
                .top_0()
                .right_0()
                .w(px(14.0))
                .h_full()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |f, e: &MouseDownEvent, _, cx| {
                        let sommet = f.defilement.0.borrow().base_handle.bounds().top();
                        let y = e.position.y - sommet;
                        // Sur le curseur on le prend, ailleurs il vient sous la souris.
                        let prise = if (place..place + haut).contains(&y) {
                            y - place
                        } else {
                            haut / 2.0
                        };
                        f.tire = Some(prise);
                        f.defile_vers(y - prise);
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .absolute()
                        .top(place)
                        .right(px(4.0))
                        .w(px(5.0))
                        .h(haut)
                        .rounded(px(2.5))
                        .bg(gpui::rgba(if self.tire.is_some() {
                            0xff_ff_ff_80
                        } else {
                            0xff_ff_ff_3a
                        })),
                ),
        )
    }

    fn pied(&self) -> impl IntoElement {
        let l = &self.vue.liste;
        let compte = |n: usize| {
            format!(
                "{} élément{}",
                milliers(n as u64),
                if n > 1 { "s" } else { "" }
            )
        };
        let mut texte = if self.filtre.is_empty() {
            compte(l.len())
        } else {
            format!(
                "{} sur {}",
                milliers(l.len() as u64),
                milliers(l.total as u64)
            )
        };
        if !self.selection.is_empty() {
            let n = self.selection.len();
            texte = format!(
                "{texte}, {} sélectionné{}",
                milliers(n as u64),
                if n > 1 { "s" } else { "" }
            );
        }
        match self.vue.etat {
            Etat::EnCours => texte.push_str(", lecture en cours"),
            Etat::NonSuivi => texte.push_str(", F5 pour actualiser"),
            _ => {}
        }
        div()
            .h(px(30.0))
            .flex_none()
            .px_3()
            .flex()
            .items_center()
            .gap_4()
            .text_size(px(12.0))
            .text_color(theme::doux())
            .child(texte)
            .children(
                self.message
                    .clone()
                    .map(|m| div().truncate().text_color(theme::alerte()).child(m)),
            )
    }

    fn vide(&self) -> Option<Div> {
        let texte = match &self.vue.etat {
            Etat::Erreur(m) => m.clone(),
            Etat::EnCours => return None,
            _ if !self.vue.liste.is_empty() => return None,
            _ if !self.filtre.is_empty() => "Aucun nom ne correspond".into(),
            _ if self.vue.liste.total > 0 => {
                "Seulement des éléments cachés. Ctrl+H les montre".into()
            }
            _ => "Ce dossier est vide".into(),
        };
        Some(
            div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme::doux())
                .child(texte),
        )
    }
}

impl Render for Fenetre {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let nom = self.lieux.actuel().nom();
        window.set_window_title(&nom);
        let filtre = (self.mode == Mode::Filtre || !self.filtre.is_empty()).then(|| {
            div()
                .w(px(220.0))
                .px_3()
                .py(px(4.0))
                .rounded(px(8.0))
                .bg(gpui::rgba(0xff_ff_ff_14))
                .child(if self.mode == Mode::Filtre {
                    self.saisie.clone().into_any_element()
                } else {
                    div()
                        .truncate()
                        .child(self.filtre.clone())
                        .into_any_element()
                })
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::fond())
            .font_family(theme::TEXTE)
            .text_size(px(13.0))
            .text_color(theme::clair())
            .on_key_down(cx.listener(Self::touche_generale))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|f, _, _, cx| {
                    f.recule();
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|f, _, _, cx| {
                    f.avance();
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|f, e: &MouseMoveEvent, _, cx| {
                let Some(prise) = f.tire else { return };
                if e.pressed_button == Some(MouseButton::Left) {
                    let sommet = f.defilement.0.borrow().base_handle.bounds().top();
                    f.defile_vers(e.position.y - sommet - prise);
                } else {
                    f.tire = None;
                }
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|f, _, _, cx| {
                    if f.tire.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .child(self.entete(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .pb_2()
                    .pr_2()
                    .child(self.acces(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .rounded(px(14.0))
                            .bg(theme::contenu())
                            .px_2()
                            .child(
                                div()
                                    .h(px(56.0))
                                    .flex_none()
                                    .px_3()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        theme::gras(div())
                                            .font_family(theme::TITRE)
                                            .text_size(px(24.0))
                                            .truncate()
                                            .child(nom),
                                    )
                                    .children(filtre),
                            )
                            .child(self.colonnes(cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .relative()
                                    .track_focus(&self.focus)
                                    .on_key_down(cx.listener(Self::touche_liste))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|f, _, window, cx| {
                                            // Clic dans le vide.
                                            f.selection.vide();
                                            window.focus(&f.focus, cx);
                                            cx.notify();
                                        }),
                                    )
                                    .child(
                                        uniform_list(
                                            "liste",
                                            self.vue.liste.len(),
                                            cx.processor(Self::lignes),
                                        )
                                        .track_scroll(&self.defilement)
                                        .size_full(),
                                    )
                                    .children(self.vide())
                                    .children(self.ascenseur(cx)),
                            )
                            .child(self.pied()),
                    ),
            )
    }
}

fn milliers(n: u64) -> String {
    let s = n.to_string();
    let mut r = String::with_capacity(s.len() + 4);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            r.push('\u{202f}');
        }
        r.push(c);
    }
    r
}

/// Taille avec trois chiffres utiles, en multiples de 1024 comme l'Explorateur.
fn taille_lisible(octets: u64) -> String {
    if octets < 1024 {
        return format!("{octets} octet{}", if octets > 1 { "s" } else { "" });
    }
    let mut v = octets as f64 / 1024.0;
    let mut unite = "Ko";
    for u in ["Mo", "Go", "To", "Po"] {
        // 999,5 s'arrondirait à 1000 : on change d'unité avant.
        if v < 999.5 {
            break;
        }
        v /= 1024.0;
        unite = u;
    }
    let decimales = if v < 9.995 {
        2
    } else if v < 99.95 {
        1
    } else {
        0
    };
    format!("{v:.decimales$} {unite}").replace('.', ",")
}

/// Les listes passent d'un fil à l'autre.
const _: fn() = || {
    fn envoyable<T: Send + Sync>() {}
    envoyable::<Liste>();
};

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    #[test]
    fn nombres_lisibles() {
        assert_eq!(milliers(999), "999");
        assert_eq!(milliers(1_234_567), "1\u{202f}234\u{202f}567");
        assert_eq!(taille_lisible(1), "1 octet");
        assert_eq!(taille_lisible(1536), "1,50 Ko");
        assert_eq!(taille_lisible(1023 * 1024), "1,00 Mo");
        assert_eq!(taille_lisible(500 * 1024 * 1024 * 1024), "500 Go");
    }

    /// Dossier temporaire à nous, retiré à la fin.
    struct Banc(PathBuf);

    impl Banc {
        fn new(nom: &str) -> Self {
            let p = std::env::temp_dir().join(format!("outreverre-f-{nom}-{}", std::process::id()));
            std::fs::create_dir_all(p.join("Beta")).unwrap();
            for n in [
                "alpha.txt",
                "bravo.txt",
                "Charlie.txt",
                "delta 2.txt",
                "delta 10.txt",
            ] {
                std::fs::write(p.join(n), n).unwrap();
            }
            std::fs::write(p.join("Beta").join("dedans.txt"), "x").unwrap();
            Self(p)
        }
    }

    impl Drop for Banc {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn attend(
        f: &Entity<Fenetre>,
        cx: &mut VisualTestContext,
        quoi: &str,
        test: impl Fn(&Fenetre) -> bool,
    ) {
        let fin = Instant::now() + Duration::from_secs(10);
        loop {
            cx.run_until_parked();
            if f.read_with(cx, |f, _| test(f)) {
                return;
            }
            assert!(Instant::now() < fin, "attendu : {quoi}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn actif(f: &Fenetre) -> Option<String> {
        let e = f.vue.liste.entree(f.rang_actif()?)?;
        Some(e.nom.to_string())
    }

    fn pret(f: &Fenetre, p: &std::path::Path) -> bool {
        *f.lieux.actuel() == Lieu::Dossier(p.to_owned()) && f.vue.etat == Etat::Pret
    }

    #[gpui::test]
    fn parcours_complet_au_clavier(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let b = Banc::new("clavier");
        let depart = b.0.display().to_string();
        let (f, cx) = cx.add_window_view(|w, cx| Fenetre::new(Some(depart), w, cx));
        attend(&f, cx, "dossier lu", |f| {
            pret(f, &b.0) && f.vue.liste.len() == 6
        });

        // Le dossier d'abord, puis les fichiers dans l'ordre naturel.
        cx.simulate_keystrokes("down");
        attend(&f, cx, "premier élément", |f| {
            actif(f).as_deref() == Some("Beta")
        });
        cx.simulate_keystrokes("end");
        attend(&f, cx, "dernier", |f| {
            actif(f).as_deref() == Some("delta 10.txt")
        });
        cx.simulate_keystrokes("shift-up shift-up");
        attend(&f, cx, "trois choisis", |f| f.selection.len() == 3);
        cx.simulate_keystrokes("ctrl-a");
        attend(&f, cx, "tout choisi", |f| f.selection.len() == 6);

        // Entrer dans un dossier, en ressortir : on retrouve sa place.
        cx.simulate_keystrokes("home enter");
        attend(&f, cx, "entré", |f| pret(f, &b.0.join("Beta")));
        cx.simulate_keystrokes("alt-up");
        attend(&f, cx, "remonté", |f| {
            pret(f, &b.0) && actif(f).as_deref() == Some("Beta")
        });
        cx.simulate_keystrokes("alt-left");
        attend(&f, cx, "précédent", |f| pret(f, &b.0.join("Beta")));
        cx.simulate_keystrokes("alt-right");
        attend(&f, cx, "suivant", |f| pret(f, &b.0));

        // Changer de vue ne perd pas la sélection.
        cx.simulate_keystrokes("end");
        f.update(cx, |f, _| f.trie_par(Cle::Taille));
        attend(&f, cx, "tri par taille", |f| {
            f.vue
                .liste
                .entree(1)
                .is_some_and(|e| &*e.nom == "alpha.txt")
                && actif(f).as_deref() == Some("delta 10.txt")
        });

        // Filtrer, puis revenir.
        cx.simulate_keystrokes("ctrl-f");
        cx.simulate_input("DELTA");
        attend(&f, cx, "filtré", |f| f.vue.liste.len() == 2);
        cx.simulate_keystrokes("escape");
        attend(&f, cx, "filtre levé", |f| {
            f.vue.liste.len() == 6 && f.mode == Mode::Liste
        });

        // Saisir une adresse relative, puis une fausse.
        cx.simulate_keystrokes("ctrl-l");
        cx.simulate_input("Beta");
        cx.simulate_keystrokes("enter");
        attend(&f, cx, "adresse", |f| pret(f, &b.0.join("Beta")));
        cx.simulate_keystrokes("ctrl-l");
        cx.simulate_input("n'existe pas");
        cx.simulate_keystrokes("enter");
        attend(&f, cx, "message", |f| {
            f.message.is_some() && pret(f, &b.0.join("Beta"))
        });
    }

    #[gpui::test]
    fn frappe_et_suivi(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let b = Banc::new("frappe");
        let depart = b.0.display().to_string();
        let (f, cx) = cx.add_window_view(|w, cx| Fenetre::new(Some(depart), w, cx));
        attend(&f, cx, "dossier lu", |f| {
            pret(f, &b.0) && f.vue.liste.len() == 6
        });
        let touche = |f: &Entity<Fenetre>, cx: &mut VisualTestContext, c: &str| {
            let e = KeyDownEvent {
                keystroke: gpui::Keystroke {
                    key: c.into(),
                    key_char: Some(c.into()),
                    ..Default::default()
                },
                is_held: false,
                prefer_character_input: false,
            };
            f.update_in(cx, |f, w, cx| f.touche_liste(&e, w, cx));
        };
        touche(&f, cx, "b");
        attend(&f, cx, "b", |f| actif(f).as_deref() == Some("Beta"));
        touche(&f, cx, "b");
        attend(&f, cx, "b encore", |f| {
            actif(f).as_deref() == Some("bravo.txt")
        });

        // Un fichier renommé ailleurs reste choisi, sous son nouveau nom.
        std::fs::rename(b.0.join("bravo.txt"), b.0.join("zoulou.txt")).unwrap();
        attend(&f, cx, "renommé", |f| {
            actif(f).as_deref() == Some("zoulou.txt")
        });
        assert_eq!(f.read_with(cx, |f, _| f.selection.len()), 1);
    }
}
