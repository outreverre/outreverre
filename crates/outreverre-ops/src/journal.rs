//! Le journal d'une opération : ce qui va être fait, écrit avant de le faire.
//!
//! Un fichier par opération, qui ne fait que s'allonger. Chaque enregistrement porte sa longueur et
//! une empreinte : après une coupure, la fin abîmée s'ignore et le reste se lit.

use std::{ffi::OsString, path::PathBuf};

/// En-tête du fichier. Le dernier chiffre change avec le format.
pub const ENTETE: &[u8; 8] = b"outrjnl1";
/// Au-delà, un enregistrement est abîmé.
const PLUS: usize = 64 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Genre {
    Copie,
    Deplacement,
    /// Définitive.
    Suppression,
    Renommage,
    /// Annulation d'un déplacement ou d'un renommage : des gestes tout prévus.
    Retour,
}

/// Ce que demande l'utilisateur : ces éléments, dans ce dossier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ordre {
    pub genre: Genre,
    pub sources: Vec<PathBuf>,
    pub vers: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nature {
    /// Copie d'un fichier. Sa source s'efface ensuite si on déplace.
    Fichier,
    /// Lien symbolique ou jonction, recopié sans être suivi.
    Lien,
    /// Création d'un dossier.
    Dossier,
    /// Dossier rempli : ses dates, puis l'effacement de sa source vide si on déplace.
    Rempli,
    /// Dossier versé dans un autre qui existait. Sa source vide s'efface si on déplace.
    Verse,
    /// Changement de nom sur un même volume : tout ou rien.
    Renomme,
}

/// Dates et attributs d'un dossier. Notés avant de le vider : chaque départ change sa date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Habit {
    pub creation: u64,
    pub acces: u64,
    pub modification: u64,
    pub attributs: u32,
}

/// Un geste. Son rang dans le journal donne le nom de son fichier temporaire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub nature: Nature,
    pub source: PathBuf,
    pub finale: PathBuf,
    /// L'utilisateur a accepté de remplacer ce qui s'y trouve.
    pub remplace: bool,
    /// Pour un dossier créé puis rempli.
    pub habit: Option<Habit>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    Debut {
        id: String,
        ordre: Ordre,
    },
    /// Gestes prévus. Le premier porte ce rang.
    Lot(u64, Vec<Action>),
    Fait(u64),
    Fin,
    /// Après une coupure : les fichiers temporaires des gestes précédents sont effacés.
    Propre,
    /// Tous les gestes d'un retour sont notés. Avant elle, aucun n'est fait.
    Pret,
}

fn empreinte(t: &[u8]) -> u64 {
    t.iter().fold(0xcbf2_9ce4_8422_2325, |h, o| {
        (h ^ u64::from(*o)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(windows)]
fn unites(p: &std::ffi::OsStr) -> Vec<u16> {
    std::os::windows::ffi::OsStrExt::encode_wide(p).collect()
}

#[cfg(not(windows))]
fn unites(p: &std::ffi::OsStr) -> Vec<u16> {
    p.to_string_lossy().encode_utf16().collect()
}

#[cfg(windows)]
fn texte(u: &[u16]) -> OsString {
    std::os::windows::ffi::OsStringExt::from_wide(u)
}

#[cfg(not(windows))]
fn texte(u: &[u16]) -> OsString {
    String::from_utf16_lossy(u).into()
}

fn pose(t: &mut Vec<u8>, p: &std::ffi::OsStr) {
    let u = unites(p);
    t.extend((u.len() as u32).to_le_bytes());
    t.extend(u.into_iter().flat_map(u16::to_le_bytes));
}

struct Lecteur<'a>(&'a [u8]);

impl Lecteur<'_> {
    fn prends<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (t, reste) = self.0.split_first_chunk()?;
        self.0 = reste;
        Some(*t)
    }

    fn octet(&mut self) -> Option<u8> {
        self.prends::<1>().map(|[o]| o)
    }

    fn court(&mut self) -> Option<u32> {
        self.prends().map(u32::from_le_bytes)
    }

    fn long(&mut self) -> Option<u64> {
        self.prends().map(u64::from_le_bytes)
    }

    fn texte(&mut self) -> Option<OsString> {
        let n = usize::try_from(self.court()?).ok()?;
        let (t, reste) = self.0.split_at_checked(n.checked_mul(2)?)?;
        self.0 = reste;
        let u: Vec<u16> = t
            .as_chunks()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        Some(texte(&u))
    }

    fn suite<T>(&mut self, mut f: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        // Pas de réservation d'avance : le compte vient du fichier.
        (0..self.court()?).map(|_| f(self)).collect()
    }
}

impl Note {
    /// L'enregistrement complet, prêt à s'ajouter au fichier.
    #[must_use]
    pub fn code(&self) -> Vec<u8> {
        let mut t = Vec::new();
        match self {
            Self::Debut { id, ordre } => {
                t.push(0);
                pose(&mut t, id.as_ref());
                t.push(match ordre.genre {
                    Genre::Copie => 0,
                    Genre::Deplacement => 1,
                    Genre::Suppression => 2,
                    Genre::Renommage => 3,
                    Genre::Retour => 4,
                });
                pose(&mut t, ordre.vers.as_os_str());
                t.extend((ordre.sources.len() as u32).to_le_bytes());
                for s in &ordre.sources {
                    pose(&mut t, s.as_os_str());
                }
            }
            Self::Lot(rang, v) => {
                t.push(1);
                t.extend(rang.to_le_bytes());
                t.extend((v.len() as u32).to_le_bytes());
                for a in v {
                    t.push(match a.nature {
                        Nature::Fichier => 0,
                        Nature::Lien => 1,
                        Nature::Dossier => 2,
                        Nature::Rempli => 3,
                        Nature::Verse => 4,
                        Nature::Renomme => 5,
                    });
                    t.push(u8::from(a.remplace));
                    pose(&mut t, a.source.as_os_str());
                    pose(&mut t, a.finale.as_os_str());
                    t.push(u8::from(a.habit.is_some()));
                    if let Some(h) = a.habit {
                        for d in [h.creation, h.acces, h.modification] {
                            t.extend(d.to_le_bytes());
                        }
                        t.extend(h.attributs.to_le_bytes());
                    }
                }
            }
            Self::Fait(n) => {
                t.push(2);
                t.extend(n.to_le_bytes());
            }
            Self::Fin => t.push(3),
            Self::Propre => t.push(4),
            Self::Pret => t.push(5),
        }
        let mut r = (t.len() as u32).to_le_bytes().to_vec();
        r.extend(empreinte(&t).to_le_bytes());
        r.extend(t);
        r
    }

    fn decode(t: &[u8]) -> Option<Self> {
        let mut l = Lecteur(t);
        let n = match l.octet()? {
            0 => Self::Debut {
                id: l.texte()?.into_string().ok()?,
                ordre: Ordre {
                    genre: match l.octet()? {
                        0 => Genre::Copie,
                        1 => Genre::Deplacement,
                        2 => Genre::Suppression,
                        3 => Genre::Renommage,
                        4 => Genre::Retour,
                        _ => return None,
                    },
                    vers: l.texte()?.into(),
                    sources: l.suite(|l| l.texte().map(Into::into))?,
                },
            },
            1 => Self::Lot(
                l.long()?,
                l.suite(|l| {
                    Some(Action {
                        nature: match l.octet()? {
                            0 => Nature::Fichier,
                            1 => Nature::Lien,
                            2 => Nature::Dossier,
                            3 => Nature::Rempli,
                            4 => Nature::Verse,
                            5 => Nature::Renomme,
                            _ => return None,
                        },
                        remplace: l.octet()? == 1,
                        source: l.texte()?.into(),
                        finale: l.texte()?.into(),
                        habit: if l.octet()? == 1 {
                            Some(Habit {
                                creation: l.long()?,
                                acces: l.long()?,
                                modification: l.long()?,
                                attributs: l.court()?,
                            })
                        } else {
                            None
                        },
                    })
                })?,
            ),
            2 => Self::Fait(l.long()?),
            3 => Self::Fin,
            4 => Self::Propre,
            5 => Self::Pret,
            _ => return None,
        };
        l.0.is_empty().then_some(n)
    }
}

/// Lit un journal jusqu'au premier enregistrement abîmé. Rend aussi la longueur de la partie saine.
#[must_use]
pub fn lit(t: &[u8]) -> (Vec<Note>, usize) {
    let mut notes = Vec::new();
    let Some(corps) = t.strip_prefix(ENTETE) else {
        return (notes, 0);
    };
    let mut l = Lecteur(corps);
    let mut sain = ENTETE.len();
    loop {
        let suivant = (|| {
            let n = usize::try_from(l.court()?).ok().filter(|n| *n <= PLUS)?;
            let e = l.long()?;
            let (t, reste) = l.0.split_at_checked(n)?;
            l.0 = reste;
            (empreinte(t) == e).then(|| Note::decode(t)).flatten()
        })();
        let Some(n) = suivant else {
            return (notes, sain);
        };
        notes.push(n);
        sain = t.len() - l.0.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn chemin() -> impl Strategy<Value = PathBuf> {
        "[a-zé€𝄞 \\\\.]{0,12}".prop_map(PathBuf::from)
    }

    fn note() -> impl Strategy<Value = Note> {
        let nature = prop_oneof![
            Just(Nature::Fichier),
            Just(Nature::Lien),
            Just(Nature::Dossier),
            Just(Nature::Rempli),
            Just(Nature::Verse),
            Just(Nature::Renomme),
        ];
        let habit = prop::option::of(any::<(u64, u64, u64, u32)>().prop_map(
            |(creation, acces, modification, attributs)| Habit {
                creation,
                acces,
                modification,
                attributs,
            },
        ));
        let action = (nature, chemin(), chemin(), any::<bool>(), habit).prop_map(
            |(nature, source, finale, remplace, habit)| Action {
                habit,
                nature,
                source,
                finale,
                remplace,
            },
        );
        let genre = prop_oneof![
            Just(Genre::Copie),
            Just(Genre::Deplacement),
            Just(Genre::Suppression),
            Just(Genre::Renommage),
            Just(Genre::Retour),
        ];
        let ordre = (genre, prop::collection::vec(chemin(), 0..4), chemin()).prop_map(
            |(genre, sources, vers)| Ordre {
                genre,
                sources,
                vers,
            },
        );
        prop_oneof![
            ("[0-9a-f]{1,8}", ordre).prop_map(|(id, ordre)| Note::Debut { id, ordre }),
            (any::<u64>(), prop::collection::vec(action, 0..4)).prop_map(|(n, v)| Note::Lot(n, v)),
            any::<u64>().prop_map(Note::Fait),
            Just(Note::Fin),
            Just(Note::Propre),
            Just(Note::Pret),
        ]
    }

    fn fichier(v: &[Note]) -> Vec<u8> {
        let mut t = ENTETE.to_vec();
        t.extend(v.iter().flat_map(Note::code));
        t
    }

    proptest! {
        #[test]
        fn coupe_n_importe_ou(v in prop::collection::vec(note(), 0..6), ou in any::<prop::sample::Index>()) {
            let t = fichier(&v);
            prop_assert_eq!(lit(&t), (v.clone(), t.len()));
            let coupe = t.get(..ou.index(t.len() + 1)).unwrap_or_default();
            let (lu, sain) = lit(coupe);
            prop_assert_eq!(lu.as_slice(), v.get(..lu.len()).unwrap_or_default());
            prop_assert!(sain <= coupe.len());
            // La partie saine se relit à l'identique : on peut écrire à la suite.
            prop_assert_eq!(lit(coupe.get(..sain).unwrap_or_default()).0, lu);
        }

        #[test]
        fn un_octet_abime_ne_trompe_pas(v in prop::collection::vec(note(), 1..5), ou in any::<prop::sample::Index>(), x in 1_u8..) {
            let mut t = fichier(&v);
            let i = ou.index(t.len());
            if let Some(o) = t.get_mut(i) { *o ^= x; }
            let (lu, _) = lit(&t);
            prop_assert_eq!(lu.as_slice(), v.get(..lu.len()).unwrap_or_default());
            prop_assert!(lu.len() < v.len());
        }

        #[test]
        fn n_importe_quoi_ne_plante_pas(t in prop::collection::vec(any::<u8>(), 0..200)) {
            let mut f = ENTETE.to_vec();
            f.extend(&t);
            let _ = lit(&f);
            let _ = Note::decode(&t);
        }
    }
}
