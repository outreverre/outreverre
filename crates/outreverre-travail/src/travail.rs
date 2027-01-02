//! Un travail, du message reçu au bilan rendu.

use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::Duration,
};

use outreverre_ipc::travail::{Consigne, Fin, Reponse, Suite, Travail};
use outreverre_ops::{
    Annulation, Bilan, Choix, Conflit, Controle, Echec, Reaction, Reglages, Suivi, annule,
    cree_dossier, cree_fichier, execute, interrompue, interrompues,
    journal::{Genre, Ordre},
    renomme, supprime,
};
use outreverre_shell::hote;

const CADENCE: Duration = Duration::from_millis(100);

/// Vers la fenêtre. Fermée, elle ne lit plus rien, et ce n'est pas une raison de s'arrêter.
#[derive(Clone)]
struct Sortie(Arc<Mutex<Box<dyn Write + Send>>>);

impl Sortie {
    fn dit(&self, s: &Suite) {
        let mut w = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = s.ecrit(&mut *w);
    }
}

/// `None` : l'utilisateur arrête tout.
type Dit = Option<(Reponse, bool)>;

struct Dialogue {
    sortie: Sortie,
    reponses: Receiver<Dit>,
    /// Réponses données pour tous, selon que le remplacement est possible.
    conflits: [Option<Choix>; 2],
    echecs: bool,
    /// Nous avons déjà les droits d'administrateur : les proposer encore ne servirait à rien.
    eleve: bool,
}

impl Dialogue {
    /// Sans personne pour répondre, on laisse de côté : ne rien remplacer, ne rien perdre.
    fn attend(&self) -> Dit {
        self.reponses.recv().unwrap_or(Some((Reponse::Passe, true)))
    }
}

fn texte(p: &Path) -> String {
    let t = p.to_string_lossy();
    match t.strip_prefix(r"\\?\UNC\") {
        Some(r) => format!(r"\\{r}"),
        None => t.strip_prefix(r"\\?\").unwrap_or(&t).to_owned(),
    }
}

impl Dialogue {
    /// Un nom ou une création se fait en entier ou pas du tout. Un refus faute de droits se
    /// discute ; les autres se disent, et c'est tout.
    fn refuse(&self, t: &Travail, e: &io::Error) -> Option<Reponse> {
        let chemin = match t {
            Travail::Renomme(v) => v.first()?.0.clone(),
            Travail::CreeDossier { parent, .. } | Travail::CreeFichier { parent, .. } => {
                parent.clone()
            }
            _ => return None,
        };
        if self.eleve || !faute_de_droits(e) {
            return None;
        }
        self.sortie.dit(&Suite::Echec {
            chemin,
            message: explique(e),
            droits: true,
        });
        self.attend().map(|r| r.0)
    }
}

impl Suivi for Dialogue {
    fn conflit(&mut self, c: &Conflit) -> Choix {
        if let Some(Some(d)) = self.conflits.get(usize::from(c.remplacable)) {
            return *d;
        }
        self.sortie.dit(&Suite::Conflit {
            source: texte(&c.source),
            finale: texte(&c.finale),
            remplacable: c.remplacable,
        });
        let Some((r, tous)) = self.attend() else {
            return Choix::Arrete;
        };
        let choix = match r {
            Reponse::Remplace if c.remplacable => Choix::Remplace,
            Reponse::LesDeux => Choix::LesDeux,
            Reponse::Remplace | Reponse::Passe | Reponse::Reessaie | Reponse::Cede => Choix::Passe,
        };
        if tous && let Some(d) = self.conflits.get_mut(usize::from(c.remplacable)) {
            *d = Some(choix);
        }
        choix
    }

    fn echec(&mut self, e: &Echec) -> Reaction {
        if self.echecs {
            return Reaction::Passe;
        }
        self.sortie.dit(&Suite::Echec {
            chemin: texte(&e.source),
            message: explique(&e.cause),
            droits: !self.eleve && faute_de_droits(&e.cause),
        });
        match self.attend() {
            None => Reaction::Arrete,
            Some((Reponse::Cede, _)) if !self.eleve => Reaction::Cede,
            // Réessayer sans fin tout seul bloquerait : cela ne vaut que pour cette fois.
            Some((Reponse::Reessaie, _)) => Reaction::Reessaie,
            Some((_, tous)) => {
                self.echecs = tous;
                Reaction::Passe
            }
        }
    }
}

fn faute_de_droits(e: &io::Error) -> bool {
    // Un message à nous raconte autre chose qu'un simple refus.
    e.kind() == io::ErrorKind::PermissionDenied && e.raw_os_error().is_some()
}

/// Le message de Windows, sans le numéro que Rust ajoute.
fn explique(e: &io::Error) -> String {
    let t = e.to_string();
    match t.rsplit_once(" (os error ") {
        Some((m, _)) => m.trim_end().to_owned(),
        None => t,
    }
}

/// Fait un travail lu dans `entree`, et en dit le déroulement à `sortie`.
pub(crate) fn sert(
    journaux: PathBuf,
    mut entree: impl Read + Send + 'static,
    sortie: impl Write + Send + 'static,
    eleve: bool,
) {
    let sortie = Sortie(Arc::new(Mutex::new(Box::new(sortie))));
    let Ok(travail) = Travail::lit(&mut entree) else {
        return;
    };
    let controle = Arc::new(Controle::default());
    let (envoi, reponses) = channel();
    let c = Arc::clone(&controle);
    thread::spawn(move || ecoute(&mut entree, &c, &envoi));

    let fini = Arc::new(AtomicBool::new(false));
    if let Travail::Copie { sources, .. } | Travail::Deplace { sources, .. } = &travail {
        let (s, f, v) = (sortie.clone(), Arc::clone(&fini), sources.clone());
        thread::spawn(move || compte(&v, &s, &f));
    }
    let (s, f, c) = (sortie.clone(), Arc::clone(&fini), Arc::clone(&controle));
    let annonce = thread::spawn(move || {
        let mut dernier = (0, 0);
        while !f.load(Relaxed) {
            thread::park_timeout(CADENCE);
            let a = c.avance();
            if a != dernier {
                dernier = a;
                s.dit(&Suite::Avance {
                    octets: a.0,
                    elements: a.1,
                });
            }
        }
    });
    let mut d = Dialogue {
        sortie: sortie.clone(),
        reponses,
        conflits: [None; 2],
        echecs: false,
        eleve,
    };
    let r = Reglages {
        journaux,
        sans_raccourci: false,
    };
    let fin = loop {
        match fait(travail.clone(), &r, &mut d, &controle) {
            Ok(s) => break s,
            Err(e) => match d.refuse(&travail, &e) {
                Some(Reponse::Reessaie) => {}
                Some(Reponse::Cede) => break Suite::Cede(travail),
                _ => break Suite::Refus(explique(&e)),
            },
        }
    };
    fini.store(true, Relaxed);
    annonce.thread().unpark();
    let _ = annonce.join();
    sortie.dit(&fin);
}

fn ecoute(entree: &mut impl Read, controle: &Controle, envoi: &Sender<Dit>) {
    while let Ok(c) = Consigne::lit(entree) {
        match c {
            Consigne::Pause(oui) => controle.pause(oui),
            Consigne::Arrete => {
                controle.annule();
                let _ = envoi.send(None);
            }
            Consigne::Reponse { choix, pour_tous } => {
                let _ = envoi.send(Some((choix, pour_tous)));
            }
        }
    }
    // Plus de fenêtre pour reprendre : une pause ne doit pas durer toujours.
    controle.pause(false);
}

/// Additionne ce qu'il y a à faire, sans suivre les liens ni retarder le travail.
fn compte(sources: &[String], sortie: &Sortie, fini: &AtomicBool) {
    let (mut octets, mut elements) = (0, 0);
    let mut pile: Vec<PathBuf> = sources.iter().map(Into::into).collect();
    while let Some(p) = pile.pop() {
        if fini.load(Relaxed) {
            return;
        }
        let Ok(m) = fs::symlink_metadata(&p) else {
            continue;
        };
        elements += 1;
        if m.is_dir() && !m.file_type().is_symlink() {
            if let Ok(d) = fs::read_dir(&p) {
                pile.extend(d.flatten().map(|e| e.path()));
            }
        } else {
            octets += m.len();
        }
    }
    sortie.dit(&Suite::Total { octets, elements });
}

/// Ce que la fenêtre apprend d'une opération qui peut se reprendre.
fn conclut(b: Bilan) -> Suite {
    if b.cedee {
        Suite::Cede(Travail::Poursuit(b.id))
    } else {
        Suite::Fin(bilan(b))
    }
}

fn bilan(b: Bilan) -> Fin {
    Fin {
        id: b.id,
        faits: b.faits,
        passes: b.passes,
        echecs: b.echecs.len() as u64,
        arretee: b.arretee,
        ..Fin::default()
    }
}

fn fait(t: Travail, r: &Reglages, d: &mut Dialogue, c: &Controle) -> io::Result<Suite> {
    let chemins = |v: Vec<String>| v.into_iter().map(PathBuf::from).collect::<Vec<_>>();
    let transporte = |genre, sources, vers: String, d: &mut Dialogue| {
        let o = Ordre {
            genre,
            sources: chemins(sources),
            vers: vers.into(),
        };
        execute(&o, r, d, c).map(conclut)
    };
    let cree = |p: PathBuf| {
        Suite::Fin(Fin {
            faits: 1,
            crees: vec![texte(&p)],
            ..Fin::default()
        })
    };
    match t {
        Travail::Copie { sources, vers } => transporte(Genre::Copie, sources, vers, d),
        Travail::Deplace { sources, vers } => transporte(Genre::Deplacement, sources, vers, d),
        Travail::Supprime(v) => supprime(&chemins(v.clone()), r, d, c).map(|b| {
            if b.cedee {
                let parti = |p: &String| {
                    fs::symlink_metadata(p).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
                };
                return Suite::Cede(Travail::Supprime(
                    v.into_iter().filter(|p| !parti(p)).collect(),
                ));
            }
            Suite::Fin(Fin {
                // Rien ne la défait.
                id: String::new(),
                ..bilan(b)
            })
        }),
        Travail::Renomme(v) => {
            let faits = v.len() as u64;
            let v: Vec<_> = v.into_iter().map(|(p, n)| (p.into(), n.into())).collect();
            renomme(&v, r).map(|id| {
                Suite::Fin(Fin {
                    faits: if id.is_some() { faits } else { 0 },
                    id: id.unwrap_or_default(),
                    ..Fin::default()
                })
            })
        }
        Travail::CreeDossier { parent, nom } => cree_dossier(parent.as_ref(), &nom).map(cree),
        Travail::CreeFichier {
            parent,
            nom,
            contenu,
        } => cree_fichier(parent.as_ref(), &nom, &contenu).map(cree),
        Travail::Annule(id) => match annule(&r.journaux, &id)? {
            Annulation::Remettre(v) => v.va(r, d, c).map(conclut),
            Annulation::Jeter { chemins, remplaces } => Ok(Suite::Fin(Fin {
                a_jeter: chemins.iter().map(|p| texte(p)).collect(),
                remplaces: remplaces as u64,
                ..Fin::default()
            })),
            Annulation::Impossible => Err(io::Error::other(
                "Une suppression définitive ne s'annule pas",
            )),
        },
        Travail::Reprend => {
            let mut f = Fin::default();
            for i in interrompues(&r.journaux)? {
                let b = i.reprend(r, d, c)?;
                if b.cedee {
                    return Ok(Suite::Cede(Travail::Reprend));
                }
                let b = bilan(b);
                f.faits += b.faits;
                f.passes += b.passes;
                f.echecs += b.echecs;
                f.arretee |= b.arretee;
            }
            Ok(Suite::Fin(f))
        }
        Travail::Poursuit(id) => match interrompue(&r.journaux, &id)? {
            Some(i) => i.reprend(r, d, c).map(conclut),
            None => Ok(Suite::Fin(Fin::default())),
        },
        Travail::Jette(v) => hote::jette(&hote::programme(), &chemins(v))
            .map(Suite::Jetes)
            .map_err(io::Error::other),
        Travail::Oublie => {
            for i in interrompues(&r.journaux)? {
                i.oublie()?;
            }
            Ok(Suite::Fin(Fin::default()))
        }
    }
}
