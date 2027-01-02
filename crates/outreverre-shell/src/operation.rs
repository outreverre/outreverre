//! Une opération sur le disque, vue de la fenêtre, et de quoi l'annuler.

use std::{
    fs::File,
    io::{self, Read, Write as _},
    os::windows::io::OwnedHandle,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use outreverre_ipc::{
    ecrit_texte,
    travail::{Consigne, Fin, Suite, Travail},
};

use crate::eleve;

/// Le programme de travail, à côté du programme en cours.
#[must_use]
pub fn programme() -> PathBuf {
    std::env::current_exe()
        .unwrap_or_default()
        .with_file_name("outreverre-travail.exe")
}

/// Une opération lancée. La lâcher ne l'arrête pas : elle finit seule, sans rien remplacer.
#[derive(Debug)]
pub struct Operation {
    vers: File,
}

impl Operation {
    /// Lance un travail. `previens` reçoit chaque nouvelle depuis un autre fil, jusqu'à la
    /// [dernière](Suite::derniere).
    ///
    /// # Errors
    /// Le programme ne démarre pas. Rien n'a été fait.
    pub fn lance(
        programme: &Path,
        journaux: &Path,
        travail: &Travail,
        previens: impl FnMut(Suite) + Send + 'static,
    ) -> io::Result<Self> {
        let mut e = Command::new(programme)
            .arg(journaux)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let (Some(vers), Some(de)) = (e.stdin.take(), e.stdout.take()) else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        let vers = OwnedHandle::from(vers).into();
        Self::suit(de, vers, travail, previens, move || {
            let _ = e.wait();
        })
    }

    /// Comme [`Self::lance`], avec les droits d'administrateur : Windows demande l'accord de
    /// l'utilisateur, devant `fenetre`. Sans `eleve`, avec les droits ordinaires, pour les essais.
    ///
    /// # Errors
    /// L'utilisateur refuse, ou le programme ne démarre pas. Rien n'a été fait.
    pub fn lance_eleve(
        programme: &Path,
        journaux: &Path,
        travail: &Travail,
        eleve: bool,
        fenetre: Option<isize>,
        previens: impl FnMut(Suite) + Send + 'static,
    ) -> io::Result<Self> {
        let journaux = journaux.to_str().ok_or(io::ErrorKind::InvalidInput)?;
        let mut r = eleve::lance(programme, eleve, fenetre)?;
        ecrit_texte(&mut r.vers, journaux)?;
        let (de, vers) = (r.de.try_clone()?, r.vers.try_clone()?);
        Self::suit(de, vers, travail, previens, move || r.attend_la_fin())
    }

    fn suit(
        mut de: impl Read + Send + 'static,
        mut vers: File,
        travail: &Travail,
        mut previens: impl FnMut(Suite) + Send + 'static,
        attend: impl FnOnce() + Send + 'static,
    ) -> io::Result<Self> {
        // Un message coupé est refusé en face : rien ne commence.
        travail.ecrit(&mut vers)?;
        std::thread::spawn(move || {
            loop {
                let s = Suite::lit(&mut de).unwrap_or_else(|_| {
                    Suite::Refus(
                        "L'opération s'est arrêtée avant la fin. Rien n'est perdu : elle peut \
                         être reprise."
                            .into(),
                    )
                });
                let fin = s.derniere();
                previens(s);
                if fin {
                    return attend();
                }
            }
        });
        Ok(Self { vers })
    }

    /// Une opération finie n'écoute plus : ce n'est pas une erreur.
    pub fn dit(&mut self, c: Consigne) {
        let _ = c.ecrit(&mut self.vers);
        let _ = self.vers.flush();
    }
}

/// Une chose faite, qui peut se défaire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fait {
    /// Se défait d'après son journal.
    Operation(String),
    /// Copiés ou créés. Se défait en les jetant.
    Crees(Vec<PathBuf>),
    /// Jetés : place d'avant, puis adresse dans la Corbeille. Se défait en les restaurant.
    Jetes(Vec<(PathBuf, PathBuf)>),
}

/// Ce qui s'annule et se rétablit, du plus ancien au plus récent.
#[derive(Debug, Default)]
pub struct Historique {
    faits: Vec<Fait>,
    defaits: Vec<Fait>,
}

/// Au-delà, les plus anciens s'oublient.
const RETENUS: usize = 100;

/// D'où vient une opération qui finit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origine {
    Neuve,
    Annulation,
    Retablissement,
}

impl Historique {
    /// Prend la dernière chose à défaire, ou à refaire.
    pub fn prends(&mut self, o: Origine) -> Option<Fait> {
        match o {
            Origine::Neuve => None,
            Origine::Annulation => self.faits.pop(),
            Origine::Retablissement => self.defaits.pop(),
        }
    }

    /// Y a-t-il quelque chose à défaire, ou à refaire ?
    #[must_use]
    pub fn peut(&self, o: Origine) -> bool {
        match o {
            Origine::Neuve => false,
            Origine::Annulation => !self.faits.is_empty(),
            Origine::Retablissement => !self.defaits.is_empty(),
        }
    }

    /// Range ce qui vient d'être fait. Une chose neuve rend caduc ce qui pouvait se rétablir.
    pub fn range(&mut self, o: Origine, f: Fait) {
        let pile = match o {
            Origine::Annulation => &mut self.defaits,
            Origine::Retablissement => &mut self.faits,
            Origine::Neuve => {
                self.defaits.clear();
                &mut self.faits
            }
        };
        pile.push(f);
        if pile.len() > RETENUS {
            pile.remove(0);
        }
    }

    /// Remet ce que [`Self::prends`] avait pris, quand rien n'a pu être fait.
    pub fn rends(&mut self, o: Origine, f: Fait) {
        match o {
            Origine::Neuve => {}
            Origine::Annulation => self.faits.push(f),
            Origine::Retablissement => self.defaits.push(f),
        }
    }
}

/// Ce qu'une opération finie laisse à défaire.
#[must_use]
pub fn a_retenir(f: &Fin) -> Option<Fait> {
    if !f.crees.is_empty() {
        Some(Fait::Crees(f.crees.iter().map(Into::into).collect()))
    } else if f.id.is_empty() || f.faits == 0 {
        None
    } else {
        Some(Fait::Operation(f.id.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annuler_retablir() {
        let mut h = Historique::default();
        let f = |n: &str| Fait::Operation(n.into());
        h.range(Origine::Neuve, f("a"));
        h.range(Origine::Neuve, f("b"));
        assert_eq!(h.prends(Origine::Annulation), Some(f("b")));
        h.range(Origine::Annulation, f("-b"));
        assert_eq!(h.prends(Origine::Retablissement), Some(f("-b")));
        h.range(Origine::Retablissement, f("b2"));
        assert_eq!(h.prends(Origine::Annulation), Some(f("b2")));
        h.range(Origine::Annulation, f("-b2"));
        // Du neuf : plus rien à rétablir, et l'ancien reste à annuler.
        h.range(Origine::Neuve, f("c"));
        assert_eq!(h.prends(Origine::Retablissement), None);
        assert_eq!(h.prends(Origine::Annulation), Some(f("c")));
        h.rends(Origine::Annulation, f("c"));
        assert_eq!(h.prends(Origine::Annulation), Some(f("c")));
        assert_eq!(h.prends(Origine::Annulation), Some(f("a")));
        assert_eq!(h.prends(Origine::Annulation), None);
    }
}
