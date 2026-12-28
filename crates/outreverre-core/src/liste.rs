//! Le contenu d'un dossier.
//!
//! [`Modele`] vit sur le fil de lecture, où il trie et filtre. Il produit des [`Liste`] immuables,
//! que le fil d'interface échange sans jamais attendre un tri.

use std::{collections::HashMap, sync::Arc};

use crate::entree::{Entree, Tri};

/// Identité d'un élément, stable tant que son dossier reste ouvert, même après un renommage.
pub type Id = u32;

const ABSENT: u32 = u32::MAX;

/// Une photographie triée et filtrée du dossier.
#[derive(Debug, Clone, Default)]
pub struct Liste {
    lignes: Vec<(Id, Arc<Entree>)>,
    /// Position de chaque identité, ou `ABSENT`.
    rangs: Vec<u32>,
    /// Nombre d'éléments du dossier, y compris ceux que le filtre écarte.
    pub total: usize,
}

impl Liste {
    #[must_use]
    pub fn len(&self) -> usize {
        self.lignes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lignes.is_empty()
    }

    #[must_use]
    pub fn entree(&self, rang: usize) -> Option<&Arc<Entree>> {
        self.lignes.get(rang).map(|(_, e)| e)
    }

    #[must_use]
    pub fn id(&self, rang: usize) -> Option<Id> {
        self.lignes.get(rang).map(|(id, _)| *id)
    }

    #[must_use]
    pub fn rang(&self, id: Id) -> Option<usize> {
        self.rangs
            .get(id as usize)
            .filter(|&&r| r != ABSENT)
            .map(|&r| r as usize)
    }

    /// Premier élément dont le nom commence par `debut`, à partir de `depuis`, en bouclant.
    #[must_use]
    pub fn cherche(&self, debut: &str, depuis: usize) -> Option<usize> {
        let voulu: Vec<char> = debut.chars().flat_map(char::to_lowercase).collect();
        let n = self.len();
        (0..n).map(|i| (depuis + i) % n).find(|&i| {
            self.entree(i).is_some_and(|e| {
                let mut nom = e.nom.chars().flat_map(char::to_lowercase);
                voulu.iter().all(|&c| nom.next() == Some(c))
            })
        })
    }
}

/// Ce que Windows signale dans un dossier ouvert.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Changement {
    /// Créé ou modifié : l'état fait foi, donc un doublon est sans effet.
    Present(Entree),
    Absent(Box<str>),
    Renomme(Box<str>, Entree),
}

#[derive(Debug, Default)]
pub struct Modele {
    /// Rangé par identité. Une place vide est un élément disparu.
    entrees: Vec<Option<Arc<Entree>>>,
    par_nom: HashMap<Box<str>, Id>,
    /// Dernier ordre calculé, presque trié : le tri suivant en profite.
    ordre: Vec<Id>,
    tri: Tri,
    filtre: String,
    caches: bool,
}

impl Modele {
    #[must_use]
    pub fn new(tri: Tri, caches: bool) -> Self {
        Self {
            tri,
            caches,
            ..Self::default()
        }
    }

    pub fn trie(&mut self, tri: Tri) {
        self.tri = tri;
    }

    /// Ne garde que les noms qui contiennent `filtre`, casse ignorée.
    pub fn filtre(&mut self, filtre: &str) {
        self.filtre = filtre.to_lowercase();
    }

    pub fn montre_les_caches(&mut self, oui: bool) {
        self.caches = oui;
    }

    pub fn ajoute(&mut self, e: Entree) {
        if let Some(&id) = self.par_nom.get(&e.nom) {
            if let Some(place) = self.entrees.get_mut(id as usize) {
                *place = Some(Arc::new(e));
            }
            return;
        }
        let Ok(id) = Id::try_from(self.entrees.len()) else {
            return;
        };
        self.par_nom.insert(e.nom.clone(), id);
        self.entrees.push(Some(Arc::new(e)));
        self.ordre.push(id);
    }

    pub fn applique(&mut self, c: Changement) {
        match c {
            Changement::Present(e) => self.ajoute(e),
            Changement::Absent(nom) => {
                if let Some(id) = self.par_nom.remove(&nom)
                    && let Some(place) = self.entrees.get_mut(id as usize)
                {
                    *place = None;
                }
            }
            Changement::Renomme(ancien, e) => {
                if ancien == e.nom {
                    return self.ajoute(e);
                }
                // Le nouveau nom peut remplacer un élément existant.
                self.applique(Changement::Absent(e.nom.clone()));
                match self.par_nom.remove(&ancien) {
                    Some(id) => {
                        self.par_nom.insert(e.nom.clone(), id);
                        if let Some(place) = self.entrees.get_mut(id as usize) {
                            *place = Some(Arc::new(e));
                        }
                    }
                    None => self.ajoute(e),
                }
            }
        }
    }

    /// Repart d'une lecture complète, en gardant les identités des noms déjà connus.
    pub fn remplace(&mut self, nouvelles: Vec<Entree>) {
        let restants: std::collections::HashSet<&str> = nouvelles.iter().map(|e| &*e.nom).collect();
        let partis: Vec<Box<str>> = self
            .par_nom
            .keys()
            .filter(|n| !restants.contains(&***n))
            .cloned()
            .collect();
        for nom in partis {
            self.applique(Changement::Absent(nom));
        }
        for e in nouvelles {
            self.ajoute(e);
        }
    }

    /// Trie, filtre et photographie.
    pub fn liste(&mut self) -> Liste {
        let entrees = &self.entrees;
        let prends = |id: Id| entrees.get(id as usize).and_then(Option::as_ref);
        self.ordre.retain(|&id| prends(id).is_some());
        let tri = self.tri;
        self.ordre.sort_by(|&a, &b| match (prends(a), prends(b)) {
            (Some(a), Some(b)) => tri.compare(a, b),
            (a, b) => a.is_some().cmp(&b.is_some()),
        });
        let mut rangs = vec![ABSENT; self.entrees.len()];
        let mut lignes = Vec::with_capacity(self.ordre.len());
        for &id in &self.ordre {
            let Some(e) = prends(id) else { continue };
            if (!self.caches && e.est_cache())
                || (!self.filtre.is_empty() && !e.nom.to_lowercase().contains(&self.filtre))
            {
                continue;
            }
            if let Some(r) = rangs.get_mut(id as usize) {
                *r = u32::try_from(lignes.len()).unwrap_or(ABSENT);
            }
            lignes.push((id, Arc::clone(e)));
        }
        Liste {
            lignes,
            rangs,
            total: self.ordre.len(),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::entree::tests::{entree, fichier, tri};
    use proptest::prelude::*;
    use std::collections::BTreeMap;

    fn noms(l: &Liste) -> Vec<&str> {
        (0..l.len()).map(|i| &*l.entree(i).unwrap().nom).collect()
    }

    #[test]
    fn un_renommage_garde_l_identite() {
        let mut m = Modele::default();
        m.ajoute(fichier("a"));
        m.ajoute(fichier("b"));
        let id = m.liste().id(0).unwrap();
        m.applique(Changement::Renomme("a".into(), fichier("z")));
        let l = m.liste();
        assert_eq!(noms(&l), ["b", "z"]);
        assert_eq!(l.rang(id), Some(1));
    }

    #[test]
    fn filtre_et_elements_caches() {
        let mut m = Modele::default();
        m.ajoute(fichier("Été.txt"));
        m.ajoute(fichier("hiver.txt"));
        m.ajoute(Entree {
            attributs: 0x2,
            ..fichier("été caché")
        });
        m.filtre("ÉTÉ");
        assert_eq!(noms(&m.liste()), ["Été.txt"]);
        m.montre_les_caches(true);
        assert_eq!(m.liste().len(), 2);
        assert_eq!(m.liste().total, 3);
    }

    #[test]
    fn recherche_au_clavier_en_bouclant() {
        let mut m = Modele::default();
        for n in ["alpha", "bêta", "Bravo"] {
            m.ajoute(fichier(n));
        }
        let l = m.liste();
        let ou = |d: &str, i| {
            l.cherche(d, i)
                .and_then(|r| l.entree(r))
                .unwrap()
                .nom
                .clone()
        };
        assert_eq!(&*ou("b", 2), "bêta");
        assert_eq!(&*ou("BR", 0), "Bravo");
        assert_eq!(&*ou("a", 2), "alpha");
        assert_eq!(l.cherche("z", 0), None);
        assert_eq!(Liste::default().cherche("a", 0), None);
    }

    fn changement() -> impl Strategy<Value = Changement> {
        prop_oneof![
            entree().prop_map(Changement::Present),
            entree().prop_map(|e| Changement::Absent(e.nom)),
            (entree(), entree()).prop_map(|(a, b)| Changement::Renomme(a.nom, b)),
        ]
    }

    proptest! {
        /// Après n'importe quelle rafale, la vue est celle d'un modèle naïf relu en entier.
        #[test]
        fn la_vue_reste_exacte(
            debut in prop::collection::vec(entree(), 0..15),
            rafale in prop::collection::vec(changement(), 0..40),
            t in tri(),
            caches: bool,
        ) {
            let mut m = Modele::new(t, caches);
            let mut naif = BTreeMap::new();
            for e in debut {
                naif.insert(e.nom.clone(), e.clone());
                m.ajoute(e);
            }
            let _ = m.liste();
            for c in rafale {
                match c.clone() {
                    Changement::Present(e) => { naif.insert(e.nom.clone(), e); }
                    Changement::Absent(n) => { naif.remove(&n); }
                    Changement::Renomme(a, e) => {
                        naif.remove(&a);
                        naif.insert(e.nom.clone(), e);
                    }
                }
                m.applique(c);
            }
            let mut voulu: Vec<_> = naif.into_values().filter(|e| caches || !e.est_cache()).collect();
            voulu.sort_by(|a, b| t.compare(a, b));
            let l = m.liste();
            let vu: Vec<Entree> = (0..l.len()).map(|i| (**l.entree(i).unwrap()).clone()).collect();
            prop_assert_eq!(vu, voulu);
            for i in 0..l.len() {
                prop_assert_eq!(l.rang(l.id(i).unwrap()), Some(i));
            }
        }

        #[test]
        fn relire_garde_les_identites(
            a in prop::collection::vec(entree(), 0..15),
            b in prop::collection::vec(entree(), 0..15),
        ) {
            let mut m = Modele::new(Tri::default(), true);
            a.into_iter().for_each(|e| m.ajoute(e));
            let avant = m.liste();
            m.remplace(b.clone());
            let apres = m.liste();
            for i in 0..apres.len() {
                let nom = &apres.entree(i).unwrap().nom;
                if let Some(j) = (0..avant.len()).find(|&j| avant.entree(j).unwrap().nom == *nom) {
                    prop_assert_eq!(avant.id(j), apres.id(i));
                }
            }
            let mut voulu: Vec<_> = b.into_iter().map(|e| e.nom).collect();
            voulu.sort();
            voulu.dedup();
            prop_assert_eq!(apres.len(), voulu.len());
        }
    }
}
