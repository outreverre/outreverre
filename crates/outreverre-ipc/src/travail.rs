//! Entre une fenêtre et le programme qui écrit sur le disque.
//!
//! La fenêtre envoie un [`Travail`], puis des [`Consigne`]. Elle peut se fermer : le travail
//! continue, et ce qui demanderait une réponse est laissé de côté.

use std::io::{self, Read, Write};

use crate::{Jete, ecrit_texte, faux, lis, lit_texte};

/// Bien plus qu'une sélection réelle : au-delà, le message est faux.
const ELEMENTS_MAX: u32 = 1 << 22;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Travail {
    Copie {
        sources: Vec<String>,
        vers: String,
    },
    Deplace {
        sources: Vec<String>,
        vers: String,
    },
    /// Définitive : la fenêtre l'a fait confirmer.
    Supprime(Vec<String>),
    /// Chemin, puis nouveau nom.
    Renomme(Vec<(String, String)>),
    CreeDossier {
        parent: String,
        nom: String,
    },
    CreeFichier {
        parent: String,
        nom: String,
        contenu: Vec<u8>,
    },
    /// Défait l'opération qui porte cet identifiant.
    Annule(String),
    /// Finit ce qu'une coupure a laissé.
    Reprend,
    /// Laisse en l'état ce qu'une coupure a laissé.
    Oublie,
    /// Finit l'opération cédée qui porte cet identifiant.
    Poursuit(String),
    /// Met à la Corbeille. Seulement quand il y faut des droits : sinon la fenêtre s'en charge.
    Jette(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consigne {
    Pause(bool),
    Arrete,
    Reponse {
        choix: Reponse,
        /// Vaut aussi pour les questions du même genre qui suivront.
        pour_tous: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reponse {
    Remplace,
    LesDeux,
    Reessaie,
    Passe,
    /// Laisse la place à un programme qui a les droits d'administrateur.
    Cede,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Suite {
    /// Ce qu'il y a à faire, une fois compté.
    Total {
        octets: u64,
        elements: u64,
    },
    Avance {
        octets: u64,
        elements: u64,
    },
    /// La place est prise. Attend une réponse.
    Conflit {
        source: String,
        finale: String,
        remplacable: bool,
    },
    /// Attend une réponse.
    Echec {
        chemin: String,
        message: String,
        /// Avec les droits d'administrateur, cela passerait peut-être.
        droits: bool,
    },
    Fin(Fin),
    /// Rien n'a été fait.
    Refus(String),
    /// Ce qui reste à faire, avec les droits d'administrateur.
    Cede(Travail),
    /// Le sort de chaque élément, dans l'ordre.
    Jetes(Vec<Jete>),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Fin {
    /// Pour annuler. Vide s'il n'y a rien à annuler ainsi.
    pub id: String,
    pub faits: u64,
    pub passes: u64,
    pub echecs: u64,
    pub arretee: bool,
    /// Créés : l'annuler, c'est les mettre à la Corbeille.
    pub crees: Vec<String>,
    /// Pour annuler une copie : ces éléments vont à la Corbeille.
    pub a_jeter: Vec<String>,
    /// Fichiers remplacés par cette copie, qu'une annulation ne peut pas rendre.
    pub remplaces: u64,
}

fn textes(t: &mut Vec<u8>, v: &[String]) -> io::Result<()> {
    let n = u32::try_from(v.len()).unwrap_or(u32::MAX);
    if n > ELEMENTS_MAX {
        return Err(faux("trop d'éléments"));
    }
    t.extend(n.to_le_bytes());
    v.iter().try_for_each(|x| ecrit_texte(t, x))
}

fn lit_liste(r: &mut impl Read) -> io::Result<Vec<String>> {
    let n = u32::from_le_bytes(lis(r)?);
    if n > ELEMENTS_MAX {
        return Err(faux("trop d'éléments"));
    }
    (0..n).map(|_| lit_texte(r)).collect()
}

fn long(r: &mut impl Read) -> io::Result<u64> {
    lis(r).map(u64::from_le_bytes)
}

fn vrai(r: &mut impl Read) -> io::Result<bool> {
    match lis(r)? {
        [0] => Ok(false),
        [1] => Ok(true),
        _ => Err(faux("oui ou non")),
    }
}

fn envoie(w: &mut impl Write, t: &[u8]) -> io::Result<()> {
    w.write_all(t)?;
    w.flush()
}

impl Travail {
    /// # Errors
    /// Si le tuyau est fermé, ou le message trop long.
    pub fn ecrit(&self, w: &mut impl Write) -> io::Result<()> {
        let mut t = Vec::new();
        match self {
            Self::Copie { sources, vers } | Self::Deplace { sources, vers } => {
                t.push(u8::from(matches!(self, Self::Deplace { .. })));
                textes(&mut t, sources)?;
                ecrit_texte(&mut t, vers)?;
            }
            Self::Supprime(v) => {
                t.push(2);
                textes(&mut t, v)?;
            }
            Self::Renomme(v) => {
                t.push(3);
                let (a, b): (Vec<_>, Vec<_>) = v.iter().cloned().unzip();
                textes(&mut t, &a)?;
                textes(&mut t, &b)?;
            }
            Self::CreeDossier { parent, nom } => {
                t.push(4);
                ecrit_texte(&mut t, parent)?;
                ecrit_texte(&mut t, nom)?;
            }
            Self::CreeFichier {
                parent,
                nom,
                contenu,
            } => {
                t.push(5);
                ecrit_texte(&mut t, parent)?;
                ecrit_texte(&mut t, nom)?;
                let n = u32::try_from(contenu.len()).unwrap_or(u32::MAX);
                if n > MODELE_MAX {
                    return Err(faux("modèle trop gros"));
                }
                t.extend(n.to_le_bytes());
                t.extend(contenu);
            }
            Self::Annule(id) => {
                t.push(6);
                ecrit_texte(&mut t, id)?;
            }
            Self::Reprend => t.push(7),
            Self::Oublie => t.push(8),
            Self::Poursuit(id) => {
                t.push(9);
                ecrit_texte(&mut t, id)?;
            }
            Self::Jette(v) => {
                t.push(10);
                textes(&mut t, v)?;
            }
        }
        envoie(w, &t)
    }

    /// # Errors
    /// Si le tuyau est fermé, ou le message faux.
    pub fn lit(r: &mut impl Read) -> io::Result<Self> {
        Ok(match lis(r)? {
            [0] => Self::Copie {
                sources: lit_liste(r)?,
                vers: lit_texte(r)?,
            },
            [1] => Self::Deplace {
                sources: lit_liste(r)?,
                vers: lit_texte(r)?,
            },
            [2] => Self::Supprime(lit_liste(r)?),
            [3] => {
                let (a, b) = (lit_liste(r)?, lit_liste(r)?);
                if a.len() != b.len() {
                    return Err(faux("noms dépareillés"));
                }
                Self::Renomme(a.into_iter().zip(b).collect())
            }
            [4] => Self::CreeDossier {
                parent: lit_texte(r)?,
                nom: lit_texte(r)?,
            },
            [5] => {
                let (parent, nom) = (lit_texte(r)?, lit_texte(r)?);
                let n = u32::from_le_bytes(lis(r)?);
                if n > MODELE_MAX {
                    return Err(faux("modèle trop gros"));
                }
                let mut contenu = vec![0; n as usize];
                r.read_exact(&mut contenu)?;
                Self::CreeFichier {
                    parent,
                    nom,
                    contenu,
                }
            }
            [6] => Self::Annule(lit_texte(r)?),
            [7] => Self::Reprend,
            [8] => Self::Oublie,
            [9] => Self::Poursuit(lit_texte(r)?),
            [10] => Self::Jette(lit_liste(r)?),
            _ => return Err(faux("travail inconnu")),
        })
    }
}

/// Plus gros modèle de nouveau fichier.
const MODELE_MAX: u32 = 64 << 20;

impl Consigne {
    /// # Errors
    /// Si le tuyau est fermé.
    pub fn ecrit(self, w: &mut impl Write) -> io::Result<()> {
        let t = match self {
            Self::Pause(oui) => [0, u8::from(oui)],
            Self::Arrete => [1, 0],
            Self::Reponse { choix, pour_tous } => [2 + choix as u8, u8::from(pour_tous)],
        };
        envoie(w, &t)
    }

    /// # Errors
    /// Si le tuyau est fermé, ou le message faux.
    pub fn lit(r: &mut impl Read) -> io::Result<Self> {
        let [quoi] = lis(r)?;
        let oui = vrai(r)?;
        let reponse = |choix| Self::Reponse {
            choix,
            pour_tous: oui,
        };
        Ok(match quoi {
            0 => Self::Pause(oui),
            1 => Self::Arrete,
            2 => reponse(Reponse::Remplace),
            3 => reponse(Reponse::LesDeux),
            4 => reponse(Reponse::Reessaie),
            5 => reponse(Reponse::Passe),
            6 => reponse(Reponse::Cede),
            _ => return Err(faux("consigne inconnue")),
        })
    }
}

impl Suite {
    /// Le programme n'en dira pas plus.
    #[must_use]
    pub fn derniere(&self) -> bool {
        matches!(
            self,
            Self::Fin(_) | Self::Refus(_) | Self::Cede(_) | Self::Jetes(_)
        )
    }

    /// # Errors
    /// Si le tuyau est fermé, ou le message trop long.
    pub fn ecrit(&self, w: &mut impl Write) -> io::Result<()> {
        let mut t = Vec::new();
        match self {
            Self::Total { octets, elements } | Self::Avance { octets, elements } => {
                t.push(u8::from(matches!(self, Self::Avance { .. })));
                t.extend(octets.to_le_bytes());
                t.extend(elements.to_le_bytes());
            }
            Self::Conflit {
                source,
                finale,
                remplacable,
            } => {
                t.extend([2, u8::from(*remplacable)]);
                ecrit_texte(&mut t, source)?;
                ecrit_texte(&mut t, finale)?;
            }
            Self::Echec {
                chemin,
                message,
                droits,
            } => {
                t.extend([3, u8::from(*droits)]);
                ecrit_texte(&mut t, chemin)?;
                ecrit_texte(&mut t, message)?;
            }
            Self::Fin(f) => {
                t.extend([4, u8::from(f.arretee)]);
                ecrit_texte(&mut t, &f.id)?;
                for n in [f.faits, f.passes, f.echecs, f.remplaces] {
                    t.extend(n.to_le_bytes());
                }
                textes(&mut t, &f.crees)?;
                textes(&mut t, &f.a_jeter)?;
            }
            Self::Refus(m) => {
                t.push(5);
                ecrit_texte(&mut t, m)?;
            }
            Self::Cede(x) => {
                t.push(6);
                x.ecrit(&mut t)?;
            }
            Self::Jetes(v) => {
                t.push(7);
                let n = u32::try_from(v.len()).unwrap_or(u32::MAX);
                if n > ELEMENTS_MAX {
                    return Err(faux("trop d'éléments"));
                }
                t.extend(n.to_le_bytes());
                v.iter().try_for_each(|j| j.ecrit(&mut t))?;
            }
        }
        envoie(w, &t)
    }

    /// # Errors
    /// Si le tuyau est fermé, ou le message faux.
    pub fn lit(r: &mut impl Read) -> io::Result<Self> {
        Ok(match lis(r)? {
            [0] => Self::Total {
                octets: long(r)?,
                elements: long(r)?,
            },
            [1] => Self::Avance {
                octets: long(r)?,
                elements: long(r)?,
            },
            [2] => Self::Conflit {
                remplacable: vrai(r)?,
                source: lit_texte(r)?,
                finale: lit_texte(r)?,
            },
            [3] => Self::Echec {
                droits: vrai(r)?,
                chemin: lit_texte(r)?,
                message: lit_texte(r)?,
            },
            [4] => Self::Fin(Fin {
                arretee: vrai(r)?,
                id: lit_texte(r)?,
                faits: long(r)?,
                passes: long(r)?,
                echecs: long(r)?,
                remplaces: long(r)?,
                crees: lit_liste(r)?,
                a_jeter: lit_liste(r)?,
            }),
            [5] => Self::Refus(lit_texte(r)?),
            [6] => Self::Cede(Travail::lit(r)?),
            [7] => {
                let n = u32::from_le_bytes(lis(r)?);
                if n > ELEMENTS_MAX {
                    return Err(faux("trop d'éléments"));
                }
                Self::Jetes((0..n).map(|_| Jete::lit(r)).collect::<io::Result<_>>()?)
            }
            _ => return Err(faux("suite inconnue")),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn aller_et_retour() {
        let l = || vec!["C:\\é".to_owned(), String::new()];
        let mut t = Vec::new();
        let travaux = [
            Travail::Copie {
                sources: l(),
                vers: "v".into(),
            },
            Travail::Deplace {
                sources: l(),
                vers: "v".into(),
            },
            Travail::Supprime(l()),
            Travail::Renomme(vec![("a".into(), "b".into())]),
            Travail::CreeDossier {
                parent: "p".into(),
                nom: "n".into(),
            },
            Travail::CreeFichier {
                parent: "p".into(),
                nom: "n".into(),
                contenu: vec![1, 2],
            },
            Travail::Annule("x".into()),
            Travail::Reprend,
            Travail::Oublie,
            Travail::Poursuit("x".into()),
            Travail::Jette(l()),
        ];
        let oui_non = [false, true];
        let consignes: Vec<_> = oui_non
            .into_iter()
            .flat_map(|o| {
                [
                    Reponse::Remplace,
                    Reponse::LesDeux,
                    Reponse::Reessaie,
                    Reponse::Passe,
                    Reponse::Cede,
                ]
                .map(|choix| Consigne::Reponse {
                    choix,
                    pour_tous: o,
                })
                .into_iter()
                .chain([Consigne::Pause(o), Consigne::Arrete])
            })
            .collect();
        let suites = [
            Suite::Total {
                octets: 1,
                elements: 2,
            },
            Suite::Avance {
                octets: 3,
                elements: 4,
            },
            Suite::Conflit {
                source: "a".into(),
                finale: "b".into(),
                remplacable: true,
            },
            Suite::Echec {
                chemin: "a".into(),
                message: "b".into(),
                droits: true,
            },
            Suite::Fin(Fin {
                id: "i".into(),
                faits: 1,
                passes: 2,
                echecs: 3,
                arretee: true,
                crees: l(),
                a_jeter: l(),
                remplaces: 4,
            }),
            Suite::Refus("r".into()),
            Suite::Cede(Travail::Supprime(l())),
            Suite::Jetes(vec![
                Jete::Corbeille("c".into()),
                Jete::SansCorbeille,
                Jete::Erreur(-1),
            ]),
        ];
        travaux.iter().for_each(|x| x.ecrit(&mut t).unwrap());
        consignes.iter().for_each(|x| x.ecrit(&mut t).unwrap());
        suites.iter().for_each(|x| x.ecrit(&mut t).unwrap());
        let mut r = t.as_slice();
        for x in &travaux {
            assert_eq!(&Travail::lit(&mut r).unwrap(), x);
        }
        for x in &consignes {
            assert_eq!(&Consigne::lit(&mut r).unwrap(), x);
        }
        for x in &suites {
            assert_eq!(&Suite::lit(&mut r).unwrap(), x);
        }
        assert!(r.is_empty());
        // Un compte énorme ne réserve rien.
        assert!(Travail::lit(&mut [2, 255, 255, 255, 255].as_slice()).is_err());
    }
}
