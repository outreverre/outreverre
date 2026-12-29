//! Un travail, du message reçu au bilan rendu.

use std::{
    fs, io,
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
    cree_dossier, cree_fichier, execute, interrompues,
    journal::{Genre, Ordre},
    renomme, supprime,
};

const CADENCE: Duration = Duration::from_millis(100);

/// Vers la fenêtre. Fermée, elle ne lit plus rien, et ce n'est pas une raison de s'arrêter.
#[derive(Clone, Default)]
struct Sortie(Arc<Mutex<()>>);

impl Sortie {
    fn dit(&self, s: &Suite) {
        let _tour = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = s.ecrit(&mut io::stdout().lock());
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
            Reponse::Remplace | Reponse::Passe | Reponse::Reessaie => Choix::Passe,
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
            droits: e.cause.kind() == io::ErrorKind::PermissionDenied,
        });
        match self.attend() {
            None => Reaction::Arrete,
            // Réessayer sans fin tout seul bloquerait : cela ne vaut que pour cette fois.
            Some((Reponse::Reessaie, _)) => Reaction::Reessaie,
            Some((_, tous)) => {
                self.echecs = tous;
                Reaction::Passe
            }
        }
    }
}

/// Le message de Windows, sans le numéro que Rust ajoute.
fn explique(e: &io::Error) -> String {
    let t = e.to_string();
    match t.rsplit_once(" (os error ") {
        Some((m, _)) => m.trim_end().to_owned(),
        None => t,
    }
}

pub(crate) fn sert(journaux: PathBuf) {
    let sortie = Sortie::default();
    let Ok(travail) = Travail::lit(&mut io::stdin().lock()) else {
        return;
    };
    let controle = Arc::new(Controle::default());
    let (envoi, reponses) = channel();
    let c = Arc::clone(&controle);
    thread::spawn(move || ecoute(&c, &envoi));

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
    };
    let r = Reglages {
        journaux,
        sans_raccourci: false,
    };
    let fin = match fait(travail, &r, &mut d, &controle) {
        Ok(f) => Suite::Fin(f),
        Err(e) => Suite::Refus(explique(&e)),
    };
    fini.store(true, Relaxed);
    annonce.thread().unpark();
    let _ = annonce.join();
    sortie.dit(&fin);
}

fn ecoute(controle: &Controle, envoi: &Sender<Dit>) {
    let mut entree = io::stdin().lock();
    while let Ok(c) = Consigne::lit(&mut entree) {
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

fn fait(t: Travail, r: &Reglages, d: &mut Dialogue, c: &Controle) -> io::Result<Fin> {
    let chemins = |v: Vec<String>| v.into_iter().map(PathBuf::from).collect::<Vec<_>>();
    let transporte = |genre, sources, vers: String, d: &mut Dialogue| {
        let o = Ordre {
            genre,
            sources: chemins(sources),
            vers: vers.into(),
        };
        execute(&o, r, d, c).map(bilan)
    };
    let cree = |p: PathBuf| Fin {
        faits: 1,
        crees: vec![texte(&p)],
        ..Fin::default()
    };
    match t {
        Travail::Copie { sources, vers } => transporte(Genre::Copie, sources, vers, d),
        Travail::Deplace { sources, vers } => transporte(Genre::Deplacement, sources, vers, d),
        Travail::Supprime(v) => supprime(&chemins(v), r, d, c).map(|b| Fin {
            // Rien ne la défait.
            id: String::new(),
            ..bilan(b)
        }),
        Travail::Renomme(v) => {
            let faits = v.len() as u64;
            let v: Vec<_> = v.into_iter().map(|(p, n)| (p.into(), n.into())).collect();
            renomme(&v, r).map(|id| Fin {
                faits: if id.is_some() { faits } else { 0 },
                id: id.unwrap_or_default(),
                ..Fin::default()
            })
        }
        Travail::CreeDossier { parent, nom } => cree_dossier(parent.as_ref(), &nom).map(cree),
        Travail::CreeFichier {
            parent,
            nom,
            contenu,
        } => cree_fichier(parent.as_ref(), &nom, &contenu).map(cree),
        Travail::Annule(id) => match annule(&r.journaux, &id)? {
            Annulation::Remettre(v) => v.va(r, d, c).map(bilan),
            Annulation::Jeter { chemins, remplaces } => Ok(Fin {
                a_jeter: chemins.iter().map(|p| texte(p)).collect(),
                remplaces: remplaces as u64,
                ..Fin::default()
            }),
            Annulation::Impossible => Err(io::Error::other(
                "Une suppression définitive ne s'annule pas",
            )),
        },
        Travail::Reprend => {
            let mut f = Fin::default();
            for i in interrompues(&r.journaux)? {
                let b = bilan(i.reprend(r, d, c)?);
                f.faits += b.faits;
                f.passes += b.passes;
                f.echecs += b.echecs;
                f.arretee |= b.arretee;
            }
            Ok(f)
        }
        Travail::Oublie => {
            for i in interrompues(&r.journaux)? {
                i.oublie()?;
            }
            Ok(Fin::default())
        }
    }
}
