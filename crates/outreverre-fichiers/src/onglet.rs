//! Un onglet : un lieu, sa liste, sa sélection et la façon de le montrer.

use std::{path::PathBuf, sync::Arc, time::Instant};

use async_channel::Sender;
use gpui::{ScrollStrategy, UniformListScrollHandle};
use outreverre_core::{Adresse, Entree, Groupes, Historique, Modele, Selection, Tri};
use outreverre_shell::{
    Dossier, Etat, Lieu, Source, Vue, hote,
    lieux::{self, Cible, Disque},
    texte::cle_de_tri,
};

use crate::{
    colonnes::{self, Genre, Valeurs},
    icones::{Cle, Recue},
    verre,
};

/// Au-delà, une liste est libérée hors du fil d'interface.
const LOURDE: usize = 5_000;

/// Ce que les fils rapportent à la fenêtre. Le numéro est celui de l'ouverture qui a demandé.
pub(crate) enum Nouvelle {
    Vue(u64, Vue),
    Disques(Vec<Disque>),
    Appareils(Vec<Entree>),
    /// Dossiers du volet de gauche.
    Acces(Vec<(String, PathBuf)>),
    Cible(u64, Result<Cible, String>),
    Echec(u64, String),
    Icone(Cle, Recue),
    Proprietes(colonnes::Cle, Valeurs),
    /// Transparence permise ou non, et le fond d'écran.
    Verre(bool, verre::Recu),
    /// Numéro de la vitre, et ce qu'elle dit.
    Vitre(u32, outreverre_vitre::Avis),
    /// Extension, et nom que Windows donne à ce type.
    Types(Vec<(String, Option<String>)>),
}

/// Ce que contient Ce PC.
#[derive(Default)]
pub(crate) struct Poste {
    pub(crate) disques: Vec<Disque>,
    /// Téléphones, appareils photo : ce que le Shell y ajoute.
    pub(crate) appareils: Vec<Entree>,
}

/// Les disques d'abord, les appareils quand le Shell a répondu.
pub(crate) fn lit_ce_pc(envoi: &Sender<Nouvelle>) {
    ailleurs(envoi, || Some(Nouvelle::Disques(lieux::disques())));
    ailleurs(envoi, || {
        let v = hote::contenu(&hote::programme(), lieux::CE_PC).ok()?;
        let appareil = |e: &Entree| matches!(e.adresse, Some(Adresse::Shell(_)));
        Some(Nouvelle::Appareils(
            v.into_iter().filter(appareil).collect(),
        ))
    });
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
    Vignettes,
}

impl Affichage {
    /// Largeur minimale et hauteur d'une case. Les détails prennent toute la largeur.
    pub(crate) fn case(self) -> (f32, f32) {
        match self {
            Self::Details => (f32::INFINITY, 32.0),
            Self::Liste => (230.0, 32.0),
            Self::Icones => (118.0, 112.0),
            Self::Vignettes => (166.0, 188.0),
        }
    }

    /// Côté de l'image d'un élément.
    pub(crate) fn cote(self) -> f32 {
        match self {
            Self::Details | Self::Liste => 20.0,
            Self::Icones => 52.0,
            Self::Vignettes => 128.0,
        }
    }
}

/// Ce qu'on retient d'un onglet pour le rouvrir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Souvenir {
    pub(crate) lieu: Lieu,
    pub(crate) tri: Tri,
    pub(crate) affichage: Affichage,
    /// La liste est coupée en groupes, en vue détails.
    pub(crate) groupe: bool,
}

impl Souvenir {
    pub(crate) fn simple(lieu: Lieu) -> Self {
        Self {
            lieu,
            tri: Tri::default(),
            affichage: Affichage::default(),
            groupe: false,
        }
    }
}

pub(crate) struct Onglet {
    pub(crate) lieux: Historique<Lieu>,
    /// Une vue en retard, d'un dossier déjà quitté, porte un autre numéro : elle est ignorée.
    pub(crate) ouverture: u64,
    pub(crate) dossier: Option<Dossier>,
    pub(crate) vue: Vue,
    pub(crate) genre: Genre,
    pub(crate) selection: Selection,
    /// Élément à choisir dès qu'il apparaît : le dossier d'où l'on remonte.
    pub(crate) attendu: Option<String>,
    pub(crate) tri: Tri,
    pub(crate) caches: bool,
    pub(crate) filtre: String,
    pub(crate) affichage: Affichage,
    /// La liste est coupée en groupes, en vue détails.
    pub(crate) groupe: bool,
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
                groupes: Arc::default(),
                etat: Etat::EnCours,
            },
            genre: Genre::default(),
            selection: Selection::default(),
            attendu: None,
            tri: s.tri,
            caches,
            filtre: String::new(),
            affichage: s.affichage,
            groupe: s.groupe,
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
            groupe: self.groupe,
        }
    }

    /// Les groupes montrés : la vue détails est la seule à en avoir.
    pub(crate) fn groupes(&self) -> Option<&Arc<Groupes>> {
        let g = &self.vue.groupes;
        (self.affichage == Affichage::Details && g.titres() > 0).then_some(g)
    }

    pub(crate) fn rangees(&self) -> usize {
        let titres = self.groupes().map_or(0, |g| g.titres());
        self.vue.liste.len().div_ceil(self.colonnes) + titres
    }

    pub(crate) fn defile_a(&self, rang: usize, comment: ScrollStrategy) {
        let ligne = match self.groupes() {
            // Le premier élément amène son titre avec lui.
            Some(g) if rang > 0 => g.ligne(rang),
            _ => rang / self.colonnes,
        };
        self.defilement.scroll_to_item(ligne, comment);
    }

    pub(crate) fn rang_actif(&self) -> Option<usize> {
        self.selection
            .actif()
            .and_then(|id| self.vue.liste.rang(id))
    }

    pub(crate) fn recoit(&mut self, v: Vue) {
        self.selection.suit(&self.vue.liste, &v.liste);
        self.genre = Genre::devine(&v.liste);
        let ancienne = std::mem::replace(&mut self.vue, v);
        if ancienne.liste.len() > LOURDE {
            // Rendre la mémoire de 100 000 éléments prend plusieurs millisecondes.
            std::thread::spawn(move || drop(ancienne));
        }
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
    pub(crate) fn montre_ce_pc(&mut self, poste: &Poste) {
        let mut m = Modele::new(self.tri, true);
        m.filtre(&self.filtre);
        for d in &poste.disques {
            let nom: Vec<u16> = d.nom.encode_utf16().collect();
            m.ajoute(Entree {
                cle: cle_de_tri(&nom),
                nom: d.nom.as_str().into(),
                brut: None,
                taille: d.total,
                modifie: 0,
                attributs: 0x10,
                adresse: None,
            });
        }
        for a in &poste.appareils {
            m.ajoute(a.clone());
        }
        self.recoit(Vue {
            liste: Arc::new(m.liste()),
            groupes: Arc::default(),
            etat: Etat::Pret,
        });
    }

    /// Ouvre le lieu actuel, sous un numéro neuf.
    pub(crate) fn charge(&mut self, numero: u64, envoi: &Sender<Nouvelle>, poste: &Poste) {
        self.ouverture = numero;
        self.charge = true;
        self.dossier = None;
        self.selection = Selection::default();
        self.filtre.clear();
        self.message = None;
        self.frappe.0.clear();
        self.vue = Vue {
            liste: Arc::default(),
            groupes: Arc::default(),
            etat: Etat::EnCours,
        };
        self.defilement.scroll_to_item(0, ScrollStrategy::Top);
        let source = match self.lieux.actuel() {
            Lieu::CePc => {
                self.montre_ce_pc(poste);
                return lit_ce_pc(envoi);
            }
            Lieu::Dossier(p) => Source::Disque(p.clone()),
            Lieu::Virtuel(v) => Source::Shell {
                hote: hote::programme(),
                adresse: v.adresse.clone(),
            },
        };
        let envoi = envoi.clone();
        let d = Dossier::ouvre(source, self.tri, self.caches, move |v| {
            let _ = envoi.send_blocking(Nouvelle::Vue(numero, v));
        });
        match d {
            Ok(d) => {
                if self.groupe {
                    d.groupe(true);
                }
                self.dossier = Some(d);
            }
            Err(e) => self.vue.etat = Etat::Erreur(e.to_string()),
        }
    }
}

/// Le dossier personnel, puis les épingles de l'Explorateur. Les dossiers habituels, s'il n'y en a
/// aucune.
pub(crate) fn lit_acces(envoi: &Sender<Nouvelle>) {
    ailleurs(envoi, || {
        let mut v = lieux::dossiers_personnels();
        let epingles = hote::epingles(&hote::programme()).unwrap_or_default();
        let epingles: Vec<_> = epingles
            .into_iter()
            .filter_map(|e| match e.adresse {
                Some(Adresse::Disque(p)) => Some((e.nom.into(), PathBuf::from(&*p))),
                _ => None,
            })
            .collect();
        if !epingles.is_empty() {
            v.truncate(1);
            v.extend(epingles);
        }
        Some(Nouvelle::Acces(v))
    });
}
