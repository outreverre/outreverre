//! Le menu du clic droit : nos propres gestes. Les extensions de Windows n'y sont pas encore.

use gpui::{
    AnyElement, ClipboardItem, Context, InteractiveElement as _, IntoElement as _, KeyDownEvent,
    MouseButton, MouseDownEvent, ParentElement as _, Pixels, Point, ScrollStrategy,
    StatefulInteractiveElement as _, Styled as _, Window, anchored, deferred, div, point,
    prelude::FluentBuilder as _, px,
};
use outreverre_shell::operation::Origine;

use super::{Cible, Fenetre, Lieu, theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Choix {
    Ouvre,
    OuvreACote,
    OuvreAvec,
    Coupe,
    Copie,
    Colle,
    CopieLeChemin,
    Renomme,
    Jette,
    NouveauDossier,
    Annule,
    Retablit,
    ToutChoisir,
    Groupe,
    Relit,
}

impl Choix {
    /// Glyphe, nom, raccourci.
    fn dit(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Ouvre => ("\u{e8e5}", "Ouvrir", "Entrée"),
            Self::OuvreACote => ("\u{e710}", "Ouvrir dans un nouvel onglet", ""),
            Self::OuvreAvec => ("\u{e7ac}", "Ouvrir avec…", "Ctrl+Maj+O"),
            Self::Coupe => ("\u{e8c6}", "Couper", "Ctrl+X"),
            Self::Copie => ("\u{e8c8}", "Copier", "Ctrl+C"),
            Self::Colle => ("\u{e77f}", "Coller", "Ctrl+V"),
            Self::CopieLeChemin => ("\u{e71b}", "Copier le chemin", ""),
            Self::Renomme => ("\u{e8ac}", "Renommer", "F2"),
            Self::Jette => ("\u{e74d}", "Mettre à la Corbeille", "Suppr"),
            Self::NouveauDossier => ("\u{e8f4}", "Nouveau dossier", "Ctrl+Maj+N"),
            Self::Annule => ("\u{e7a7}", "Annuler", "Ctrl+Z"),
            Self::Retablit => ("\u{e7a6}", "Rétablir", "Ctrl+Y"),
            Self::ToutChoisir => ("\u{e8b3}", "Tout sélectionner", "Ctrl+A"),
            Self::Groupe => ("\u{f168}", "Grouper", "Ctrl+G"),
            Self::Relit => ("\u{e72c}", "Actualiser", "F5"),
        }
    }
}

pub(super) struct Menu {
    ou: Point<Pixels>,
    /// Chaque groupe est séparé du suivant par un filet.
    groupes: Vec<Vec<Choix>>,
    vise: Option<usize>,
}

impl Menu {
    pub(super) fn choix(&self) -> Vec<Choix> {
        self.groupes.concat()
    }
}

impl Fenetre {
    /// Clic droit sur un élément : il rejoint la sélection, ou la remplace s'il n'en est pas.
    pub(super) fn menu_sur(
        &mut self,
        id: u32,
        ou: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.quitte_le_nom(cx);
        let l = &self.o.vue.liste;
        if let Some(r) = l.rang(id).filter(|_| !self.o.selection.contient(id)) {
            self.o.selection.seul(l, r);
        }
        self.ouvre_le_menu(ou, window, cx);
    }

    /// Clic droit dans le vide : ce qui concerne le dossier.
    pub(super) fn menu_du_vide(
        &mut self,
        e: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.quitte_le_nom(cx);
        self.o.selection.vide();
        self.ouvre_le_menu(e.position, window, cx);
    }

    /// Au clavier, le menu s'ouvre sous l'élément actif.
    fn menu_au_clavier(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let rang = self.o.rang_actif().filter(|_| !self.o.selection.is_empty());
        if let Some(r) = rang {
            self.o.defile_a(r, ScrollStrategy::Nearest);
        }
        let etat = self.o.defilement.0.borrow();
        let (b, y) = (etat.base_handle.bounds(), etat.base_handle.offset().y);
        drop(etat);
        let bas = rang.map_or(px(0.0), |r| {
            px(self.o.hauteur()) * (self.o.plan.ligne(r) + 1) as f32 + y
        });
        // Le défilement ne se voit qu'au prochain dessin : le menu reste au moins dans la liste.
        let bas = bas.clamp(px(0.0), b.size.height.max(px(0.0)));
        self.ouvre_le_menu(point(b.left() + px(40.0), b.top() + bas), window, cx);
        if let Some(m) = &mut self.menu {
            m.vise = Some(0);
        }
    }

    fn ouvre_le_menu(
        &mut self,
        ou: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let groupes = if self.o.selection.is_empty() {
            self.choix_du_vide()
        } else {
            self.choix_de_la_selection()
        };
        self.menu = Some(Menu {
            ou,
            groupes,
            vise: None,
        });
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn choix_du_vide(&self) -> Vec<Vec<Choix>> {
        let mut v = Vec::new();
        if matches!(self.o.lieux.actuel(), Lieu::Dossier(_)) {
            v.push(vec![Choix::NouveauDossier, Choix::Colle]);
        }
        let h = [
            (Origine::Annulation, Choix::Annule),
            (Origine::Retablissement, Choix::Retablit),
        ];
        let h: Vec<_> = h
            .into_iter()
            .filter(|(o, _)| self.peut_defaire(*o))
            .map(|(_, c)| c)
            .collect();
        if !h.is_empty() {
            v.push(h);
        }
        v.push(vec![Choix::ToutChoisir, Choix::Groupe, Choix::Relit]);
        v
    }

    fn choix_de_la_selection(&self) -> Vec<Vec<Choix>> {
        let seul = self.un_seul();
        let mut v = Vec::new();
        match seul.and_then(|r| self.cible(r)) {
            Some(Cible::Lieu(_)) => v.push(vec![Choix::Ouvre, Choix::OuvreACote]),
            Some(Cible::Fichier(_)) => v.push(vec![Choix::Ouvre, Choix::OuvreAvec]),
            Some(Cible::Element(_)) => v.push(vec![Choix::Ouvre]),
            None => {}
        }
        // Un téléphone ou une archive ne se modifient pas d'ici.
        if self.selection_sur_disque() {
            v.push(vec![Choix::Coupe, Choix::Copie, Choix::CopieLeChemin]);
            let mut fin = vec![Choix::Jette];
            if seul.is_some() {
                fin.insert(0, Choix::Renomme);
            }
            v.push(fin);
        }
        v
    }

    /// Rang de l'élément choisi, s'il est seul.
    fn un_seul(&self) -> Option<usize> {
        if self.o.selection.len() != 1 {
            return None;
        }
        let l = &self.o.vue.liste;
        (0..l.len()).find(|&r| l.id(r).is_some_and(|id| self.o.selection.contient(id)))
    }

    pub(super) fn fait(&mut self, c: Choix, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.menu = None;
        window.focus(&self.focus, cx);
        cx.notify();
        // Ctrl et clic laisse l'élément actif hors de la sélection : le menu suit la sélection.
        let seul = self.un_seul();
        if let Some(r) = seul {
            self.o.selection.seul(&self.o.vue.liste, r);
        }
        match c {
            Choix::Ouvre => {
                if let Some(r) = seul {
                    self.ouvre_rang(r);
                }
            }
            Choix::OuvreACote => {
                if let Some(Cible::Lieu(l)) = seul.and_then(|r| self.cible(r)) {
                    self.ouvre_a_cote(l);
                }
            }
            Choix::OuvreAvec => self.ouvre_avec(),
            Choix::Coupe => self.copie(true),
            Choix::Copie => self.copie(false),
            Choix::Colle => self.colle(),
            Choix::CopieLeChemin => {
                let t = self.chemins_en_texte();
                cx.write_to_clipboard(ClipboardItem::new_string(t));
            }
            Choix::Renomme => self.edite_le_nom(window, cx),
            Choix::Jette => self.supprime(false, cx),
            Choix::NouveauDossier => self.cree_un_dossier(cx),
            Choix::Annule => self.defait(Origine::Annulation, cx),
            Choix::Retablit => self.defait(Origine::Retablissement, cx),
            Choix::ToutChoisir => self.o.selection.tout(&self.o.vue.liste),
            Choix::Groupe => self.groupe(),
            Choix::Relit => self.relit(),
        }
    }

    /// Rend vrai si le menu prend cette touche. Ouvert, il les prend toutes.
    pub(super) fn touche_menu(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let k = &e.keystroke;
        let Some(m) = &mut self.menu else {
            let ouvre = k.key == "menu" || k.key == "f10" && k.modifiers.shift;
            if ouvre && !e.is_held {
                self.menu_au_clavier(window, cx);
            }
            return ouvre;
        };
        let choix = m.choix();
        let n = choix.len().max(1);
        match k.key.as_str() {
            "down" => m.vise = Some(m.vise.map_or(0, |i| (i + 1) % n)),
            "up" => m.vise = Some(m.vise.map_or(n - 1, |i| (i + n - 1) % n)),
            "home" => m.vise = Some(0),
            "end" => m.vise = Some(n - 1),
            "enter" | "space" if !e.is_held => {
                if let Some(&c) = m.vise.and_then(|i| choix.get(i)) {
                    self.fait(c, window, cx);
                }
            }
            "escape" | "menu" => self.menu = None,
            _ => {}
        }
        true
    }

    pub(super) fn dessin_du_menu(&self, cx: &mut Context<'_, Self>) -> Option<AnyElement> {
        let m = self.menu.as_ref()?;
        let mut rang = 0;
        let mut corps = div()
            .id("menu")
            .occlude()
            .w(px(280.0))
            .p_1()
            .rounded(px(12.0))
            // Opaque : sur du verre, la liste se lirait au travers.
            .bg(theme::fond())
            .border_1()
            .border_color(theme::trait_fin())
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|f, _, _, cx| {
                f.menu = None;
                cx.notify();
            }));
        for (i, g) in m.groupes.iter().enumerate() {
            corps = corps.when(i > 0, |d| {
                d.child(div().h(px(1.0)).mx_2().my_1().bg(theme::trait_fin()))
            });
            for &c in g {
                let (glyphe, nom, touche) = c.dit();
                corps = corps.child(
                    div()
                        .id(("choix-du-menu", rang))
                        .aria_label(nom)
                        .h(px(32.0))
                        .px_3()
                        .flex()
                        .items_center()
                        .gap_3()
                        .rounded(px(8.0))
                        .when(m.vise == Some(rang), |d| d.bg(theme::choisi()))
                        .hover(|s| s.bg(theme::choisi()))
                        .child(theme::glyphe(glyphe).w(px(16.0)).text_size(px(14.0)))
                        .child(div().flex_1().min_w_0().truncate().child(nom))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(11.0))
                                .text_color(theme::doux())
                                .child(touche),
                        )
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |f, _, window, cx| f.fait(c, window, cx))),
                );
                rang += 1;
            }
        }
        let pose = anchored()
            .position(m.ou)
            .snap_to_window_with_margin(px(8.0))
            .child(corps);
        Some(deferred(pose).with_priority(1).into_any_element())
    }
}
