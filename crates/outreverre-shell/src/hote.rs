//! Le programme `outreverre-hote`, vu d'ici : le lancer, lui parler, le tuer.

use std::{
    io::{self, Write as _},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use outreverre_core::{Adresse, Entree};
pub use outreverre_ipc::Jete;
use outreverre_ipc::{DemandeFond, Element, Fond, Lecture, ecrit_texte};
use windows::{
    Win32::{
        Foundation::{E_ACCESSDENIED, E_FAIL, ERROR_CANCELLED, HANDLE},
        System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
        System::Threading::BELOW_NORMAL_PRIORITY_CLASS,
        UI::Shell::{
            COPYENGINE_E_ACCESS_DENIED_DEST, COPYENGINE_E_ACCESS_DENIED_SRC,
            COPYENGINE_E_REQUIRES_ELEVATION,
        },
    },
    core::{Error, HRESULT, PCWSTR},
};

use crate::{
    lecture::{Poignee, explique},
    texte::cle_de_tri,
};

/// Silence toléré avant de tenir un lieu pour muet. Chercher les machines du réseau est long.
const PATIENCE: Duration = Duration::from_secs(30);

/// L'hôte, à côté du programme en cours.
#[must_use]
pub fn programme() -> PathBuf {
    std::env::current_exe()
        .unwrap_or_default()
        .with_file_name("outreverre-hote.exe")
}

/// Un hôte en marche. Le lâcher le tue.
pub(crate) struct Hote<T> {
    enfant: Child,
    pub(crate) entree: ChildStdin,
    pub(crate) messages: mpsc::Receiver<io::Result<T>>,
    /// Fermé avec nous, même si nous plantons : l'hôte ne survit jamais à la fenêtre.
    _groupe: Poignee,
}

impl<T: Send + 'static> Hote<T> {
    pub(crate) fn lance(
        programme: &Path,
        mode: Option<&str>,
        mut lit: impl FnMut(&mut ChildStdout) -> io::Result<T> + Send + 'static,
        previens: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let mut enfant = Command::new(programme)
            .args(mode)
            // Lire des milliers de fichiers ou préparer un fond ne doit pas ralentir une fenêtre.
            .creation_flags(if matches!(mode, Some("cles" | "fond")) {
                BELOW_NORMAL_PRIORITY_CLASS.0
            } else {
                0
            })
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let (Some(entree), Some(mut sortie)) = (enfant.stdin.take(), enfant.stdout.take()) else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        let groupe = enferme(&enfant).inspect_err(|_| {
            let _ = enfant.kill();
        })?;
        let (envoi, messages) = mpsc::channel();
        // Lire un tuyau ne connaît pas de délai : un fil lit, l'autre attend avec patience.
        std::thread::spawn(move || {
            loop {
                let i = lit(&mut sortie);
                let fin = i.is_err();
                if envoi.send(i).is_err() {
                    return;
                }
                previens();
                if fin {
                    return;
                }
            }
        });
        Ok(Self {
            enfant,
            entree,
            messages,
            _groupe: groupe,
        })
    }
}

impl<T> Drop for Hote<T> {
    fn drop(&mut self) {
        let _ = self.enfant.kill();
        let _ = self.enfant.wait();
    }
}

fn enferme(enfant: &Child) -> io::Result<Poignee> {
    let mut limites = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limites.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: structure locale à la bonne taille, descripteurs vivants pendant les appels.
    unsafe {
        let groupe = Poignee(CreateJobObjectW(None, PCWSTR::null())?);
        SetInformationJobObject(
            groupe.0,
            JobObjectExtendedLimitInformation,
            (&raw const limites).cast(),
            size_of_val(&limites) as u32,
        )?;
        AssignProcessToJobObject(groupe.0, HANDLE(enfant.as_raw_handle()))?;
        Ok(groupe)
    }
}

/// Lecture d'un lieu du Shell, lot par lot, dans un hôte à elle. Une fois le lieu lu, l'hôte
/// reste et signale ses changements.
pub(crate) struct Catalogue {
    hote: Hote<Lecture>,
    /// Signalé à chaque message.
    pub(crate) evenement: Arc<Poignee>,
    dernier: Instant,
    /// Deux photos d'un téléphone peuvent porter le même nom : la liste, elle, les distingue.
    noms: std::collections::HashSet<Box<str>>,
}

impl Catalogue {
    fn lance(programme: &Path, mode: &str, adresse: &str) -> Result<Self, String> {
        let evenement = Arc::new(Poignee::evenement(false).map_err(|e| explique(&e))?);
        let signal = Arc::clone(&evenement);
        // La fin du tuyau réveille aussi : le message d'erreur part juste après.
        let mut hote = Hote::lance(programme, Some(mode), Lecture::lit, move || {
            signal.signale();
        })
        .map_err(|e| explique(&Error::from(e)))?;
        // Un hôte déjà mort se verra à la lecture.
        let _ = ecrit_texte(&mut hote.entree, adresse);
        Ok(Self {
            hote,
            evenement,
            dernier: Instant::now(),
            noms: std::collections::HashSet::new(),
        })
    }

    pub(crate) fn new(programme: &Path, adresse: &str) -> Result<Self, String> {
        Self::lance(programme, "liste", adresse)
    }

    /// Le prochain lot, vide si rien n'est arrivé en `delai`. Rien à la fin.
    fn elements(&mut self, delai: Duration) -> Result<Option<Vec<Element>>, String> {
        match self.hote.messages.recv_timeout(delai) {
            Ok(Ok(Lecture::Lot(v))) => {
                self.dernier = Instant::now();
                Ok(Some(v))
            }
            Ok(Ok(Lecture::Fin)) => Ok(None),
            Ok(Ok(Lecture::Change)) => Ok(Some(Vec::new())),
            Ok(Ok(Lecture::Erreur(c))) => Err(explique(&Error::from_hresult(HRESULT(c)))),
            Err(mpsc::RecvTimeoutError::Timeout) if self.dernier.elapsed() < PATIENCE => {
                Ok(Some(Vec::new()))
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Err("Ce lieu ne répond pas.".into()),
            Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err("Le programme qui lit ce lieu s'est arrêté.".into())
            }
        }
    }

    /// Après la lecture : ce lieu a-t-il changé ? Une erreur si l'hôte ne le dira plus.
    pub(crate) fn change(&self) -> Result<bool, ()> {
        let mut change = false;
        loop {
            match self.hote.messages.try_recv() {
                Ok(Ok(Lecture::Change)) => change = true,
                Ok(Ok(_)) => {}
                Err(mpsc::TryRecvError::Empty) => return Ok(change),
                Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => return Err(()),
            }
        }
    }

    pub(crate) fn suite(&mut self, delai: Duration) -> Result<Option<Vec<Entree>>, String> {
        let lot = self.elements(delai)?;
        Ok(lot.map(|v| v.into_iter().map(|e| self.entree(e)).collect()))
    }

    fn entree(&mut self, e: Element) -> Entree {
        let propre: String = e
            .nom
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let mut nom: Box<str> = propre.as_str().into();
        let mut n = 2;
        while !self.noms.insert(nom.clone()) {
            nom = format!("{propre} ({n})").into();
            n += 1;
        }
        let large: Vec<u16> = nom.encode_utf16().collect();
        Entree {
            cle: cle_de_tri(&large),
            nom,
            brut: None,
            taille: e.taille,
            modifie: e.modifie,
            attributs: e.attributs,
            adresse: Some(if e.sur_disque {
                Adresse::Disque(e.adresse.into())
            } else {
                Adresse::Shell(e.adresse.into())
            }),
        }
    }
}

/// Lit un lieu du Shell en entier.
///
/// # Errors
/// Le message de Windows, ou le nôtre si l'hôte ne répond pas.
pub fn contenu(programme: &Path, adresse: &str) -> Result<Vec<Entree>, String> {
    tout(Catalogue::new(programme, adresse)?)
}

fn tout(mut c: Catalogue) -> Result<Vec<Entree>, String> {
    let mut tout = Vec::new();
    while let Some(v) = c.suite(PATIENCE)? {
        tout.extend(v);
    }
    Ok(tout)
}

/// L'élément désigné par `adresse`, précédé de ses parents, le Bureau en tête.
pub(crate) fn resout(programme: &Path, adresse: &str) -> Result<Vec<Element>, String> {
    let mut c = Catalogue::lance(programme, "resout", adresse)?;
    let mut tout = Vec::new();
    while let Some(v) = c.elements(PATIENCE)? {
        tout.extend(v);
    }
    Ok(tout)
}

/// Met des éléments à la Corbeille. Rend le sort de chacun, dans l'ordre.
///
/// # Errors
/// Le message de Windows si l'hôte ne démarre pas. S'il s'arrête en route, les éléments sans
/// réponse sont en erreur : il faut regarder le disque pour savoir s'ils sont partis.
pub fn jette(programme: &Path, chemins: &[PathBuf]) -> Result<Vec<Jete>, String> {
    let mut e = Command::new(programme)
        .arg("jette")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| explique(&Error::from(e)))?;
    let (Some(mut vers), Some(mut de)) = (e.stdin.take(), e.stdout.take()) else {
        return Err("Le programme qui parle à Windows n'a pas démarré.".into());
    };
    // Un chemin, une réponse : aucun tuyau ne se remplit, et rien ne part après un arrêt.
    let mut un = |p: &PathBuf| {
        let t = p.to_str().ok_or(std::io::ErrorKind::InvalidInput)?;
        ecrit_texte(&mut vers, t)?;
        vers.flush()?;
        Jete::lit(&mut de)
    };
    let v = chemins
        .iter()
        .map(|p| un(p).unwrap_or(Jete::Erreur(E_FAIL.0)))
        .collect();
    drop(vers);
    let _ = e.wait();
    Ok(v)
}

/// Ce refus de la Corbeille passerait-il avec les droits d'administrateur ?
#[must_use]
pub fn faute_de_droits(code: i32) -> bool {
    [
        E_ACCESSDENIED,
        COPYENGINE_E_ACCESS_DENIED_SRC,
        COPYENGINE_E_ACCESS_DENIED_DEST,
        COPYENGINE_E_REQUIRES_ELEVATION,
    ]
    .contains(&HRESULT(code))
}

/// Ouvre un élément du Shell avec son application.
///
/// # Errors
/// Le message de Windows.
pub fn ouvre(programme: &Path, adresse: &str) -> Result<(), String> {
    ordonne(programme, "ouvre", adresse)
}

/// Épingle un dossier à l'accès rapide de Windows, ou l'en retire.
///
/// # Errors
/// Le message de Windows.
pub fn epingle(programme: &Path, dossier: &Path, oui: bool) -> Result<(), String> {
    let mode = if oui { "epingle" } else { "detache" };
    ordonne(programme, mode, &dossier.to_string_lossy())
}

/// Montre le dialogue « Ouvrir avec » de Windows. Rend la main quand il se ferme.
///
/// # Errors
/// Le message de Windows, sauf si l'utilisateur a renoncé.
pub fn ouvre_avec(programme: &Path, fichier: &Path) -> Result<(), String> {
    ordonne(programme, "avec", &fichier.to_string_lossy())
}

fn ordonne(programme: &Path, mode: &str, adresse: &str) -> Result<(), String> {
    // Hors du groupe de processus : l'application ouverte doit survivre à la fenêtre.
    let fin = Command::new(programme)
        .args([mode, adresse])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| explique(&Error::from(e)))?;
    match fin.code() {
        Some(0) => Ok(()),
        // Un dialogue refermé sans choix n'est pas une panne.
        Some(c) if HRESULT(c) == ERROR_CANCELLED.to_hresult() => Ok(()),
        Some(c) => Err(explique(&Error::from_hresult(HRESULT(c)))),
        None => Err("Le programme qui parle à Windows s'est arrêté.".into()),
    }
}

/// Dossiers épinglés à l'accès rapide de l'Explorateur, dans leur ordre.
///
/// # Errors
/// Le message de Windows, ou le nôtre si l'hôte ne répond pas.
pub fn epingles(programme: &Path) -> Result<Vec<Entree>, String> {
    tout(Catalogue::lance(programme, "epingles", "")?)
}

/// Le fond de l'écran qui contient ce point, préparé pour servir de verre. Sans pixels si `connu`
/// en est déjà la signature.
#[must_use]
pub fn fond(programme: &Path, d: &DemandeFond) -> Option<Fond> {
    let mut h = Hote::lance(programme, Some("fond"), Fond::lit, || ()).ok()?;
    d.ecrit(&mut h.entree).ok()?;
    h.messages.recv_timeout(PATIENCE).ok()?.ok()
}
