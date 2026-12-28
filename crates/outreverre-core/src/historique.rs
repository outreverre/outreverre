//! Précédent et suivant, comme dans un navigateur.

/// Lieux visités par un onglet. Il y en a toujours un d'actuel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Historique<T> {
    avant: Vec<T>,
    actuel: T,
    apres: Vec<T>,
}

impl<T: PartialEq> Historique<T> {
    pub fn new(depart: T) -> Self {
        Self {
            avant: Vec::new(),
            actuel: depart,
            apres: Vec::new(),
        }
    }

    pub fn actuel(&self) -> &T {
        &self.actuel
    }

    /// Va ailleurs. Aller là où l'on est déjà ne compte pas.
    pub fn va(&mut self, lieu: T) {
        if lieu != self.actuel {
            self.avant.push(std::mem::replace(&mut self.actuel, lieu));
            self.apres.clear();
        }
    }

    pub fn precedent(&mut self) -> bool {
        let Some(lieu) = self.avant.pop() else {
            return false;
        };
        self.apres.push(std::mem::replace(&mut self.actuel, lieu));
        true
    }

    pub fn suivant(&mut self) -> bool {
        let Some(lieu) = self.apres.pop() else {
            return false;
        };
        self.avant.push(std::mem::replace(&mut self.actuel, lieu));
        true
    }

    #[must_use]
    pub fn a_un_precedent(&self) -> bool {
        !self.avant.is_empty()
    }

    #[must_use]
    pub fn a_un_suivant(&self) -> bool {
        !self.apres.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::Historique;

    #[test]
    fn aller_et_retour() {
        let mut h = Historique::new(1);
        assert!(!h.precedent());
        h.va(2);
        h.va(2);
        h.va(3);
        assert!(h.precedent() && h.precedent());
        assert_eq!(*h.actuel(), 1);
        assert!(h.suivant());
        assert_eq!(*h.actuel(), 2);
        h.va(4);
        assert!(!h.a_un_suivant() && h.a_un_precedent());
    }
}
