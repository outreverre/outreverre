//! Groupes d'une liste triée : ils suivent la clé du tri.

use std::sync::Arc;

use crate::{
    entree::{Cle, Entree, Propriete, Valeur},
    liste::{Id, Liste},
};

const JOUR: i64 = 864_000_000_000;
const MINUTE: u64 = 600_000_000;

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
    /// La valeur elle-même : un artiste, une année.
    Texte(Box<str>),
    /// Le fichier n'a pas cette propriété, ou elle reste à lire.
    SansValeur,
    /// Moins d'une minute.
    TresCourt,
    /// Moins de 5 minutes.
    Court,
    /// Moins de 30 minutes.
    Long,
    /// Moins d'une heure.
    TresLong,
    UneHeure,
}

/// Année d'une date en centaines de nanosecondes depuis 1601.
fn annee(date: i64) -> i64 {
    // 1601 ouvre une période grégorienne de 400 ans, dont les siècles et les cycles sont réguliers.
    let j = date.div_euclid(JOUR);
    let (periodes, j) = (j.div_euclid(146_097), j.rem_euclid(146_097));
    let siecle = (j / 36_524).min(3);
    let j = j - siecle * 36_524;
    let cycle = j / 1461;
    let an = ((j - cycle * 1461) / 365).min(3);
    1601 + periodes * 400 + siecle * 100 + cycle * 4 + an
}

fn propriete(p: Propriete, v: Option<&Valeur>, decalage: i64) -> Groupe {
    let Some(v) = v.filter(|v| !v.cle.is_empty()) else {
        return Groupe::SansValeur;
    };
    match p {
        Propriete::PriseLe => match v.texte.parse::<i64>() {
            Ok(d) => Groupe::Texte(annee(d + decalage).to_string().into()),
            Err(_) => Groupe::SansValeur,
        },
        Propriete::Duree => match v.texte.parse::<u64>().map(|d| d / MINUTE) {
            Ok(0) => Groupe::TresCourt,
            Ok(1..5) => Groupe::Court,
            Ok(5..30) => Groupe::Long,
            Ok(30..60) => Groupe::TresLong,
            Ok(60..) => Groupe::UneHeure,
            Err(_) => Groupe::SansValeur,
        },
        _ => Groupe::Texte(v.texte.clone()),
    }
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
    fn de(e: &Entree, v: Option<&Valeur>, cle: Cle, maintenant: i64, decalage: i64) -> Self {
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
            Cle::Propriete(p) => propriete(p, v, decalage),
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

/// Une liste coupée en groupes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Groupes {
    debuts: Vec<(usize, Groupe)>,
    total: usize,
}

impl Groupes {
    /// `valeur` rend la propriété lue d'un élément, si le tri en demande une.
    #[must_use]
    pub fn new<'a>(
        l: &Liste,
        cle: Cle,
        valeur: impl Fn(Id) -> Option<&'a Valeur>,
        maintenant: i64,
        decalage: i64,
    ) -> Self {
        let mut v: Vec<(usize, Groupe)> = Vec::new();
        let mut derniere: &[u8] = &[];
        for (r, e) in (0..l.len()).filter_map(|r| Some((r, l.entree(r)?))) {
            let lue = l.id(r).and_then(&valeur);
            let g = Groupe::de(e, lue, cle, maintenant, decalage);
            let tri = lue.map_or([].as_slice(), |v| &v.cle);
            // « ABBA » et « Abba » se suivent sans ordre entre eux : un seul groupe.
            let meme = |x: &Groupe| {
                *x == g
                    || matches!((x, &g), (Groupe::Texte(_), Groupe::Texte(_))) && derniere == tri
            };
            if v.last().is_none_or(|(_, x)| !meme(x)) {
                v.push((r, g));
            }
            derniere = tri;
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
}

/// Ce que porte une ligne à l'écran.
#[derive(Debug, PartialEq, Eq)]
pub enum Ligne<'a> {
    /// Le titre, et le nombre d'éléments du groupe.
    Titre(&'a Groupe, usize),
    /// Une tranche d'une rangée d'éléments : le premier rang, le rang après le dernier, et le
    /// numéro de la tranche.
    Rangee(usize, usize, usize),
}

/// Où tombe chaque élément à l'écran, en lignes de même hauteur.
///
/// Une rangée de miniatures est plus haute qu'un titre : elle occupe plusieurs lignes.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    groupes: Arc<Groupes>,
    total: usize,
    colonnes: usize,
    tranches: usize,
    /// Première rangée de chaque groupe, titres non comptés, puis leur nombre total.
    rangees: Vec<usize>,
}

impl Plan {
    /// Place `total` éléments, `colonnes` par rangée, chaque rangée haute de `tranches` lignes.
    #[must_use]
    pub fn new(groupes: Arc<Groupes>, total: usize, colonnes: usize, tranches: usize) -> Self {
        let mut p = Self {
            groupes,
            total,
            colonnes: colonnes.max(1),
            tranches: tranches.max(1),
            rangees: vec![0],
        };
        let mut n = 0;
        for i in 0..p.groupes.debuts.len().max(1) {
            let (debut, fin) = p.bornes(i);
            n += (fin - debut).div_ceil(p.colonnes);
            p.rangees.push(n);
        }
        p
    }

    /// Premier rang d'un groupe, et le rang après son dernier. Sans groupe, tout est dans le 0.
    fn bornes(&self, i: usize) -> (usize, usize) {
        let debut = |i: usize| self.groupes.debuts.get(i).map(|g| g.0);
        (debut(i).unwrap_or(0), debut(i + 1).unwrap_or(self.total))
    }

    /// Éléments par rangée, et lignes par rangée.
    #[must_use]
    pub fn forme(&self) -> (usize, usize) {
        (self.colonnes, self.tranches)
    }

    fn rangee(&self, i: usize) -> usize {
        self.rangees.get(i).copied().unwrap_or(0)
    }

    /// Titres au-dessus des éléments du groupe `i`, le sien compris.
    fn titres(&self, i: usize) -> usize {
        (i + 1).min(self.groupes.titres())
    }

    #[must_use]
    pub fn lignes(&self) -> usize {
        self.rangees.last().copied().unwrap_or(0) * self.tranches + self.groupes.titres()
    }

    /// Le groupe d'un rang, sa rangée et sa colonne.
    fn place(&self, rang: usize) -> (usize, usize, usize) {
        let i = self.groupes.debuts.partition_point(|g| g.0 <= rang);
        let i = i.saturating_sub(1);
        let r = rang - self.bornes(i).0;
        let colonnes = self.colonnes.max(1);
        (i, self.rangee(i) + r / colonnes, r % colonnes)
    }

    /// Première ligne de la rangée d'un élément.
    #[must_use]
    pub fn ligne(&self, rang: usize) -> usize {
        let (i, rangee, _) = self.place(rang);
        rangee * self.tranches + self.titres(i)
    }

    /// L'élément `pas` rangées plus bas, ou plus haut, dans la même colonne si elle existe.
    #[must_use]
    pub fn voisin(&self, rang: usize, pas: isize) -> usize {
        let (_, rangee, colonne) = self.place(rang);
        let derniere = self.rangees.last().map_or(0, |n| n.saturating_sub(1));
        let but = rangee.saturating_add_signed(pas).min(derniere);
        let i = self
            .rangees
            .partition_point(|&r| r <= but)
            .saturating_sub(1);
        let (debut, fin) = self.bornes(i);
        (debut + (but - self.rangee(i)) * self.colonnes + colonne).min(fin.saturating_sub(1))
    }

    /// Ce que porte la ligne `n`.
    #[must_use]
    pub fn contenu(&self, n: usize) -> Ligne<'_> {
        // Les titres au-dessus de celui du groupe i sont au nombre de i.
        let sommet = |i: usize| self.rangee(i) * self.tranches + i;
        let (mut i, mut haut) = (0, self.groupes.debuts.len().max(1));
        while haut - i > 1 {
            let m = usize::midpoint(i, haut);
            if sommet(m) <= n {
                i = m;
            } else {
                haut = m;
            }
        }
        let (debut, fin) = self.bornes(i);
        let mut reste = n - sommet(i);
        if let Some((_, g)) = self.groupes.debuts.get(i) {
            if reste == 0 {
                return Ligne::Titre(g, fin - debut);
            }
            reste -= 1;
        }
        let premier = debut + reste / self.tranches.max(1) * self.colonnes;
        Ligne::Rangee(
            premier.min(fin),
            (premier + self.colonnes).min(fin),
            reste % self.tranches.max(1),
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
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
        /// Chaque ligne porte un titre ou une tranche de rangée, chaque élément a la sienne.
        #[test]
        fn lignes_et_rangs_se_repondent(
            v in prop::collection::vec(entree(), 0..60),
            t in tri(),
            colonnes in 1_usize..6,
            tranches in 1_usize..5,
            coupe: bool,
        ) {
            let mut m = Modele::new(t, true);
            v.into_iter().for_each(|e| m.ajoute(e));
            let l = m.liste();
            let g = Arc::new(if coupe {
                Groupes::new(&l, t.cle, |_| None, 0, 0)
            } else {
                Groupes::default()
            });
            let p = Plan::new(Arc::clone(&g), l.len(), colonnes, tranches);
            let (mut titres, mut rangs, mut compte) = (0, 0, 0);
            let mut rangees = Vec::new();
            for n in 0..p.lignes() {
                match p.contenu(n) {
                    Ligne::Titre(_, combien) => {
                        prop_assert_eq!(compte, rangs);
                        compte += combien;
                        titres += 1;
                    }
                    Ligne::Rangee(a, b, 0) => {
                        prop_assert!(a == rangs && a < b && b <= a + colonnes);
                        for r in a..b {
                            prop_assert_eq!(p.ligne(r), n);
                        }
                        rangees.push((a, b));
                        rangs = b;
                    }
                    Ligne::Rangee(a, b, tranche) => {
                        prop_assert!(tranche < tranches);
                        prop_assert_eq!(rangees.last(), Some(&(a, b)));
                        prop_assert_eq!(p.ligne(a) + tranche, n);
                    }
                }
            }
            prop_assert_eq!((titres, rangs), (g.titres(), l.len()));
            // D'une rangée à l'autre, la colonne reste, ou la dernière de la rangée.
            for (i, &(a, b)) in rangees.iter().enumerate() {
                for r in a..b {
                    let (c, d) = rangees.get(i + 1).copied().unwrap_or((a, b));
                    prop_assert_eq!(p.voisin(r, 1), (c + r - a).min(d - 1));
                    prop_assert_eq!(p.voisin(r, -1000), (r - a).min(rangees[0].1 - 1));
                }
            }
        }

        #[test]
        fn les_annees_se_suivent(an in 1601_i64..3000) {
            let bissextile = |a: i64| a % 4 == 0 && (a % 100 != 0 || a % 400 == 0);
            let debut: i64 = (1601..an).map(|a| 365 + i64::from(bissextile(a))).sum::<i64>() * JOUR;
            prop_assert_eq!(annee(debut), an);
            prop_assert_eq!(annee(debut - 1), an - 1);
        }
    }

    #[test]
    fn artistes_et_durees() {
        let cle = |p| Tri {
            cle: Cle::Propriete(p),
            ..Tri::default()
        };
        let groupes = |p, textes: &[&str]| {
            let mut m = Modele::new(cle(p), true);
            for (i, _) in textes.iter().enumerate() {
                m.ajoute(fichier(&format!("{i}")));
            }
            for (id, e) in m.manquantes() {
                let t = textes[e.nom.parse::<usize>().unwrap()];
                m.recoit(
                    id,
                    0,
                    Valeur {
                        texte: t.into(),
                        cle: t.to_lowercase().as_bytes().into(),
                    },
                );
            }
            let l = m.liste();
            let g = Groupes::new(&l, cle(p).cle, |id| m.valeur(id), 0, 0);
            g.debuts.into_iter().map(|(_, g)| g).collect::<Vec<_>>()
        };
        assert_eq!(
            groupes(Propriete::Artiste, &["ABBA", "", "Zaz", "Abba"]),
            [
                Groupe::Texte("ABBA".into()),
                Groupe::Texte("Zaz".into()),
                Groupe::SansValeur
            ]
        );
        assert_eq!(
            groupes(
                Propriete::Duree,
                &["0100000000", "2400000000", "99000000000"]
            ),
            [Groupe::TresCourt, Groupe::Court, Groupe::UneHeure]
        );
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
        let g = Groupes::new(&m.liste(), cle, |_| None, maintenant, decalage);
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
