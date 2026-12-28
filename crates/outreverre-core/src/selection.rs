//! La sélection, au clavier et à la souris, avec les habitudes de Windows.

use std::collections::HashSet;

use crate::liste::{Id, Liste};

/// Éléments choisis, élément actif et point de départ des sélections étendues.
///
/// Elle retient des identités, pas des positions : trier ou voir arriver un fichier ne la change pas.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    choisis: HashSet<Id>,
    actif: Option<Id>,
    ancre: Option<Id>,
}

impl Selection {
    #[must_use]
    pub fn contient(&self, id: Id) -> bool {
        self.choisis.contains(&id)
    }

    #[must_use]
    pub fn actif(&self) -> Option<Id> {
        self.actif
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.choisis.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.choisis.is_empty()
    }

    pub fn vide(&mut self) {
        self.choisis.clear();
    }

    /// Clic simple, ou flèche : un seul élément.
    pub fn seul(&mut self, l: &Liste, rang: usize) {
        let Some(id) = l.id(rang) else { return };
        self.choisis.clear();
        self.choisis.insert(id);
        self.actif = Some(id);
        self.ancre = Some(id);
    }

    /// `Ctrl` et clic : ajoute ou retire.
    pub fn bascule(&mut self, l: &Liste, rang: usize) {
        let Some(id) = l.id(rang) else { return };
        if !self.choisis.remove(&id) {
            self.choisis.insert(id);
        }
        self.actif = Some(id);
        self.ancre = Some(id);
    }

    /// `Ctrl` et flèche : déplace l'élément actif sans toucher à la sélection.
    pub fn deplace(&mut self, l: &Liste, rang: usize) {
        if let Some(id) = l.id(rang) {
            self.actif = Some(id);
        }
    }

    /// `Maj` : de l'ancre jusqu'ici. Remplace la sélection.
    pub fn etend(&mut self, l: &Liste, rang: usize) {
        let Some(id) = l.id(rang) else { return };
        let depart = self.ancre.and_then(|a| l.rang(a)).unwrap_or(0);
        self.ancre = l.id(depart);
        self.choisis.clear();
        self.choisis
            .extend((depart.min(rang)..=depart.max(rang)).filter_map(|r| l.id(r)));
        self.actif = Some(id);
    }

    pub fn tout(&mut self, l: &Liste) {
        self.choisis = (0..l.len()).filter_map(|r| l.id(r)).collect();
        self.actif = self.actif.or_else(|| l.id(0));
    }

    /// Oublie ce qui n'est plus visible. `avant` sert à choisir le voisin de l'élément disparu.
    pub fn suit(&mut self, avant: &Liste, apres: &Liste) {
        self.choisis.retain(|&id| apres.rang(id).is_some());
        if let Some(id) = self.actif
            && apres.rang(id).is_none()
        {
            let rang = avant.rang(id).unwrap_or(0);
            self.actif = apres.id(rang.min(apres.len().saturating_sub(1)));
        }
        if self.ancre.is_some_and(|a| apres.rang(a).is_none()) {
            self.ancre = self.actif;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{
        entree::{Cle, Sens, Tri, tests::fichier},
        liste::{Changement, Modele},
    };
    use proptest::prelude::*;

    fn modele(n: usize) -> Modele {
        let mut m = Modele::default();
        (0..n).for_each(|i| m.ajoute(fichier(&format!("f{i}"))));
        m
    }

    #[test]
    fn etendre_part_toujours_de_l_ancre() {
        let l = modele(10).liste();
        let mut s = Selection::default();
        s.seul(&l, 5);
        s.etend(&l, 8);
        assert_eq!(s.len(), 4);
        s.etend(&l, 3);
        assert_eq!(s.len(), 3);
        assert!(!s.contient(l.id(8).unwrap()));
    }

    #[test]
    fn trier_ne_change_pas_la_selection() {
        let mut m = modele(10);
        let l = m.liste();
        let mut s = Selection::default();
        s.seul(&l, 2);
        s.bascule(&l, 7);
        let avant = s.clone();
        m.trie(Tri {
            cle: Cle::Nom,
            sens: Sens::Decroissant,
        });
        s.suit(&l, &m.liste());
        assert_eq!(s, avant);
    }

    #[test]
    fn un_element_disparu_laisse_la_place_a_son_voisin() {
        let mut m = modele(3);
        let l = m.liste();
        let mut s = Selection::default();
        s.seul(&l, 2);
        m.applique(Changement::Absent("f2".into()));
        let apres = m.liste();
        s.suit(&l, &apres);
        assert!(s.is_empty());
        assert_eq!(s.actif(), apres.id(1));
    }

    proptest! {
        /// Aucune suite de gestes ne laisse un élément invisible sélectionné ou actif.
        #[test]
        fn reste_dans_la_liste(gestes in prop::collection::vec((0_u8..7, 0_usize..14), 0..40)) {
            let mut m = modele(12);
            let mut l = m.liste();
            let mut s = Selection::default();
            for (geste, r) in gestes {
                match geste {
                    0 => s.seul(&l, r),
                    1 => s.bascule(&l, r),
                    2 => s.etend(&l, r),
                    3 => s.deplace(&l, r),
                    4 => s.tout(&l),
                    5 => {
                        m.applique(Changement::Absent(format!("f{r}").into()));
                        let apres = m.liste();
                        s.suit(&l, &apres);
                        l = apres;
                    }
                    _ => s.vide(),
                }
                prop_assert!(s.len() <= l.len());
                prop_assert!(s.actif().is_none_or(|a| l.rang(a).is_some()));
                prop_assert_eq!((0..l.len()).filter(|&i| s.contient(l.id(i).unwrap())).count(), s.len());
            }
        }
    }
}
