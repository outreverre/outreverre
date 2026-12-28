//! Demande icônes et vignettes à l'hôte, et le remplace s'il plante ou se fige.

use std::{
    io,
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Condvar, Mutex, PoisonError, mpsc},
    time::Duration,
};

use outreverre_ipc::{DemandeImage, Image};
use windows::{
    Win32::{
        Foundation::HANDLE,
        System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
    },
    core::PCWSTR,
};

use crate::lecture::Poignee;

#[derive(Debug)]
struct File<T> {
    demandes: Vec<(T, DemandeImage)>,
    /// Servie en ce moment : la redemander ferait le travail deux fois.
    en_cours: Option<T>,
    fini: bool,
}

/// Service d'images. Les plus récentes demandes remplacent les anciennes : seul ce qui est à
/// l'écran compte.
#[derive(Debug)]
pub struct Images<T> {
    file: Arc<(Mutex<File<T>>, Condvar)>,
}

impl<T: Clone + PartialEq + Send + 'static> Images<T> {
    /// Au-delà de `patience`, l'extension est tenue pour figée.
    ///
    /// `hote` est le chemin du programme `outreverre-hote`. `rend` est appelée depuis un autre fil,
    /// avec une image vide si Windows n'en a pas ou si l'extension a échoué.
    pub fn new(
        hote: PathBuf,
        patience: Duration,
        rend: impl Fn(T, Image) + Send + 'static,
    ) -> Self {
        let file = Arc::new((
            Mutex::new(File {
                demandes: Vec::new(),
                en_cours: None,
                fini: false,
            }),
            Condvar::new(),
        ));
        let f = Arc::clone(&file);
        std::thread::spawn(move || {
            let mut actuel: Option<Hote> = None;
            while let Some((cle, d)) = suivante(&f) {
                if actuel.is_none() {
                    actuel = Hote::lance(&hote).ok();
                }
                let image = actuel.as_mut().and_then(|h| h.demande(&d, patience));
                if image.is_none() {
                    // Planté ou figé : `drop` le tue, le prochain fichier aura un hôte neuf.
                    actuel = None;
                }
                rend(cle, image.unwrap_or_default());
            }
        });
        Self { file }
    }

    /// Remplace la file d'attente. La première est servie d'abord.
    pub fn demande(&self, mut demandes: Vec<(T, DemandeImage)>) {
        demandes.reverse();
        self.change(|f| {
            demandes.retain(|(c, _)| f.en_cours.as_ref() != Some(c));
            f.demandes = demandes;
        });
    }

    fn change(&self, c: impl FnOnce(&mut File<T>)) {
        c(&mut self.file.0.lock().unwrap_or_else(PoisonError::into_inner));
        self.file.1.notify_one();
    }
}

impl<T> Drop for Images<T> {
    fn drop(&mut self) {
        self.file
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .fini = true;
        self.file.1.notify_one();
    }
}

fn suivante<T: Clone>(f: &(Mutex<File<T>>, Condvar)) -> Option<(T, DemandeImage)> {
    let mut file = f.0.lock().unwrap_or_else(PoisonError::into_inner);
    loop {
        if file.fini {
            return None;
        }
        if let Some(d) = file.demandes.pop() {
            file.en_cours = Some(d.0.clone());
            return Some(d);
        }
        file.en_cours = None;
        file = f.1.wait(file).unwrap_or_else(PoisonError::into_inner);
    }
}

struct Hote {
    enfant: Child,
    entree: ChildStdin,
    images: mpsc::Receiver<io::Result<Image>>,
    /// Fermé avec nous, même si nous plantons : l'hôte ne survit jamais à la fenêtre.
    _groupe: Poignee,
}

impl Hote {
    fn lance(programme: &Path) -> io::Result<Self> {
        let mut enfant = Command::new(programme)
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
        let (envoi, images) = mpsc::channel();
        // Lire un tuyau ne connaît pas de délai : un fil lit, l'autre attend avec patience.
        std::thread::spawn(move || {
            loop {
                let i = Image::lit(&mut sortie);
                let fin = i.is_err();
                if envoi.send(i).is_err() || fin {
                    return;
                }
            }
        });
        Ok(Self {
            enfant,
            entree,
            images,
            _groupe: groupe,
        })
    }

    fn demande(&mut self, d: &DemandeImage, patience: Duration) -> Option<Image> {
        d.ecrit(&mut self.entree).ok()?;
        self.images.recv_timeout(patience).ok()?.ok()
    }
}

impl Drop for Hote {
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
