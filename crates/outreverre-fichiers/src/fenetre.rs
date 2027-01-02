//! La fenêtre de fichiers. Elle ne touche ni disque ni COM : tout passe par des fils à part.

pub(crate) mod ecriture;
mod menu;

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
    MouseButton, MouseDownEvent, MouseMoveEvent, NavigationDirection, ObjectFit, Pixels,
    ScrollHandle, ScrollStrategy, Stateful, Subscription, TitlebarOptions, Window, WindowBounds,
    WindowControlArea, WindowOptions, div, img, point, prelude::*, px, size, uniform_list,
};
use outreverre_core::{Adresse, Cle, Entree, Groupe, Ligne, Propriete, Sens, Tri};
use outreverre_shell::{
    Etat, Lieu, hote,
    lieux::{self, Cible},
    texte::date_courte,
};

use crate::{
    colonnes::{self, Genre, Proprietes},
    icones::{self, Icones},
    memoire::Memoire,
    onglet::{
        Acces, Affichage, Nouvelle, Onglet, Poste, Souvenir, acces, ailleurs, lit_les_disques,
        veille_sur_ce_pc,
    },
    saisie::{Geste, Saisie},
    theme,
    types::Types,
    verre::Verre,
};
use ecriture::{Ecriture, Traine};

/// Au-delà, une nouvelle lettre commence une nouvelle recherche.
const FRAPPE: Duration = Duration::from_millis(1000);
/// La page de Windows où la découverte du réseau s'allume.
const PARTAGE: &str = "ms-settings:network-advancedsettings";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Liste,
    Adresse,
    Filtre,
    /// Le nom de cet élément.
    Nom(u32),
}

/// Ce qu'une fenêtre montre en s'ouvrant.
pub(crate) enum Depart {
    /// Un texte à comprendre comme une adresse. Rien : Ce PC.
    Adresse(Option<String>),
    /// Les onglets de la dernière fois, et le fichier où retenir la suite.
    Onglets(Vec<Souvenir>, usize, PathBuf),
}

struct Fenetre {
    /// L'onglet regardé. Sa place dans `rangs` est vide.
    o: Onglet,
    rangs: Vec<Option<Onglet>>,
    courant: usize,
    fermes: Vec<Souvenir>,
    numeros: u64,
    memoire: Option<Memoire>,
    poste: Poste,
    acces: Vec<Acces>,
    mode: Mode,
    saisie: Entity<Saisie>,
    focus: FocusHandle,
    /// Écart entre la souris et le haut du curseur de défilement, pendant qu'on le tire.
    tire: Option<Pixels>,
    defilement_onglets: ScrollHandle,
    verre: Verre,
    /// Verre choisi à l'instant, dit au pied de la fenêtre.
    annonce: Option<&'static str>,
    icones: Icones,
    proprietes: Proprietes,
    types: Types,
    /// Colonnes ajoutées aux détails, si la fenêtre est assez large.
    extra: Genre,
    ecriture: Ecriture,
    menu: Option<menu::Menu>,
    envoi: Sender<Nouvelle>,
    _abonnements: Vec<Subscription>,
}

/// Ouvre une fenêtre.
pub(crate) fn ouvre(depart: Depart, focus: bool, cx: &mut App) {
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

impl Fenetre {
    fn new(depart: Depart, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let (envoi, reception) = async_channel::unbounded();
        let saisie = cx.new(Saisie::new);
        let abonnement = cx.subscribe_in(&saisie, window, Self::saisi);
        // Le verre reste calé sur l'écran quand la fenêtre glisse dessus.
        let bouge = cx.observe_window_bounds(window, |f: &mut Self, window, cx| {
            f.verre.suit(window, &f.envoi);
            if f.verre.present() && !f.verre.en_direct() {
                cx.notify();
            }
        });
        // Pas de surveillance : un fond ou un réglage changé se voit au retour sur la fenêtre.
        let active = cx.observe_window_activation(window, |f: &mut Self, window, _| {
            if window.is_window_active() {
                f.verre.verifie(window, &f.envoi);
                f.verifie_la_coupe();
            } else {
                f.menu = None;
            }
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.spawn_in(window, async move |f, cx| {
            Self::ecoute(reception, &f, cx).await;
        })
        .detach();
        ailleurs(&envoi, || Some(acces()));
        let (mut souvenirs, courant, memoire) = match depart {
            Depart::Adresse(a) => {
                if let Some(a) = a {
                    // La première ouverture porte le numéro 1.
                    ailleurs(&envoi, move || {
                        Some(Nouvelle::Cible(
                            1,
                            lieux::comprend(&a, &Lieu::CePc, &hote::programme()),
                        ))
                    });
                }
                (Vec::new(), 0, None)
            }
            Depart::Onglets(s, c, f) => (s, c, Some(Memoire::new(f))),
        };
        if souvenirs.is_empty() {
            souvenirs.push(Souvenir::simple(Lieu::CePc));
        }
        let mut rangs: Vec<_> = souvenirs
            .into_iter()
            .map(|s| Some(Onglet::new(s, false)))
            .collect();
        let courant = courant.min(rangs.len() - 1);
        let o = rangs
            .get_mut(courant)
            .and_then(Option::take)
            .unwrap_or_else(|| Onglet::new(Souvenir::simple(Lieu::CePc), false));
        let mut f = Self {
            o,
            rangs,
            courant,
            fermes: Vec::new(),
            numeros: 0,
            memoire,
            poste: Poste::default(),
            acces: Vec::new(),
            mode: Mode::Liste,
            saisie,
            focus,
            tire: None,
            defilement_onglets: ScrollHandle::new(),
            verre: Verre::new(),
            annonce: None,
            icones: icones::icones(envoi.clone()),
            proprietes: colonnes::proprietes(envoi.clone()),
            types: Types::default(),
            extra: Genre::General,
            ecriture: Ecriture::new(),
            menu: None,
            envoi,
            _abonnements: vec![abonnement, bouge, active],
        };
        f.verre.verifie(window, &f.envoi);
        f.cherche_les_coupees();
        f.charge();
        f.defilement_onglets.scroll_to_item(courant);
        f
    }

    async fn ecoute(
        reception: Receiver<Nouvelle>,
        f: &gpui::WeakEntity<Self>,
        cx: &mut gpui::AsyncWindowContext,
    ) {
        while let Ok(n) = reception.recv().await {
            let dit = cx.update(|window, cx| f.update(cx, |f, cx| f.apprend(n, window, cx)));
            if !matches!(dit, Ok(Ok(()))) {
                return;
            }
        }
    }

    fn apprend(&mut self, n: Nouvelle, window: &mut Window, cx: &mut Context<'_, Self>) {
        match n {
            Nouvelle::Vue(o, v) => {
                if o == self.o.ouverture {
                    self.o.recoit(v);
                    self.nomme_le_cree(window, cx);
                    // L'élément qu'on renommait a disparu.
                    if matches!(self.mode, Mode::Nom(id) if self.o.vue.liste.rang(id).is_none()) {
                        self.mode = Mode::Liste;
                        window.focus(&self.focus, cx);
                    }
                } else {
                    // Un onglet caché reste à jour, sans redessiner la fenêtre.
                    if let Some(o) = self.rangs.iter_mut().flatten().find(|x| x.ouverture == o) {
                        o.recoit(v);
                    }
                    return;
                }
            }
            Nouvelle::Icone(c, i) => {
                // Rend aussi leur place dans la mémoire du GPU.
                let poids = icones::poids(&i);
                for i in self.icones.recoit(c, i, poids).into_iter().flatten() {
                    cx.drop_image(i, None);
                }
            }
            Nouvelle::Proprietes(c, v) => {
                self.proprietes.recoit(c, v, 0);
            }
            Nouvelle::Types(v) => self.types.recoit(v),
            Nouvelle::Acces(p) => self.acces = p,
            Nouvelle::Verre(permise, r) => {
                self.verre.permise = permise;
                self.verre.recoit(r, cx);
            }
            Nouvelle::Vitre(n, a) => self.verre.avise(n, a),
            Nouvelle::Ecrit(e) => self.apprend_d_ecrire(e, window, cx),
            Nouvelle::Redessine => {}
            Nouvelle::Disques(d) => {
                self.poste.disques = d;
                self.montre_ce_pc();
            }
            Nouvelle::Appareils(a) => {
                self.poste.appareils = a;
                self.montre_ce_pc();
            }
            Nouvelle::Cible(o, c) if o == self.o.ouverture => match c {
                Ok(Cible::Lieu(l)) => self.va(l),
                Ok(Cible::Fichier(p)) => self.lance(p),
                Ok(Cible::Element(a)) => self.lance_element(a),
                Err(m) => self.o.message = Some(m),
            },
            Nouvelle::Echec(o, m) if o == self.o.ouverture => self.o.message = Some(m),
            Nouvelle::Cible(..) | Nouvelle::Echec(..) => return,
        }
        cx.notify();
    }

    fn montre_ce_pc(&mut self) {
        for o in self.rangs.iter_mut().flatten().chain([&mut self.o]) {
            if o.charge && *o.lieux.actuel() == Lieu::CePc {
                o.montre_ce_pc(&self.poste);
            }
        }
    }

    // Onglets

    fn onglet(&self, i: usize) -> &Onglet {
        self.rangs
            .get(i)
            .and_then(Option::as_ref)
            .unwrap_or(&self.o)
    }

    /// Retient les onglets pour la prochaine fois.
    fn note(&self) {
        if let Some(m) = &self.memoire {
            let v = (0..self.rangs.len()).map(|i| self.onglet(i).souvenir());
            m.note(v.collect(), self.courant);
        }
    }

    fn montre(&mut self, i: usize) {
        let Some(o) = self.rangs.get_mut(i).and_then(Option::take) else {
            return;
        };
        let ancien = std::mem::replace(&mut self.o, o);
        if let Some(place) = self.rangs.get_mut(self.courant) {
            *place = Some(ancien);
        }
        self.arrive(i);
    }

    /// L'onglet `i` vient de passer devant.
    fn arrive(&mut self, i: usize) {
        self.courant = i;
        self.menu = None;
        self.mode = Mode::Liste;
        self.tire = None;
        self.defilement_onglets.scroll_to_item(i);
        if self.o.charge {
            self.note();
        } else {
            self.charge();
        }
    }

    /// Ouvre un onglet juste après l'actuel, devant ou en réserve.
    fn nouvel_onglet(&mut self, s: Souvenir, devant: bool) {
        let i = self.courant + 1;
        self.rangs.insert(i, Some(Onglet::new(s, self.o.caches)));
        if devant {
            self.montre(i);
        } else {
            self.note();
        }
    }

    fn ferme(&mut self, i: usize, window: &mut Window) {
        if self.rangs.len() < 2 {
            return window.remove_window();
        }
        self.fermes.push(self.onglet(i).souvenir());
        if i == self.courant {
            let voisin = if i + 1 < self.rangs.len() {
                i + 1
            } else {
                i - 1
            };
            if let Some(o) = self.rangs.get_mut(voisin).and_then(Option::take) {
                self.o = o;
            }
            self.rangs.remove(i);
            self.arrive(voisin - usize::from(voisin > i));
        } else {
            self.rangs.remove(i);
            self.courant -= usize::from(i < self.courant);
            self.note();
        }
    }

    // Navigation

    fn va(&mut self, l: Lieu) {
        if *self.o.lieux.actuel() == l {
            return self.relit();
        }
        self.o.lieux.va(l);
        self.charge();
    }

    fn charge(&mut self) {
        self.numeros += 1;
        self.menu = None;
        self.mode = Mode::Liste;
        self.o.charge(self.numeros, &self.envoi, &self.poste);
        let montre = |o: &Onglet| o.charge && *o.lieux.actuel() == Lieu::CePc;
        if !(montre(&self.o) || self.rangs.iter().flatten().any(montre)) {
            self.poste.veille = None;
        } else if self.poste.veille.is_none() {
            self.poste.veille = veille_sur_ce_pc(&self.envoi);
        }
        self.note();
    }

    fn remonte(&mut self) {
        let ici = self.o.lieux.actuel();
        let Some(parent) = ici.parent() else { return };
        self.o.attendu = self.nom_dans(ici, &parent);
        self.o.lieux.va(parent);
        self.charge();
    }

    /// Nom sous lequel `ici` apparaît dans la liste de son parent.
    fn nom_dans(&self, ici: &Lieu, parent: &Lieu) -> Option<String> {
        match (ici, parent) {
            (Lieu::Dossier(p), Lieu::CePc) => self
                .poste
                .disques
                .iter()
                .find(|d| d.racine == *p)
                .map(|d| d.nom.clone()),
            _ => Some(ici.nom()),
        }
    }

    fn recule(&mut self) {
        let ici = self.o.lieux.actuel().clone();
        if self.o.lieux.precedent() {
            if ici.parent().as_ref() == Some(self.o.lieux.actuel()) {
                self.o.attendu = self.nom_dans(&ici, self.o.lieux.actuel());
            }
            self.charge();
        }
    }

    fn avance(&mut self) {
        if self.o.lieux.suivant() {
            self.charge();
        }
    }

    fn relit(&mut self) {
        match &self.o.dossier {
            Some(d) => d.relit(),
            None => {
                lit_les_disques(&self.envoi);
                if let Some(v) = &self.poste.veille {
                    v.relit();
                }
            }
        }
    }

    fn est_epingle(&self) -> bool {
        let ici = self.o.lieux.actuel();
        self.acces
            .iter()
            .any(|a| a.epingle && matches!(ici, Lieu::Dossier(p) if *p == a.chemin))
    }

    /// Épingle le dossier montré au volet de gauche et à l'accès rapide de Windows, ou l'en retire.
    fn epingle(&mut self) {
        let Lieu::Dossier(p) = self.o.lieux.actuel().clone() else {
            return;
        };
        self.o.message = None;
        let (o, oui) = (self.o.ouverture, !self.est_epingle());
        ailleurs(&self.envoi, move || {
            Some(match hote::epingle(&hote::programme(), &p, oui) {
                Ok(()) => acces(),
                Err(m) => Nouvelle::Echec(o, m),
            })
        });
    }

    fn lance(&mut self, p: PathBuf) {
        self.o.message = None;
        let o = self.o.ouverture;
        ailleurs(&self.envoi, move || {
            // Une archive s'ouvre ici si Windows l'aurait ouverte dans l'Explorateur.
            match lieux::archive(&p) {
                Some(l) => Some(Nouvelle::Cible(o, Ok(Cible::Lieu(l)))),
                None => lieux::ouvre(&p).err().map(|m| Nouvelle::Echec(o, m)),
            }
        });
    }

    fn lance_element(&mut self, adresse: String) {
        self.o.message = None;
        let o = self.o.ouverture;
        ailleurs(&self.envoi, move || {
            let r = hote::ouvre(&hote::programme(), &adresse);
            r.err().map(|m| Nouvelle::Echec(o, m))
        });
    }

    /// Ce que désigne une ligne : un lieu où aller, ou un fichier à ouvrir.
    fn cible(&self, rang: usize) -> Option<Cible> {
        let e = self.o.vue.liste.entree(rang)?;
        let ici = self.o.lieux.actuel();
        let dossier = e.est_dossier();
        let p = match (&e.adresse, ici) {
            (Some(Adresse::Shell(a)), _) if dossier => {
                return Some(Cible::Lieu(Lieu::virtuel(ici.clone(), &e.nom, a)));
            }
            (Some(Adresse::Shell(a)), _) => return Some(Cible::Element(a.to_string())),
            (None, Lieu::CePc) => {
                let d = self.poste.disques.iter().find(|d| *d.nom == *e.nom)?;
                d.racine.clone()
            }
            _ => chemin(ici, e),
        };
        Some(if dossier {
            Cible::Lieu(Lieu::Dossier(p))
        } else {
            Cible::Fichier(p)
        })
    }

    /// « Ouvrir avec » pour le fichier choisi. Un élément sans chemin n'a que son ouverture.
    fn ouvre_avec(&mut self) {
        let choisi = self.o.rang_actif().and_then(|r| self.cible(r));
        let Some(Cible::Fichier(p)) = choisi else {
            return;
        };
        self.o.message = None;
        let o = self.o.ouverture;
        ailleurs(&self.envoi, move || {
            let r = hote::ouvre_avec(&hote::programme(), &p);
            r.err().map(|m| Nouvelle::Echec(o, m))
        });
    }

    fn ouvre_rang(&mut self, rang: usize) {
        match self.cible(rang) {
            Some(Cible::Lieu(l)) => self.va(l),
            Some(Cible::Fichier(p)) => self.lance(p),
            Some(Cible::Element(a)) => self.lance_element(a),
            None => {}
        }
    }

    /// Ouvre un dossier dans un onglet, sans quitter l'actuel.
    fn ouvre_a_cote(&mut self, l: Lieu) {
        self.nouvel_onglet(
            Souvenir {
                lieu: l,
                ..self.o.souvenir()
            },
            false,
        );
    }

    // Affichage

    /// Change de vue sans toucher à la sélection, et garde l'élément actif visible.
    fn affiche(&mut self, a: Affichage) {
        self.o.affichage = a;
        self.note();
    }

    fn groupe(&mut self) {
        self.o.groupe = !self.o.groupe;
        self.note();
        if let Some(d) = &self.o.dossier {
            d.groupe(self.o.groupe);
        }
    }

    fn trie_par(&mut self, cle: Cle) {
        let sens = match (self.o.tri.cle == cle, self.o.tri.sens) {
            (true, Sens::Croissant) => Sens::Decroissant,
            _ => Sens::Croissant,
        };
        self.o.tri = Tri { cle, sens };
        self.note();
        match &self.o.dossier {
            Some(d) => d.trie(self.o.tri),
            None => self.o.montre_ce_pc(&self.poste),
        }
    }

    fn filtre_par(&mut self, texte: &str) {
        if self.o.filtre != texte {
            self.o.filtre = texte.to_owned();
            match &self.o.dossier {
                Some(d) => d.filtre(self.o.filtre.clone()),
                None => self.o.montre_ce_pc(&self.poste),
            }
        }
    }

    fn edite(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.mode = mode;
        let texte = match (mode, self.o.lieux.actuel()) {
            (Mode::Adresse, l) => l.adresse(),
            (Mode::Filtre, _) => self.o.filtre.clone(),
            _ => String::new(),
        };
        self.saisie.update(cx, |s, cx| {
            let tout = texte.len();
            s.remplit(texte, tout, cx);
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
            // Un nom refusé reste à corriger.
            (Mode::Nom(id), Geste::Valide) if !self.donne_le_nom(id, &texte, cx) => {}
            (mode, fin) => {
                if mode == Mode::Adresse && *fin == Geste::Valide {
                    let ici = self.o.lieux.actuel().clone();
                    let o = self.o.ouverture;
                    ailleurs(&self.envoi, move || {
                        Some(Nouvelle::Cible(
                            o,
                            lieux::comprend(&texte, &ici, &hote::programme()),
                        ))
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

    /// Rangées qui tiennent à l'écran, moins une pour garder un repère.
    fn par_page(&self) -> isize {
        let h = self
            .o
            .defilement
            .0
            .borrow()
            .base_handle
            .bounds()
            .size
            .height;
        ((h / px(self.o.affichage.case().1)) as isize - 1).max(1)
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
                self.o.caches = !self.o.caches;
                if let Some(d) = &self.o.dossier {
                    d.montre_les_caches(self.o.caches);
                }
            }
            ("g", true, false) => self.groupe(),
            ("p", true, false) if m.shift => self.epingle(),
            ("o", true, false) if m.shift => self.ouvre_avec(),
            ("f8", ..) => self.change_de_verre(cx),
            ("n", true, false) if !m.shift => {
                let ici = Some(self.o.lieux.actuel().adresse());
                cx.defer(move |cx| ouvre(Depart::Adresse(ici), true, cx));
            }
            ("w" | "f4", true, false) => self.ferme(self.courant, window),
            ("t", true, false) if m.shift => {
                if let Some(s) = self.fermes.pop() {
                    self.nouvel_onglet(s, true);
                }
            }
            ("t", true, false) => self.nouvel_onglet(self.o.souvenir(), true),
            ("tab", true, false) => {
                let n = self.rangs.len();
                let pas = if m.shift { n - 1 } else { 1 };
                self.montre((self.courant + pas) % n);
            }
            (c, true, false) if m.shift => match chiffre(c) {
                // Les numéros de l'Explorateur.
                Some(1 | 2) => self.affiche(Affichage::Vignettes),
                Some(3 | 4) => self.affiche(Affichage::Icones),
                Some(5) => self.affiche(Affichage::Liste),
                Some(6) => self.affiche(Affichage::Details),
                _ => return,
            },
            (c, true, false) => match chiffre(c) {
                // Ctrl+9 va au dernier, comme dans les navigateurs.
                Some(9) => self.montre(self.rangs.len() - 1),
                Some(n) => self.montre(n - 1),
                None => return,
            },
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
    fn touche_liste(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        // Le champ du nom est dans la liste : ce qu'il laisse passer n'est pas pour elle.
        if matches!(self.mode, Mode::Nom(_)) {
            return;
        }
        if self.touche_menu(e, window, cx) || self.touche_ecriture(e, window, cx) {
            cx.stop_propagation();
            return cx.notify();
        }
        let m = e.keystroke.modifiers;
        if m.alt || m.platform {
            return;
        }
        let dernier = self.o.vue.liste.len().saturating_sub(1);
        let actif = self.o.rang_actif();
        let page = self.par_page();
        let cols = self.o.plan.forme().0;
        let plan = &self.o.plan;
        let depuis = |f: &dyn Fn(usize) -> usize| actif.map_or(0, f).min(dernier);
        let cherche = !self.o.frappe.0.is_empty() && self.frappe_recente();
        let but = match e.keystroke.key.as_str() {
            "down" => depuis(&|r| plan.voisin(r, 1)),
            "up" => depuis(&|r| plan.voisin(r, -1)),
            "right" if cols > 1 => depuis(&|r| r + 1),
            "left" if cols > 1 => depuis(&|r| r.saturating_sub(1)),
            "pagedown" => depuis(&|r| plan.voisin(r, page)),
            "pageup" => depuis(&|r| plan.voisin(r, -page)),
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
                self.o.selection.vide();
                self.o.message = None;
                self.filtre_par("");
                return cx.notify();
            }
            "a" if m.control => {
                self.o.selection.tout(&self.o.vue.liste);
                return cx.notify();
            }
            "space" if !cherche => {
                if let Some(r) = actif {
                    if m.control {
                        self.o.selection.bascule(&self.o.vue.liste, r);
                    } else {
                        self.o.selection.seul(&self.o.vue.liste, r);
                    }
                }
                return cx.notify();
            }
            _ if m.control => return,
            _ => return self.frappe(e, actif, cx),
        };
        let l = &self.o.vue.liste;
        match (m.shift, m.control) {
            (true, _) => self.o.selection.etend(l, but),
            (_, true) => self.o.selection.deplace(l, but),
            _ => self.o.selection.seul(l, but),
        }
        self.o.defile_a(but, ScrollStrategy::Nearest);
        cx.stop_propagation();
        cx.notify();
    }

    fn frappe_recente(&self) -> bool {
        self.o.frappe.1.is_some_and(|t| t.elapsed() < FRAPPE)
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
            self.o.frappe.0.clear();
        }
        self.o.frappe.1 = Some(Instant::now());
        let repete = self.o.frappe.0 == *c;
        if !repete {
            self.o.frappe.0.push_str(c);
        }
        let suivant = repete || self.o.frappe.0 == *c;
        let depuis = actif.map_or(0, |r| if suivant { r + 1 } else { r });
        if let Some(r) = self.o.vue.liste.cherche(&self.o.frappe.0, depuis) {
            self.o.selection.seul(&self.o.vue.liste, r);
            self.o.defile_a(r, ScrollStrategy::Nearest);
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
                .bg(theme::contenu(self.verre.present()))
                .border_1()
                .border_color(theme::lumiere())
                .child(self.saisie.clone())
                .into_any_element();
        }
        let etapes = self.o.lieux.actuel().etapes();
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
                        let depot = l.clone();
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
                            .child(Self::accueille(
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
                                depot,
                                cx,
                            ))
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
                self.o.lieux.a_un_precedent(),
                cx,
                Self::recule,
            ))
            .child(Self::bouton(
                "suivant",
                "\u{e72a}",
                "Suivant",
                self.o.lieux.a_un_suivant(),
                cx,
                Self::avance,
            ))
            .child(Self::bouton(
                "parent",
                "\u{e74a}",
                "Dossier parent",
                *self.o.lieux.actuel() != Lieu::CePc,
                cx,
                Self::remonte,
            ))
            .child(div().w_2())
            .child(self.chemin(cx))
            .child(Self::bouton(
                "nouvel-onglet",
                "\u{e710}",
                "Nouvel onglet",
                true,
                cx,
                |f| {
                    f.nouvel_onglet(f.o.souvenir(), true);
                },
            ))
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
        let ici = self.o.lieux.actuel();
        let fixes = [Lieu::CePc, Lieu::reseau(), Lieu::bibliotheques()].map(|l| (l.nom(), l));
        let entrees = fixes.into_iter().chain(
            self.acces
                .iter()
                .map(|a| (a.nom.clone(), Lieu::Dossier(a.chemin.clone()))),
        );
        div()
            .id("acces")
            .w(px(204.0))
            .flex_none()
            .px_2()
            .overflow_y_scroll()
            .children(entrees.enumerate().map(|(i, (nom, l))| {
                let (actuel, depot) = (l == *ici, l.clone());
                let d = div()
                    .id(("acces", i))
                    .h(px(36.0))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded(px(10.0))
                    .when(actuel, |d| {
                        d.bg(theme::courant())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                    })
                    .when(!actuel, |d| d.hover(|s| s.bg(theme::survol())))
                    .child(theme::dossier(1.0))
                    .child(div().truncate().child(nom))
                    .on_click(cx.listener(move |f, _, window, cx| {
                        f.va(l.clone());
                        window.focus(&f.focus, cx);
                        cx.notify();
                    }));
                Self::accueille(d, depot, cx)
            }))
    }

    fn colonnes(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let colonne = |id: &'static str, nom: &'static str, cle: Cle| {
            let fleche = (self.o.tri.cle == cle).then_some(match self.o.tri.sens {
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
        let ce_pc = *self.o.lieux.actuel() == Lieu::CePc;
        let extra = self.extra.colonnes();
        let ajoutee = |&(nom, l, p): &(&'static str, f32, Propriete)| {
            colonne(nom, nom, Cle::Propriete(p)).w(px(l)).flex_none()
        };
        div()
            .h(px(28.0))
            .flex_none()
            .flex()
            // Un pixel de plus que les lignes : leur bordure.
            .pl(px(5.0))
            .pr(px(17.0))
            .text_size(px(12.0))
            .text_color(theme::doux())
            .child(colonne("nom", "Nom", Cle::Nom).flex_1())
            .when(!ce_pc, |d| {
                d.child(colonne("modifie", "Modifié le", Cle::Modifie).w(px(150.0)))
                    .when(extra.is_empty(), |d| {
                        d.child(colonne("type", "Type", Cle::Type).w(px(180.0)))
                    })
                    .children(extra.iter().map(ajoutee))
            })
            .child(
                colonne("taille", "Taille", Cle::Taille)
                    .w(px(100.0))
                    .justify_end(),
            )
    }

    /// Une ligne en vue détails, une rangée de cases dans les autres.
    fn rangees(
        &mut self,
        rangees: Range<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let ce_pc = *self.o.lieux.actuel() == Lieu::CePc;
        let (colonnes, tranches) = self.o.plan.forme();
        let l = Arc::clone(&self.o.vue.liste);
        let un = |r: usize| Some((l.id(r)?, Arc::clone(l.entree(r)?)));
        let (hauteur, tranche) = (self.o.affichage.case().1, self.o.hauteur());
        // Partagé, pour dessiner sans tenir l'onglet.
        let plan = Arc::clone(&self.o.plan);
        let premiere = rangees.start;
        let v: Vec<_> = rangees
            .map(|n| {
                let (debut, fin, t) = match plan.contenu(n) {
                    Ligne::Titre(g, combien) => return self.titre(g, combien),
                    Ligne::Rangee(debut, fin, t) => (debut, fin, t),
                };
                if self.o.affichage == Affichage::Details {
                    return match un(debut) {
                        Some((id, e)) => self.ligne(id, &e, ce_pc, window, cx).into_any_element(),
                        None => div().into_any_element(),
                    };
                }
                let place = div().w_full().h(px(tranche));
                // Une rangée se dessine d'un bloc, depuis sa première tranche visible.
                if t > 0 && n > premiere {
                    return place.into_any_element();
                }
                let cases = (debut..debut + colonnes).map(|r| {
                    // Une rangée incomplète garde ses places vides, pour des cases égales.
                    let e = un(r).filter(|_| r < fin);
                    div()
                        .flex_1()
                        .min_w_0()
                        .p(px(1.0))
                        .children(e.map(|(id, e)| self.case(id, &e, window, cx)))
                });
                let rangee = div().w_full().h(px(hauteur)).pr_4().flex().children(cases);
                if tranches < 2 {
                    return rangee.into_any_element();
                }
                place
                    .relative()
                    .child(rangee.absolute().left_0().top(px(-tranche * t as f32)))
                    .into_any_element()
            })
            .collect();
        self.icones.demande();
        self.proprietes.demande();
        self.types.demande(&self.envoi);
        v
    }

    /// Titre d'un groupe, et le nombre de ses éléments.
    fn titre(&self, g: &Groupe, combien: usize) -> AnyElement {
        div()
            .w_full()
            .h(px(self.o.hauteur()))
            .pl_3()
            .pr_4()
            .flex()
            .items_center()
            .gap_2()
            .child(theme::gras(div()).child(self.types.titre(g)))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::doux())
                    .child(milliers(combien as u64)),
            )
            .child(div().flex_1().h(px(1.0)).bg(theme::trait_fin()))
            .into_any_element()
    }

    /// Fond, bordure et gestes communs à toutes les vues.
    fn element(&self, id: u32, e: &Entree, cx: &mut Context<'_, Self>) -> Stateful<Div> {
        let choisi = self.o.selection.contient(id);
        let actif = self.o.selection.actif() == Some(id);
        let efface = e.est_cache() || self.ecriture.est_coupe(self.o.lieux.actuel(), e);
        let d = div()
            .id(("element", id))
            .aria_selected(choisi)
            .rounded(px(8.0))
            .border_1()
            .border_color(if actif { theme::actif() } else { gpui::rgba(0) })
            .when(choisi, |d| d.bg(theme::choisi()))
            .when(!choisi, |d| d.hover(|s| s.bg(theme::survol())))
            .when(efface, |d| d.opacity(0.6))
            // À l'appui, comme Windows : attendre le relâchement paraît lent.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |f, e: &MouseDownEvent, window, cx| {
                    f.quitte_le_nom(cx);
                    f.ecriture.appui = None;
                    let l = &f.o.vue.liste;
                    // Une rafale a pu déplacer l'élément depuis son dessin.
                    let Some(rang) = l.rang(id) else { return };
                    match (e.modifiers.shift, e.modifiers.control) {
                        (true, _) => f.o.selection.etend(l, rang),
                        // Il part peut-être avec les autres : on décide au relâchement.
                        _ if f.o.selection.contient(id) => f.ecriture.appui = Some(id),
                        (_, true) => f.o.selection.bascule(l, rang),
                        _ => f.o.selection.seul(l, rang),
                    }
                    window.focus(&f.focus, cx);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |f, e: &MouseDownEvent, window, cx| {
                    f.menu_sur(id, e.position, window, cx);
                    cx.stop_propagation();
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |f, _, _, cx| {
                    let cible = f.o.vue.liste.rang(id).and_then(|r| f.cible(r));
                    if let Some(Cible::Lieu(l)) = cible {
                        f.ouvre_a_cote(l);
                        cx.notify();
                    }
                }),
            )
            .on_click(cx.listener(move |f, e: &ClickEvent, _, cx| {
                let Some(rang) = f.o.vue.liste.rang(id) else {
                    return;
                };
                if f.ecriture.appui.take() == Some(id) {
                    let l = &f.o.vue.liste;
                    if e.modifiers().control {
                        f.o.selection.bascule(l, rang);
                    } else {
                        f.o.selection.seul(l, rang);
                    }
                    cx.notify();
                }
                if e.click_count() == 2 {
                    f.ouvre_rang(rang);
                    cx.notify();
                }
            }));
        self.glissant(d, id, e, cx)
    }

    /// L'image de Windows, ou notre dessin en attendant. Les dossiers gardent le nôtre.
    fn icone(&mut self, e: &Entree, cote: f32, window: &Window) -> Div {
        let k = cote / 20.0;
        let lieu = self.o.lieux.actuel();
        // Un téléphone, une machine du réseau : leur icône dit ce que c'est.
        let carrefour = match lieu {
            Lieu::CePc => true,
            Lieu::Virtuel(v) => v.adresse == lieux::RESEAU,
            Lieu::Dossier(_) => false,
        };
        let appareil = carrefour && matches!(e.adresse, Some(Adresse::Shell(_)));
        if e.est_dossier() && !appareil {
            return theme::dossier(k);
        }
        let grande = cote > 20.0;
        let pixels = (cote * window.scale_factor()).round().clamp(16.0, 512.0) as u16;
        let chemin = chemin(lieu, e);
        match icones::image(&mut self.icones, e, chemin, pixels, grande, appareil) {
            Some(i) => div()
                .size(px(cote))
                .flex_none()
                .child(img(i).size_full().object_fit(ObjectFit::Contain)),
            None => theme::feuille(e.extension(), k),
        }
    }

    /// Le champ où taper le nom de cet élément, si on le renomme.
    fn champ_du_nom(&self, id: u32) -> Option<Div> {
        (self.mode == Mode::Nom(id)).then(|| {
            div()
                .flex_1()
                .min_w_0()
                .px_1()
                .rounded(px(4.0))
                .bg(theme::courant())
                .border_1()
                .border_color(theme::lumiere())
                .child(self.saisie.clone())
        })
    }

    fn case(
        &mut self,
        id: u32,
        e: &Entree,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let cote = self.o.affichage.cote();
        let icone = self.icone(e, cote, window);
        let nom = self.champ_du_nom(id);
        let d = self
            .element(id, e, cx)
            .size_full()
            .px_2()
            .flex()
            .items_center();
        if self.o.affichage == Affichage::Liste {
            return d.gap_3().child(icone).child(
                nom.unwrap_or_else(|| div().flex_1().min_w_0().truncate().child(e.nom.to_string())),
            );
        }
        d.flex_col()
            .pt_2()
            .gap_2()
            .child(
                div()
                    .h(px(cote))
                    .flex_none()
                    .flex()
                    .items_center()
                    .child(icone),
            )
            .child(nom.map_or_else(
                || {
                    div()
                        .w_full()
                        .text_center()
                        .text_size(px(12.0))
                        .line_height(px(15.0))
                        .text_ellipsis()
                        .line_clamp(2)
                        .child(e.nom.to_string())
                },
                |d| d.w_full().flex_none().text_size(px(12.0)),
            ))
    }

    fn ligne(
        &mut self,
        id: u32,
        e: &Entree,
        ce_pc: bool,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let icone = self.icone(e, 20.0, window);
        let valeurs = (!self.extra.colonnes().is_empty())
            .then(|| chemin(self.o.lieux.actuel(), e))
            .and_then(|p| colonnes::valeurs(&mut self.proprietes, self.extra, e, p));
        let extra = self.extra.colonnes();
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
            x => self.types.nom(x),
        };
        let taille = if e.est_dossier() && !ce_pc || ce_pc && e.taille == 0 {
            String::new()
        } else {
            taille_lisible(e.taille)
        };
        self.element(id, e, cx)
            .h(px(self.o.affichage.case().1))
            .w_full()
            .pl_1()
            .pr_4()
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(icone)
                    .child(self.champ_du_nom(id).unwrap_or_else(|| {
                        div().flex_1().min_w_0().truncate().child(e.nom.to_string())
                    })),
            )
            .when(!ce_pc, |d| {
                d.child(cellule(150.0, date_courte(e.modifie)))
                    .when(extra.is_empty(), |d| d.child(cellule(180.0, nature)))
                    .children(extra.iter().enumerate().map(|(i, c)| {
                        let v = valeurs.as_ref().and_then(|v| v.get(i));
                        cellule(c.1, v.cloned().unwrap_or_default())
                    }))
            })
            .child(cellule(100.0, taille).text_right())
    }

    fn barre_d_onglets(&self, cx: &mut Context<'_, Self>) -> Option<impl IntoElement + use<>> {
        if self.rangs.len() < 2 {
            return None;
        }
        let onglets = (0..self.rangs.len()).map(|i| {
            let devant = i == self.courant;
            let depot = self.onglet(i).lieux.actuel().clone();
            let d = div()
                .id(("onglet", i))
                .h(px(32.0))
                .flex_1()
                .min_w(px(110.0))
                .max_w(px(200.0))
                .pl_3()
                .pr_1()
                .flex()
                .items_center()
                .gap_2()
                .rounded(px(8.0))
                .when(devant, |d| d.bg(theme::courant()))
                .when(!devant, |d| {
                    d.text_color(theme::doux()).hover(|s| s.bg(theme::survol()))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(self.onglet(i).lieux.actuel().nom()),
                )
                .child(
                    div()
                        .id(("fermer-onglet", i))
                        .aria_label("Fermer l'onglet")
                        .size(px(22.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.0))
                        .hover(|s| s.bg(theme::survol()))
                        .child(theme::glyphe("\u{e711}").text_size(px(8.0)))
                        .on_click(cx.listener(move |f, _, window, cx| {
                            f.ferme(i, window);
                            cx.stop_propagation();
                            cx.notify();
                        })),
                )
                .on_click(cx.listener(move |f, _, window, cx| {
                    f.montre(i);
                    window.focus(&f.focus, cx);
                    cx.notify();
                }))
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |f, _, window, cx| {
                        f.ferme(i, window);
                        cx.notify();
                    }),
                );
            Self::accueille(d, depot, cx)
        });
        Some(
            div()
                .id("onglets")
                .flex_none()
                .pt_2()
                .flex()
                .gap_1()
                .overflow_x_scroll()
                .track_scroll(&self.defilement_onglets)
                .children(onglets),
        )
    }

    /// Net partout, adouci sous la liste, ou fond d'écran seul.
    fn change_de_verre(&mut self, cx: &mut Context<'_, Self>) {
        self.verre.change();
        self.annonce = Some(self.verre.vue.nom());
        cx.spawn(async move |f, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = f.update(cx, |f, cx| {
                f.annonce = None;
                cx.notify();
            });
        })
        .detach();
    }

    /// Le verre, les groupes, puis les façons de montrer le dossier.
    fn choix_de_vue(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let vues = [
            ("details", "\u{e8fd}", "Détails", Affichage::Details),
            ("en-liste", "\u{ea37}", "Liste", Affichage::Liste),
            ("icones", "\u{e80a}", "Icônes", Affichage::Icones),
            (
                "vignettes",
                "\u{e91b}",
                "Grandes miniatures",
                Affichage::Vignettes,
            ),
        ];
        let ici = self.o.affichage;
        let epingle = self.est_epingle();
        let (glyphe, nom) = if epingle {
            ("\u{e77a}", "Détacher ce dossier")
        } else {
            ("\u{e718}", "Épingler ce dossier")
        };
        let groupe = self.o.groupe;
        let bouton = |id: &'static str, g, nom: &'static str, devant: bool| {
            div()
                .id(id)
                .aria_label(nom)
                .size(px(30.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.0))
                .when(devant, |d| d.bg(theme::courant()))
                .when(!devant, |d| d.hover(|s| s.bg(theme::survol())))
                .child(theme::glyphe(g).text_size(px(14.0)))
        };
        div()
            .flex()
            .gap_1()
            .when(matches!(self.o.lieux.actuel(), Lieu::Dossier(_)), |d| {
                d.child(
                    bouton("epingler", glyphe, nom, epingle).on_click(cx.listener(
                        |f, _, window, cx| {
                            f.epingle();
                            window.focus(&f.focus, cx);
                            cx.notify();
                        },
                    )),
                )
            })
            .child(
                bouton("verre", "\u{e7b3}", "Changer de verre", false).on_click(cx.listener(
                    |f, _, window, cx| {
                        f.change_de_verre(cx);
                        window.focus(&f.focus, cx);
                        cx.notify();
                    },
                )),
            )
            .child(
                bouton("grouper", "\u{f168}", "Grouper", groupe).on_click(cx.listener(
                    |f, _, window, cx| {
                        f.groupe();
                        window.focus(&f.focus, cx);
                        cx.notify();
                    },
                )),
            )
            .children(vues.map(|(id, g, nom, a)| {
                bouton(id, g, nom, a == ici).on_click(cx.listener(move |f, _, window, cx| {
                    f.affiche(a);
                    window.focus(&f.focus, cx);
                    cx.notify();
                }))
            }))
    }

    /// Cases par rangée pour la largeur actuelle. Garde l'élément actif à l'écran si elle change.
    fn mesure(&mut self, window: &Window) {
        // Volet d'accès, marges et ascenseur.
        let utile = window.viewport_size().width - px(204.0 + 8.0 + 16.0 + 16.0);
        // Nom, date et taille passent avant les colonnes propres au dossier.
        let place = self.o.genre.colonnes().iter().map(|c| c.1).sum::<f32>() + 450.0;
        self.extra = if utile >= px(place) && *self.o.lieux.actuel() != Lieu::CePc {
            self.o.genre
        } else {
            Genre::General
        };
        let n = ((utile / px(self.o.affichage.case().0)) as usize).max(1);
        self.o.ajuste(n);
    }

    /// Hauteur de la vue, place et hauteur du curseur. Rien si tout tient.
    fn curseur(&self) -> Option<(Pixels, Pixels, Pixels)> {
        let etat = self.o.defilement.0.borrow();
        let vue = etat.base_handle.bounds().size.height;
        let total = px(self.o.hauteur()) * self.o.plan.lignes() as f32;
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
        let total = px(self.o.hauteur()) * self.o.plan.lignes() as f32;
        let part = (y / (vue - haut)).clamp(0.0, 1.0);
        let etat = self.o.defilement.0.borrow();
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
                        let sommet = f.o.defilement.0.borrow().base_handle.bounds().top();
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
                        .bg(theme::curseur(self.tire.is_some())),
                ),
        )
    }

    fn pied(&self) -> impl IntoElement {
        let l = &self.o.vue.liste;
        let compte = |n: usize| {
            format!(
                "{} élément{}",
                milliers(n as u64),
                if n > 1 { "s" } else { "" }
            )
        };
        let mut texte = if self.o.filtre.is_empty() {
            compte(l.len())
        } else {
            format!(
                "{} sur {}",
                milliers(l.len() as u64),
                milliers(l.total as u64)
            )
        };
        if !self.o.selection.is_empty() {
            let n = self.o.selection.len();
            texte = format!(
                "{texte}, {} sélectionné{}",
                milliers(n as u64),
                if n > 1 { "s" } else { "" }
            );
        }
        match self.o.vue.etat {
            Etat::EnCours => texte.push_str(", lecture en cours"),
            Etat::NonSuivi => texte.push_str(", F5 pour actualiser"),
            // Windows n'annonce pas toutes les machines qui arrivent.
            _ if self.sur_le_reseau() => texte.push_str(", F5 pour actualiser"),
            _ => {}
        }
        if self.o.vue.a_lire > 0 {
            let n = milliers(self.o.vue.a_lire as u64);
            texte = format!("{texte}, tri en cours : encore {n} à lire");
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
            .children(self.annonce.map(|v| format!("Verre : {v}")))
            .children(
                self.o
                    .message
                    .clone()
                    .map(|m| div().truncate().text_color(theme::alerte()).child(m)),
            )
    }

    /// Dans la liste des machines, ou celle des partages de l'une d'elles.
    fn sur_le_reseau(&self) -> bool {
        matches!(self.o.lieux.actuel(), Lieu::Virtuel(v)
            if v.adresse == lieux::RESEAU || v.adresse.starts_with(r"\\"))
    }

    /// Un téléphone, ou son stockage. Verrouillé, il se montre vide ou refuse de répondre.
    fn appareil(&self) -> bool {
        let prefixe = format!("{}\\", lieux::CE_PC);
        match self.o.lieux.actuel() {
            Lieu::Virtuel(v) if v.adresse.starts_with(&prefixe) => {
                v.parent == Lieu::CePc || v.parent.parent() == Some(Lieu::CePc)
            }
            _ => false,
        }
    }

    fn vide(&self, cx: &mut Context<'_, Self>) -> Option<Div> {
        let machines =
            matches!(self.o.lieux.actuel(), Lieu::Virtuel(v) if v.adresse == lieux::RESEAU);
        let appareil = self.appareil();
        let mut aide = false;
        let texte = match &self.o.vue.etat {
            Etat::Erreur(m) if appareil => format!("Windows n'arrive pas à lire l'appareil : {m}"),
            Etat::Erreur(m) => m.clone(),
            Etat::EnCours if machines && self.o.vue.liste.is_empty() => {
                "Recherche des machines du réseau…".into()
            }
            Etat::EnCours => return None,
            _ if !self.o.vue.liste.is_empty() => return None,
            _ if !self.o.filtre.is_empty() => "Aucun nom ne correspond".into(),
            _ if self.o.vue.liste.total > 0 => {
                "Seulement des éléments cachés. Ctrl+H les montre".into()
            }
            _ if machines => {
                aide = true;
                "Aucune machine visible sur le réseau".into()
            }
            _ if appareil => "Rien n'est visible sur cet appareil".into(),
            _ => "Ce dossier est vide".into(),
        };
        let reglages = || {
            div()
                .id("reglages-reseau")
                .px_4()
                .py_2()
                .rounded(px(8.0))
                .bg(theme::survol())
                .hover(|s| s.bg(theme::choisi()))
                .text_color(theme::clair())
                .child("Ouvrir les paramètres de partage de Windows")
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|f, _, _, cx| {
                    f.lance(PathBuf::from(PARTAGE));
                    cx.notify();
                }))
        };
        Some(
            div()
                .absolute()
                // Sans bords, il se rangerait sous la liste, hors de la vue.
                .inset_0()
                .px_6()
                .text_center()
                .flex()
                .flex_col()
                .gap_4()
                .items_center()
                .justify_center()
                .text_color(theme::doux())
                .child(texte)
                .when(appareil, |d| {
                    d.child(div().max_w(px(460.0)).child(
                        "Déverrouillez-le, touchez « Se fier » ou « Autoriser » s'il le demande, \
                         puis appuyez sur F5.",
                    ))
                })
                .when(aide, |d| {
                    d.child(div().max_w(px(460.0)).text_center().child(
                        "La découverte du réseau est peut-être coupée sur ce PC. Pour aller \
                         droit à une machine, tapez \\\\ et son nom dans la barre d'adresse \
                         (Ctrl+L).",
                    ))
                    .child(reglages())
                }),
        )
    }
}

impl Render for Fenetre {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.mesure(window);
        self.verre.accorde(window, &self.envoi);
        theme::ambiance(self.verre.clair());
        self.icones.commence();
        self.proprietes.commence();
        let nom = self.o.lieux.actuel().nom();
        window.set_window_title(&nom);
        let filtre = (self.mode == Mode::Filtre || !self.o.filtre.is_empty()).then(|| {
            div()
                .w(px(220.0))
                .px_3()
                .py(px(4.0))
                .rounded(px(8.0))
                .bg(theme::survol())
                .child(if self.mode == Mode::Filtre {
                    self.saisie.clone().into_any_element()
                } else {
                    div()
                        .truncate()
                        .child(self.o.filtre.clone())
                        .into_any_element()
                })
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .when(!self.verre.en_direct(), |d| d.bg(theme::fond()))
            .relative()
            .font_family(theme::TEXTE)
            .text_size(px(13.0))
            .text_color(theme::clair())
            .on_key_down(cx.listener(Self::touche_generale))
            .on_drag_move(cx.listener(Self::sort_peut_etre))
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
                    let sommet = f.o.defilement.0.borrow().base_handle.bounds().top();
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
            .children(self.verre.dessin(window, cx))
            .children(self.dessin_du_menu(cx))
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
                            .bg(theme::contenu(self.verre.present()))
                            .px_2()
                            .children(self.barre_d_onglets(cx))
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
                                    .child(
                                        div()
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .gap_3()
                                            .children(filtre)
                                            .child(self.choix_de_vue(cx)),
                                    ),
                            )
                            .when(self.o.affichage == Affichage::Details, |d| {
                                d.child(self.colonnes(cx))
                            })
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
                                            f.quitte_le_nom(cx);
                                            f.o.selection.vide();
                                            window.focus(&f.focus, cx);
                                            cx.notify();
                                        }),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(Self::menu_du_vide),
                                    )
                                    // Hors d'un dossier de la liste : dans celui qu'elle montre.
                                    .on_drop(cx.listener(|f, t: &Traine, window, cx| {
                                        let ici = f.o.lieux.actuel().clone();
                                        f.recueille(t, &ici, window, cx);
                                    }))
                                    .on_drop(cx.listener(
                                        |f, p: &gpui::ExternalPaths, window, cx| {
                                            let ici = f.o.lieux.actuel().clone();
                                            f.recueille_du_dehors(p, &ici, window, cx);
                                        },
                                    ))
                                    .child(
                                        uniform_list(
                                            "liste",
                                            self.o.plan.lignes(),
                                            cx.processor(Self::rangees),
                                        )
                                        .track_scroll(&self.o.defilement)
                                        .size_full(),
                                    )
                                    .children(self.vide(cx))
                                    .children(self.ascenseur(cx)),
                            )
                            .children(self.cartes(cx))
                            .child(self.pied()),
                    ),
            )
    }
}

/// Chemin d'un élément, sans perdre un nom que l'Unicode ne sait pas écrire.
fn chemin(lieu: &Lieu, e: &Entree) -> PathBuf {
    if let Some(Adresse::Disque(a) | Adresse::Shell(a)) = &e.adresse {
        return PathBuf::from(&**a);
    }
    let nom = match &e.brut {
        Some(b) => OsString::from_wide(b),
        None => OsString::from(&*e.nom),
    };
    match lieu {
        Lieu::Dossier(d) => d.join(nom),
        Lieu::CePc | Lieu::Virtuel(_) => nom.into(),
    }
}

/// Chiffre d'une touche, y compris sur un clavier français où il demande Maj.
fn chiffre(touche: &str) -> Option<usize> {
    let c = touche.chars().next()?;
    "123456789"
        .find(c)
        .or_else(|| "&é\"'(-è_ç".chars().position(|x| x == c))
        .map(|i| i + 1)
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
    pub(super) struct Banc(pub(super) PathBuf);

    impl Banc {
        pub(super) fn new(nom: &str) -> Self {
            Self::dans(&std::env::temp_dir(), nom)
        }

        pub(super) fn dans(base: &std::path::Path, nom: &str) -> Self {
            let p = base.join(format!("outreverre-f-{nom}-{}", std::process::id()));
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

        /// À côté, pour ne pas changer la liste.
        pub(super) fn journaux(&self) -> PathBuf {
            self.0.with_extension("journaux")
        }
    }

    impl Drop for Banc {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
            let _ = std::fs::remove_dir_all(self.journaux());
        }
    }

    pub(super) fn attend(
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

    pub(super) fn actif(f: &Fenetre) -> Option<String> {
        let e = f.o.vue.liste.entree(f.o.rang_actif()?)?;
        Some(e.nom.to_string())
    }

    pub(super) fn pret(f: &Fenetre, p: &std::path::Path) -> bool {
        *f.o.lieux.actuel() == Lieu::Dossier(p.to_owned()) && f.o.vue.etat == Etat::Pret
    }

    #[gpui::test]
    fn parcours_complet_au_clavier(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let b = Banc::new("clavier");
        let depart = b.0.display().to_string();
        let (f, cx) =
            cx.add_window_view(|w, cx| Fenetre::new(Depart::Adresse(Some(depart)), w, cx));
        attend(&f, cx, "dossier lu", |f| {
            pret(f, &b.0) && f.o.vue.liste.len() == 6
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
        attend(&f, cx, "trois choisis", |f| f.o.selection.len() == 3);
        cx.simulate_keystrokes("ctrl-a");
        attend(&f, cx, "tout choisi", |f| f.o.selection.len() == 6);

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
            f.o.vue
                .liste
                .entree(1)
                .is_some_and(|e| &*e.nom == "alpha.txt")
                && actif(f).as_deref() == Some("delta 10.txt")
        });

        // Filtrer, puis revenir.
        cx.simulate_keystrokes("ctrl-f");
        cx.simulate_input("DELTA");
        attend(&f, cx, "filtré", |f| f.o.vue.liste.len() == 2);
        cx.simulate_keystrokes("escape");
        attend(&f, cx, "filtre levé", |f| {
            f.o.vue.liste.len() == 6 && f.mode == Mode::Liste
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
            f.o.message.is_some() && pret(f, &b.0.join("Beta"))
        });
    }

    #[gpui::test]
    fn frappe_et_suivi(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let b = Banc::new("frappe");
        let depart = b.0.display().to_string();
        let (f, cx) =
            cx.add_window_view(|w, cx| Fenetre::new(Depart::Adresse(Some(depart)), w, cx));
        attend(&f, cx, "dossier lu", |f| {
            pret(f, &b.0) && f.o.vue.liste.len() == 6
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
        assert_eq!(f.read_with(cx, |f, _| f.o.selection.len()), 1);
    }

    #[gpui::test]
    fn onglets_et_vues(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let b = Banc::new("onglets");
        let memoire = b.0.join("Beta").join("onglets.txt");
        let onglets = vec![
            Souvenir::simple(Lieu::Dossier(b.0.clone())),
            Souvenir::simple(Lieu::Dossier(b.0.join("Beta"))),
        ];
        let d = Depart::Onglets(onglets, 0, memoire.clone());
        let (f, cx) = cx.add_window_view(|w, cx| Fenetre::new(d, w, cx));
        attend(&f, cx, "restauré", |f| {
            pret(f, &b.0) && f.o.vue.liste.len() == 6 && f.rangs.len() == 2
        });
        assert!(
            !f.read_with(cx, |f, _| f.onglet(1).charge),
            "lu seulement si regardé"
        );

        // Chaque onglet garde sa sélection et son lieu.
        cx.simulate_keystrokes("end ctrl-tab");
        attend(&f, cx, "second", |f| {
            f.courant == 1 && pret(f, &b.0.join("Beta"))
        });
        cx.simulate_keystrokes("ctrl-tab");
        attend(&f, cx, "retour", |f| {
            f.courant == 0 && actif(f).as_deref() == Some("delta 10.txt")
        });

        // Un onglet caché suit son dossier.
        std::fs::write(b.0.join("Beta").join("nouveau"), "x").unwrap();
        attend(&f, cx, "onglet caché à jour", |f| {
            let l = &f.onglet(1).vue.liste;
            (0..l.len()).any(|i| l.entree(i).is_some_and(|e| &*e.nom == "nouveau"))
        });

        // Changer de vue garde la sélection ; les flèches suivent la grille.
        f.update(cx, |f, cx| {
            f.affiche(Affichage::Icones);
            cx.notify();
        });
        attend(&f, cx, "grille", |f| f.o.plan.forme().0 > 1);
        f.read_with(cx, |f, _| {
            assert_eq!(actif(f).as_deref(), Some("delta 10.txt"))
        });
        cx.simulate_keystrokes("home right");
        attend(&f, cx, "à droite", |f| {
            actif(f).as_deref() == Some("alpha.txt")
        });

        // Nouvel onglet, fermeture, réouverture.
        cx.simulate_keystrokes("ctrl-t");
        attend(&f, cx, "troisième", |f| {
            f.rangs.len() == 3 && f.courant == 1
        });
        cx.simulate_keystrokes("ctrl-w");
        attend(&f, cx, "refermé", |f| {
            f.rangs.len() == 2 && f.courant == 1 && pret(f, &b.0.join("Beta"))
        });
        cx.simulate_keystrokes("ctrl-shift-t");
        attend(&f, cx, "rouvert", |f| f.rangs.len() == 3 && pret(f, &b.0));

        // Ce qui est écrit est ce qui est ouvert.
        let voulu = f.read_with(cx, |f, _| {
            let v: Vec<_> = (0..f.rangs.len()).map(|i| f.onglet(i).souvenir()).collect();
            (v, f.courant)
        });
        attend(&f, cx, "mémoire écrite", |_| {
            crate::memoire::lit(&memoire) == voulu
        });
    }

    #[gpui::test]
    fn groupes_au_clavier(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let b = Banc::new("groupes");
        let depart = b.0.display().to_string();
        let (f, cx) =
            cx.add_window_view(|w, cx| Fenetre::new(Depart::Adresse(Some(depart)), w, cx));
        attend(&f, cx, "dossier lu", |f| {
            pret(f, &b.0) && f.o.vue.liste.len() == 6
        });
        cx.simulate_keystrokes("end ctrl-g");
        // Dossiers, A, B, C et D : une ligne de titre chacun.
        attend(&f, cx, "groupé", |f| {
            f.o.vue.groupes.titres() == 5 && f.o.plan.lignes() == 11
        });
        f.read_with(cx, |f, _| {
            assert_eq!(actif(f).as_deref(), Some("delta 10.txt"));
        });
        // Les flèches passent par-dessus les titres.
        cx.simulate_keystrokes("home down");
        attend(&f, cx, "sous le titre suivant", |f| {
            actif(f).as_deref() == Some("alpha.txt")
        });
        // En icônes, une rangée par groupe, haute de quatre lignes.
        f.update(cx, |f, cx| {
            f.affiche(Affichage::Icones);
            cx.notify();
        });
        attend(&f, cx, "icônes groupées", |f| {
            f.o.plan.forme().1 == 4 && f.o.plan.lignes() == 5 + 5 * 4
        });
        cx.simulate_keystrokes("home down down");
        attend(&f, cx, "deux groupes plus bas", |f| {
            f.o.rang_actif().map(|r| f.o.plan.ligne(r)) == Some(11)
        });
        cx.simulate_keystrokes("ctrl-g");
        attend(&f, cx, "dégroupé", |f| {
            f.o.plan.lignes() == 1 && f.o.plan.forme().1 == 1
        });
    }

    #[test]
    fn chiffres_du_clavier_francais() {
        assert_eq!(chiffre("4"), Some(4));
        assert_eq!(chiffre("é"), Some(2));
        assert_eq!(chiffre("tab"), None);
    }
}
