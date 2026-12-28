//! Un onglet : un lieu, sa liste, sa sélection et la façon de le montrer.

use std::{path::PathBuf, sync::Arc, time::Instant};

use async_channel::Sender;
use gpui::{RenderImage, ScrollStrategy, UniformListScrollHandle};
use outreverre_core::{Entree, Historique, Modele, Selection, Tri};
use outreverre_shell::{
    Dossier, Etat, Lieu, Vue,
    lieux::{self, Cible, Disque},
    texte::cle_de_tri,
};

use crate::icones::Cle;

/// Ce que les fils rapportent à la fenêtre. Le numéro est celui de l'ouverture qui a demandé.
pub(crate) enum Nouvelle {
    Vue(u64, Vue),
    Disques(Vec<Disque>),
    Personnels(Vec<(String, PathBuf)>),
    Cible(u64, Result<Cible, String>),
    Echec(u64, String),
    Icone(Cle, Option<Arc<RenderImage>>),
}

/// Lance un travail qui peut durer, hors du fil d'interface.
pub(crate) fn ailleurs(
    envoi: &Sender<Nouvelle>,
    f: impl FnOnce() -> Option<Nouvelle> + Send + 'static,
) {
    let envoi = envoi.clone();
    std::thread::spawn(move || {
        if let Some(n) = f() {
            let _ = envoi.send_blocking(n);
        }
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Affichage {
    #[default]
    Details,
    Liste,
    Icones,
}

impl Affichage {
    /// Largeur minimale et hauteur d'une case. Les détails prennent toute la largeur.
    pub(crate) fn case(self) -> (f32, f32) {
        match self {
            Self::Details => (f32::INFINITY, 32.0),
            Self::Liste => (230.0, 32.0),
            Self::Icones => (118.0, 112.0),
        }
    }
}

/// Ce qu'on retient d'un onglet pour le rouvrir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Souvenir {
    pub(crate) lieu: Lieu,
    pub(crate) tri: Tri,
    pub(crate) affichage: Affichage,
}

impl Souvenir {
    pub(crate) fn simple(lieu: Lieu) -> Self {
        Self {
            lieu,
            tri: Tri::default(),
            affichage: Affichage::default(),
        }
    }
}

pub(crate) struct Onglet {
    pub(crate) lieux: Historique<Lieu>,
    /// Une vue en retard, d'un dossier déjà quitté, porte un autre numéro : elle est ignorée.
    pub(crate) ouverture: u64,
    pub(crate) dossier: Option<Dossier>,
    pub(crate) vue: Vue,
    pub(crate) selection: Selection,
    /// Élément à choisir dès qu'il apparaît : le dossier d'où l'on remonte.
    pub(crate) attendu: Option<String>,
    pub(crate) tri: Tri,
    pub(crate) caches: bool,
    pub(crate) filtre: String,
    pub(crate) affichage: Affichage,
    /// Cases par rangée, tenu à jour par le dessin.
    pub(crate) colonnes: usize,
    pub(crate) defilement: UniformListScrollHandle,
    pub(crate) frappe: (String, Option<Instant>),
    pub(crate) message: Option<String>,
    /// Un onglet restauré ne lit son dossier que lorsqu'on le regarde.
    pub(crate) charge: bool,
}

impl Onglet {
    pub(crate) fn new(s: Souvenir, caches: bool) -> Self {
        Self {
            lieux: Historique::new(s.lieu),
            ouverture: 0,
            dossier: None,
            vue: Vue {
                liste: Arc::default(),
                etat: Etat::EnCours,
            },
            selection: Selection::default(),
            attendu: None,
            tri: s.tri,
            caches,
            filtre: String::new(),
            affichage: s.affichage,
            colonnes: 1,
            defilement: UniformListScrollHandle::new(),
            frappe: (String::new(), None),
            message: None,
            charge: false,
        }
    }

    pub(crate) fn souvenir(&self) -> Souvenir {
        Souvenir {
            lieu: self.lieux.actuel().clone(),
            tri: self.tri,
            affichage: self.affichage,
        }
    }

    pub(crate) fn rangees(&self) -> usize {
        self.vue.liste.len().div_ceil(self.colonnes)
    }

    pub(crate) fn defile_a(&self, rang: usize, comment: ScrollStrategy) {
        self.defilement
            .scroll_to_item(rang / self.colonnes, comment);
    }

    pub(crate) fn rang_actif(&self) -> Option<usize> {
        self.selection
            .actif()
            .and_then(|id| self.vue.liste.rang(id))
    }

    pub(crate) fn recoit(&mut self, v: Vue) {
        self.selection.suit(&self.vue.liste, &v.liste);
        self.vue = v;
        if let Some(nom) = &self.attendu {
            let l = &self.vue.liste;
            let trouve = (0..l.len()).find(|&i| l.entree(i).is_some_and(|e| *e.nom == **nom));
            if let Some(i) = trouve {
                self.attendu = None;
                self.selection.seul(l, i);
                self.defile_a(i, ScrollStrategy::Center);
            } else if self.vue.etat != Etat::EnCours {
                self.attendu = None;
            }
        }
    }

    /// Ce PC est une liste comme une autre : le clavier et la sélection y marchent pareil.
    pub(crate) fn montre_les_disques(&mut self, disques: &[Disque]) {
        let mut m = Modele::new(self.tri, true);
        m.filtre(&self.filtre);
        for d in disques {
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
        self.recoit(Vue {
            liste: Arc::new(m.liste()),
            etat: Etat::Pret,
        });
    }

    /// Ouvre le lieu actuel, sous un numéro neuf.
    pub(crate) fn charge(&mut self, numero: u64, envoi: &Sender<Nouvelle>, disques: &[Disque]) {
        self.ouverture = numero;
        self.charge = true;
        self.dossier = None;
        self.selection = Selection::default();
        self.filtre.clear();
        self.message = None;
        self.frappe.0.clear();
        self.vue = Vue {
            liste: Arc::default(),
            etat: Etat::EnCours,
        };
        self.defilement.scroll_to_item(0, ScrollStrategy::Top);
        let Lieu::Dossier(p) = self.lieux.actuel() else {
            self.montre_les_disques(disques);
            return ailleurs(envoi, || Some(Nouvelle::Disques(lieux::disques())));
        };
        let envoi = envoi.clone();
        let d = Dossier::ouvre(p.clone(), self.tri, self.caches, move |v| {
            let _ = envoi.send_blocking(Nouvelle::Vue(numero, v));
        });
        match d {
            Ok(d) => self.dossier = Some(d),
            Err(e) => self.vue.etat = Etat::Erreur(e.to_string()),
        }
    }
}
