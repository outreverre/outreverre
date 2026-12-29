//! Groupes d'une liste triée : ils suivent la clé du tri.

use crate::{
    entree::{Cle, Entree},
    liste::Liste,
};

const JOUR: i64 = 864_000_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Groupe {
    Dossiers,
    Lettre(char),
    Chiffres,
    AutresNoms,
    Aujourdhui,
    Hier,
    Semaine,
    Mois,
    Annee,
    PlusAncien,
    /// Date absente, ou dans le futur.
    DateInconnue,
    /// Extension en minuscules.
    Type(String),
    Vide,
    /// Moins de 1 Mo.
    Petit,
    /// Moins de 100 Mo.
    Moyen,
    /// Moins de 1 Go.
    Grand,
    Enorme,
}

/// Lettre de base, pour que « É » rejoigne « E » comme dans l'ordre de tri.
fn lettre(c: char) -> Option<char> {
    let c = c.to_lowercase().next()?;
    let c = match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'æ' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'œ' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ý' | 'ÿ' => 'y',
        c => c,
    };
    c.is_alphabetic()
        .then(|| c.to_uppercase().next().unwrap_or(c))
}

impl Groupe {
    /// `maintenant` et `decalage` sont en centaines de nanosecondes, comme les dates.
    fn de(e: &Entree, cle: Cle, maintenant: i64, decalage: i64) -> Self {
        if e.est_dossier() {
            return Self::Dossiers;
        }
        match cle {
            Cle::Nom => match e.nom.chars().next() {
                Some(c) if c.is_numeric() => Self::Chiffres,
                c => c.and_then(lettre).map_or(Self::AutresNoms, Self::Lettre),
            },
            Cle::Modifie => {
                let jour = |d: i64| (d + decalage).div_euclid(JOUR);
                match jour(maintenant) - jour(e.modifie) {
                    _ if e.modifie <= 0 => Self::DateInconnue,
                    ..0 => Self::DateInconnue,
                    0 => Self::Aujourdhui,
                    1 => Self::Hier,
                    2..7 => Self::Semaine,
                    7..30 => Self::Mois,
                    30..365 => Self::Annee,
                    365.. => Self::PlusAncien,
                }
            }
            Cle::Type => Self::Type(e.extension().to_ascii_lowercase()),
            Cle::Taille => match e.taille {
                0 => Self::Vide,
                1..0x10_0000 => Self::Petit,
                0x10_0000..0x640_0000 => Self::Moyen,
                0x640_0000..0x4000_0000 => Self::Grand,
                _ => Self::Enorme,
            },
        }
    }
}

/// Une liste coupée en groupes. Chaque titre occupe une ligne au-dessus du sien.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Groupes {
    debuts: Vec<(usize, Groupe)>,
    total: usize,
}

/// Ce que porte une ligne à l'écran.
#[derive(Debug, PartialEq, Eq)]
pub enum Ligne<'a> {
    /// Le titre, et le nombre d'éléments du groupe.
    Titre(&'a Groupe, usize),
    Rang(usize),
}

impl Groupes {
    #[must_use]
    pub fn new(l: &Liste, cle: Cle, maintenant: i64, decalage: i64) -> Self {
        let mut v: Vec<(usize, Groupe)> = Vec::new();
        for (r, e) in (0..l.len()).filter_map(|r| Some((r, l.entree(r)?))) {
            let g = Groupe::de(e, cle, maintenant, decalage);
            if v.last().is_none_or(|(_, x)| *x != g) {
                v.push((r, g));
            }
        }
        Self {
            debuts: v,
            total: l.len(),
        }
    }

    #[must_use]
    pub fn titres(&self) -> usize {
        self.debuts.len()
    }

    /// Ligne à l'écran d'un élément.
    #[must_use]
    pub fn ligne(&self, rang: usize) -> usize {
        rang + self.debuts.partition_point(|(debut, _)| *debut <= rang)
    }

    /// Ce que porte la ligne `n`.
    #[must_use]
    pub fn contenu(&self, n: usize) -> Ligne<'_> {
        // Le titre du groupe i se trouve à la ligne « début + i ».
        let (mut bas, mut haut) = (0, self.debuts.len());
        while bas < haut {
            let i = usize::midpoint(bas, haut);
            if self.debuts.get(i).is_some_and(|(debut, _)| debut + i <= n) {
                bas = i + 1;
            } else {
                haut = i;
            }
        }
        match bas
            .checked_sub(1)
            .and_then(|i| Some((i, self.debuts.get(i)?)))
        {
            Some((i, (debut, g))) if debut + i == n => {
                Ligne::Titre(g, self.debuts.get(bas).map_or(self.total, |s| s.0) - debut)
            }
            _ => Ligne::Rang(n - bas),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        entree::{
            Tri,
            tests::{entree, fichier, tri},
        },
        liste::Modele,
    };
    use proptest::prelude::*;

    proptest! {
        /// Chaque ligne porte un titre ou un élément, chaque élément a la sienne.
        #[test]
        fn lignes_et_rangs_se_repondent(v in prop::collection::vec(entree(), 0..60), t in tri()) {
            let mut m = Modele::new(t, true);
            v.into_iter().for_each(|e| m.ajoute(e));
            let l = m.liste();
            let g = Groupes::new(&l, t.cle, 0, 0);
            let mut titres = 0;
            let mut rangs = 0;
            for n in 0..l.len() + g.titres() {
                match g.contenu(n) {
                    Ligne::Titre(..) => titres += 1,
                    Ligne::Rang(r) => {
                        prop_assert_eq!(r, rangs);
                        prop_assert_eq!(g.ligne(r), n);
                        rangs += 1;
                    }
                }
            }
            prop_assert_eq!((titres, rangs), (g.titres(), l.len()));
        }
    }

    fn groupes(v: Vec<Entree>, cle: Cle, maintenant: i64, decalage: i64) -> Vec<Groupe> {
        let mut m = Modele::new(
            Tri {
                cle,
                ..Tri::default()
            },
            true,
        );
        v.into_iter().for_each(|e| m.ajoute(e));
        let g = Groupes::new(&m.liste(), cle, maintenant, decalage);
        g.debuts.into_iter().map(|(_, g)| g).collect()
    }

    #[test]
    fn dates_en_jours_locaux() {
        let h = JOUR / 24;
        let maintenant = 1000 * JOUR + h / 2;
        let date = |i: i64| Entree {
            modifie: maintenant - i,
            ..fichier(&format!("{i}"))
        };
        let v = || vec![date(h), date(20 * JOUR), date(0)];
        // Il est 0 h 30 : une heure plus tôt, c'était hier. À l'heure de Paris, il est 1 h 30.
        let (a, b) = (Groupe::Aujourdhui, Groupe::Hier);
        assert_eq!(
            groupes(v(), Cle::Modifie, maintenant, 0),
            [Groupe::Mois, b, a.clone()]
        );
        assert_eq!(groupes(v(), Cle::Modifie, maintenant, h), [Groupe::Mois, a]);
    }

    #[test]
    fn noms_et_tailles() {
        let noms = ["2.txt", "abc", "Été", "eux"].map(fichier).to_vec();
        let mut g = groupes(noms, Cle::Nom, 0, 0);
        g.dedup();
        assert!(g.contains(&Groupe::Chiffres) && g.contains(&Groupe::Lettre('E')));
        assert!(!g.contains(&Groupe::Lettre('É')));
        let taille = |t: u64| Entree {
            taille: t,
            ..fichier(&t.to_string())
        };
        let v = [0, 5, 2 << 20, 2 << 30].map(taille).to_vec();
        assert_eq!(
            groupes(v, Cle::Taille, 0, 0),
            [Groupe::Vide, Groupe::Petit, Groupe::Moyen, Groupe::Enorme]
        );
    }
}
