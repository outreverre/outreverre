//! Annuler une opération terminée, d'après son journal. Annuler une annulation la rétablit.
//!
//! Rien ne s'efface pour de bon : ce qu'une copie a créé va à la Corbeille, avec ce qui y a été
//! ajouté depuis.

use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
};

use crate::{
    disque,
    journal::{Action, Genre, Nature, Note, Ordre, lit},
    moteur::{Bilan, Controle, Journal, Moteur, Reglages, Suivi},
};

/// Ce qu'il faut faire pour annuler.
#[derive(Debug)]
pub enum Annulation {
    /// Des éléments déplacés ou renommés, à remettre avec [`Retour::va`].
    Remettre(Retour),
    /// Des copies, à mettre à la Corbeille.
    Jeter {
        chemins: Vec<PathBuf>,
        /// Fichiers qu'une copie a remplacés : l'ancien contenu n'existe plus, on n'y touche pas.
        remplaces: usize,
    },
    /// Une suppression définitive.
    Impossible,
}

#[derive(Debug)]
pub struct Retour(Vec<Action>);

fn la(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

/// Lit une opération terminée. `id` vient de son [`Bilan`].
///
/// # Errors
/// Le journal n'existe plus, est abîmé, ou l'opération n'est pas finie.
pub fn annule(journaux: &Path, id: &str) -> io::Result<Annulation> {
    let mut t = Vec::new();
    Journal::seul(&mut OpenOptions::new())
        .open(journaux.join(format!("{id}.jnl")))?
        .read_to_end(&mut t)?;
    let mut notes = lit(&t).0.into_iter();
    let Some(Note::Debut { ordre, .. }) = notes.next() else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let mut gestes: Vec<(Action, bool)> = Vec::new();
    // Un geste prévu deux fois, après un conflit ou une coupure : le dernier prend la place du
    // premier. Noté plus tard, il tomberait sinon après la fermeture de son dossier.
    let mut derniers: HashMap<(PathBuf, u8), usize> = HashMap::new();
    let mut rangs: HashMap<u64, usize> = HashMap::new();
    let mut finie = false;
    for n in notes {
        match n {
            Note::Lot(premier, lot) => {
                for (r, a) in (premier..).zip(lot) {
                    let sorte = match a.nature {
                        Nature::Dossier => 1,
                        Nature::Rempli | Nature::Verse => 2,
                        _ => 0,
                    };
                    let i = *derniers
                        .entry((a.source.clone(), sorte))
                        .or_insert(gestes.len());
                    rangs.insert(r, i);
                    match gestes.get_mut(i) {
                        Some(g) => {
                            g.1 &= g.0.finale == a.finale;
                            g.0 = a;
                        }
                        None => gestes.push((a, false)),
                    }
                }
            }
            Note::Fait(r) => {
                if let Some(g) = rangs.get(&r).and_then(|i| gestes.get_mut(*i)) {
                    g.1 = true;
                }
            }
            Note::Fin => finie = true,
            Note::Debut { .. } | Note::Propre | Note::Pret => {}
        }
    }
    if !finie {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(match ordre.genre {
        Genre::Suppression => Annulation::Impossible,
        Genre::Copie => copies(&gestes),
        Genre::Deplacement | Genre::Renommage | Genre::Retour => {
            // Une coupure a pu faire perdre la note : le disque la remplace.
            let faits = gestes
                .into_iter()
                .filter(|(a, fait)| *fait || !la(&a.source) && la(&a.finale));
            let mut v: Vec<_> = faits.map(|(a, _)| inverse(a)).collect();
            v.reverse();
            Annulation::Remettre(Retour(v))
        }
    })
}

/// Le geste contraire. Deux fois, il redonne le premier.
fn inverse(a: Action) -> Action {
    Action {
        nature: match a.nature {
            Nature::Dossier => Nature::Rempli,
            Nature::Rempli | Nature::Verse => Nature::Dossier,
            n @ (Nature::Fichier | Nature::Lien | Nature::Renomme) => n,
        },
        source: a.finale,
        finale: a.source,
        remplace: false,
        habit: a.habit,
    }
}

fn copies(gestes: &[(Action, bool)]) -> Annulation {
    let (mut chemins, mut remplaces) = (Vec::<PathBuf>::new(), 0);
    let mut dossiers: Vec<&Path> = Vec::new();
    for (a, fait) in gestes {
        let copie = || {
            fs::symlink_metadata(&a.source)
                .is_ok_and(|m| m.is_file() && disque::deja_la(&m, &a.finale))
        };
        if matches!(a.nature, Nature::Rempli | Nature::Verse)
            || !(*fait || copie())
            || !la(&a.finale)
            || dossiers.last().is_some_and(|d| a.finale.starts_with(d))
        {
            continue;
        }
        if a.remplace {
            remplaces += 1;
            continue;
        }
        if a.nature == Nature::Dossier {
            dossiers.push(&a.finale);
        }
        chemins.push(disque::court(&a.finale));
    }
    Annulation::Jeter { chemins, remplaces }
}

impl Retour {
    /// Éléments concernés, dossiers compris.
    #[must_use]
    pub fn gestes(&self) -> usize {
        self.0.len()
    }

    /// Remet tout en place. L'identifiant du [`Bilan`] permet de rétablir.
    ///
    /// # Errors
    /// Le journal ne peut pas s'écrire. Une place reprise entre-temps est un conflit ordinaire.
    pub fn va(self, r: &Reglages, suivi: &mut dyn Suivi, controle: &Controle) -> io::Result<Bilan> {
        let ordre = Ordre {
            genre: Genre::Retour,
            sources: Vec::new(),
            vers: PathBuf::new(),
        };
        let (journal, id) = Journal::neuf(&r.journaux, &ordre)?;
        Moteur::new(journal, id, 0, HashMap::new(), r, suivi, controle).retourne(self.0)
    }
}
