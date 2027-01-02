//! Un onglet : un lieu, sa liste, sa sélection et la façon de le montrer.

use std::{path::PathBuf, sync::Arc, time::Instant};

use async_channel::Sender;
use gpui::{ScrollStrategy, UniformListScrollHandle, point, px};
use outreverre_core::{Adresse, Cle as CleDeTri, Entree, Historique, Modele, Plan, Selection, Tri};
use outreverre_shell::{
    Dossier, Etat, Lieu, Source, Vue, hote,
    lieux::{self, Cible, Disque},
    texte::cle_de_tri,
};

use crate::{
    colonnes::{self, Genre, Valeurs},
    fenetre::ecriture::Ecrit,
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
    Acces(Vec<Acces>),
    Cible(u64, Result<Cible, String>),
    Echec(u64, String),
    Icone(Cle, Recue),
    Proprietes(colonnes::Cle, Valeurs),
    /// Transparence permise ou non, et le fond d'écran.
    Verre(bool, verre::Recu),
    /// Numéro de la vitre, et ce qu'elle dit.
    Vitre(u32, outreverre_vitre::Avis),
    /// Rien de neuf, sinon du temps passé.
    Redessine,
    /// Extension, et nom que Windows donne à ce type.
    Types(Vec<(String, Option<String>)>),
    /// Ce que devient une écriture sur le disque.
    Ecrit(Ecrit),
}

/// Un dossier du volet de gauche.
pub(crate) struct Acces {
    pub(crate) nom: String,
    pub(crate) chemin: PathBuf,
    pub(crate) epingle: bool,
}

/// Ce que contient Ce PC.
#[derive(Default)]
pub(crate) struct Poste {
    /// Suit ce qu'on branche et débranche, tant qu'un onglet montre Ce PC.
    pub(crate) veille: Option<Dossier>,
    pub(crate) disques: Vec<Disque>,
    /// Téléphones, appareils photo : ce que le Shell y ajoute.
    pub(crate) appareils: Vec<Entree>,
}

/// Les disques, sans attendre le Shell.
pub(crate) fn lit_les_disques(envoi: &Sender<Nouvelle>) {
    ailleurs(envoi, || Some(Nouvelle::Disques(lieux::disques())));
}

/// Lit les appareils, puis les relit avec les disques à chaque changement.
pub(crate) fn veille_sur_ce_pc(envoi: &Sender<Nouvelle>) -> Option<Dossier> {
    let source = Source::Shell {
        hote: hote::programme(),
        adresse: lieux::CE_PC.into(),
    };
    let envoi = envoi.clone();
    Dossier::ouvre(source, Tri::default(), true, move |v| {
        // Une panne de l'hôte n'efface pas ce qui est connu.
        if !matches!(v.etat, Etat::Pret | Etat::NonSuivi) {
            return;
        }
        let appareils = (0..v.liste.len())
            .filter_map(|r| v.liste.entree(r))
            .filter(|e| matches!(e.adresse, Some(Adresse::Shell(_))))
            .map(|e| (**e).clone())
            .collect();
        let _ = envoi.send_blocking(Nouvelle::Appareils(appareils));
        let _ = envoi.send_blocking(Nouvelle::Disques(lieux::disques()));
    })
    .ok()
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
            Self::Vignettes => (166.0, 186.0),
        }
    }

    /// Lignes qu'occupe une rangée quand des titres, moins hauts, s'intercalent.
    fn tranches(self) -> usize {
        match self {
            Self::Details | Self::Liste => 1,
            Self::Icones => 4,
            Self::Vignettes => 6,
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
    /// La liste est coupée en groupes.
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
    /// Élément créé à l'instant, à nommer dès qu'il apparaît.
    pub(crate) cree: Option<(String, Instant)>,
    pub(crate) tri: Tri,
    pub(crate) caches: bool,
    pub(crate) filtre: String,
    pub(crate) affichage: Affichage,
    /// La liste est coupée en groupes.
    pub(crate) groupe: bool,
    /// Le tri vient d'un autre dossier : celui-ci n'a peut-être pas cette propriété.
    tri_a_verifier: bool,
    /// Où tombe chaque élément. Le dessin le tient à jour.
    pub(crate) plan: Arc<Plan>,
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
            vue: vue_vide(),
            genre: Genre::default(),
            selection: Selection::default(),
            attendu: None,
            cree: None,
            tri: s.tri,
            caches,
            filtre: String::new(),
            affichage: s.affichage,
            groupe: s.groupe,
            tri_a_verifier: true,
            plan: Arc::default(),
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

    fn tranches(&self) -> usize {
        if self.vue.groupes.titres() > 0 {
            self.affichage.tranches()
        } else {
            1
        }
    }

    fn planifie(&mut self, colonnes: usize) {
        let groupes = Arc::clone(&self.vue.groupes);
        let n = self.vue.liste.len();
        self.plan = Arc::new(Plan::new(groupes, n, colonnes, self.tranches()));
    }

    /// Suit la largeur de la fenêtre et la vue choisie, en gardant l'élément actif à l'écran.
    pub(crate) fn ajuste(&mut self, colonnes: usize) {
        if self.plan.forme() != (colonnes, self.tranches()) {
            self.planifie(colonnes);
            self.defile_a(self.rang_actif().unwrap_or(0), ScrollStrategy::Center);
        }
    }

    /// Hauteur d'une ligne du plan.
    pub(crate) fn hauteur(&self) -> f32 {
        self.affichage.case().1 / self.plan.forme().1.max(1) as f32
    }

    pub(crate) fn defile_a(&self, rang: usize, comment: ScrollStrategy) {
        // Le premier élément amène son titre avec lui.
        let ligne = if rang > 0 { self.plan.ligne(rang) } else { 0 };
        let tranches = self.plan.forme().1;
        let mut etat = self.defilement.0.borrow_mut();
        let vue = etat.base_handle.bounds().size.height;
        if tranches < 2 || vue <= px(0.0) {
            drop(etat);
            return self.defilement.scroll_to_item(ligne, comment);
        }
        // La liste de GPUI ne sait montrer qu'une ligne : ici la rangée en compte plusieurs.
        let h = px(self.hauteur());
        let haut = h * ligne as f32;
        let bas = h * (self.plan.ligne(rang) + tranches) as f32;
        let ici = etat.base_handle.offset();
        let y = match comment {
            ScrollStrategy::Center => (haut + bas - vue) / 2.0,
            ScrollStrategy::Nearest => (-ici.y).max(bas - vue).min(haut),
            _ => haut,
        };
        let fin = (h * self.plan.lignes() as f32 - vue).max(px(0.0));
        etat.deferred_scroll_to_item = None;
        etat.base_handle
            .set_offset(point(ici.x, -y.clamp(px(0.0), fin)));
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
        self.planifie(self.plan.forme().0);
        if self.vue.etat != Etat::EnCours && std::mem::take(&mut self.tri_a_verifier) {
            let connue = |p| self.genre.colonnes().iter().any(|c| c.2 == p);
            if matches!(self.tri.cle, CleDeTri::Propriete(p) if !connue(p)) {
                self.tri = Tri::default();
                if let Some(d) = &self.dossier {
                    d.trie(self.tri);
                }
            }
        }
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
            etat: Etat::Pret,
            ..vue_vide()
        });
    }

    /// Ouvre le lieu actuel, sous un numéro neuf.
    pub(crate) fn charge(&mut self, numero: u64, envoi: &Sender<Nouvelle>, poste: &Poste) {
        self.ouverture = numero;
        self.charge = true;
        self.dossier = None;
        self.selection = Selection::default();
        self.filtre.clear();
        self.cree = None;
        self.message = None;
        self.frappe.0.clear();
        self.vue = vue_vide();
        self.tri_a_verifier = true;
        self.planifie(self.plan.forme().0);
        self.defilement.scroll_to_item(0, ScrollStrategy::Top);
        let source = match self.lieux.actuel() {
            Lieu::CePc => {
                self.montre_ce_pc(poste);
                return lit_les_disques(envoi);
            }
            Lieu::Dossier(p) => p.clone().into(),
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

fn vue_vide() -> Vue {
    Vue {
        liste: Arc::default(),
        groupes: Arc::default(),
        etat: Etat::EnCours,
        a_lire: 0,
    }
}

/// Le dossier personnel, puis les épingles de l'Explorateur. Les dossiers habituels, s'il n'y en a
/// aucune.
pub(crate) fn acces() -> Nouvelle {
    let mut v: Vec<_> = lieux::dossiers_personnels()
        .into_iter()
        .map(|(nom, chemin)| Acces {
            nom,
            chemin,
            epingle: false,
        })
        .collect();
    let epingles = hote::epingles(&hote::programme()).unwrap_or_default();
    let epingles: Vec<_> = epingles
        .into_iter()
        .filter_map(|e| match e.adresse {
            Some(Adresse::Disque(p)) => Some(Acces {
                nom: e.nom.into(),
                chemin: PathBuf::from(&*p),
                epingle: true,
            }),
            _ => None,
        })
        .collect();
    if !epingles.is_empty() {
        v.truncate(1);
        v.extend(epingles);
    }
    Nouvelle::Acces(v)
}
