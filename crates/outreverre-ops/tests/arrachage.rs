//! Disques débranchés en pleine opération, avec ce que Windows n'y avait pas encore écrit.
//!
//! Tuer le programme ne suffit pas à imiter une coupure de courant : Windows garde les écritures en
//! mémoire et les termine. Ici, deux disques virtuels disparaissent d'un coup, et un fichier témoin
//! écrit juste avant montre que des écritures se perdent vraiment.
//!
//! Crée et formate des disques virtuels, ce qui demande les droits d'administrateur. Ne fait rien
//! sans `OUTREVERRE_DISQUES`, qui désigne un dossier d'une machine jetable.

#![cfg(windows)]
#![allow(
    unsafe_code,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use outreverre_ops::{
    Bilan, Choix, Conflit, Controle, Echec, Reaction, Reglages, Suivi, execute, interrompues,
    journal::{Genre, Ordre},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        Storage::Vhd::{
            ATTACH_VIRTUAL_DISK_FLAG, AttachVirtualDisk, DETACH_VIRTUAL_DISK_FLAG,
            DetachVirtualDisk, OPEN_VIRTUAL_DISK_FLAG, OpenVirtualDisk,
            VIRTUAL_DISK_ACCESS_ATTACH_RW, VIRTUAL_DISK_ACCESS_DETACH,
            VIRTUAL_DISK_ACCESS_GET_INFO, VIRTUAL_STORAGE_TYPE, VIRTUAL_STORAGE_TYPE_DEVICE_VHDX,
            VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
        },
    },
    core::HSTRING,
};

const DUREE: Duration = Duration::from_secs(60);
const FICHIERS: usize = 120;

/// Un disque virtuel, monté dans un dossier.
struct Disque {
    fichier: PathBuf,
    la: PathBuf,
    branche: Option<HANDLE>,
}

impl Disque {
    fn new(base: &Path, nom: &str) -> Self {
        let (fichier, la) = (base.join(format!("{nom}.vhdx")), base.join(nom));
        fs::create_dir(&la).unwrap();
        let script = base.join("script.txt");
        let (f, l) = (fichier.display(), la.display());
        fs::write(
            &script,
            format!(
                "create vdisk file=\"{f}\" maximum=300 type=expandable\r\n\
                 attach vdisk\r\ncreate partition primary\r\n\
                 format fs=ntfs label=\"{nom}\" quick\r\n\
                 assign mount=\"{l}\"\r\n"
            ),
        )
        .unwrap();
        let r = Command::new("diskpart")
            .arg("/s")
            .arg(&script)
            .output()
            .unwrap();
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stdout));
        let mut d = Self {
            fichier,
            la,
            branche: None,
        };
        // Inscrit sur le disque : ce fichier dit ensuite que le volume est revenu.
        let present = fs::File::create(d.la.join("present")).unwrap();
        present.sync_all().unwrap();
        drop(present);
        d.ouvre();
        d.arrache();
        assert!(!d.monte());
        d.branche();
        d
    }

    fn ouvre(&mut self) -> HANDLE {
        let genre = VIRTUAL_STORAGE_TYPE {
            DeviceId: VIRTUAL_STORAGE_TYPE_DEVICE_VHDX,
            VendorId: VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
        };
        let acces = VIRTUAL_DISK_ACCESS_ATTACH_RW
            | VIRTUAL_DISK_ACCESS_DETACH
            | VIRTUAL_DISK_ACCESS_GET_INFO;
        let nom = HSTRING::from(self.fichier.as_path());
        let mut h = HANDLE::default();
        // SAFETY: structures locales, poignée fermée par `arrache`.
        unsafe { OpenVirtualDisk(&genre, &nom, acces, OPEN_VIRTUAL_DISK_FLAG(0), None, &mut h) }
            .ok()
            .unwrap();
        self.branche = Some(h);
        h
    }

    fn branche(&mut self) {
        let h = self.ouvre();
        // SAFETY: poignée qui vient d'être ouverte.
        unsafe { AttachVirtualDisk(h, None, ATTACH_VIRTUAL_DISK_FLAG(0), 0, None, None) }
            .ok()
            .unwrap();
        // Le volume arrive un peu après son disque. Sans lui, le dossier vide se laisserait écrire.
        let depart = Instant::now();
        while fs::read_dir(&self.la).is_err() || !self.monte() {
            assert!(depart.elapsed() < Duration::from_secs(30), "{:?}", self.la);
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Ce fichier est sur le volume. Le dossier d'accueil, lui, est vide.
    fn monte(&self) -> bool {
        self.la.join("present").exists()
    }

    fn rebranche(&mut self) {
        if self.branche.is_none() {
            self.branche();
        }
    }

    /// Le disque disparaît, sans prévenir ceux qui s'en servent.
    fn arrache(&mut self) {
        if let Some(h) = self.branche.take() {
            // SAFETY: poignée ouverte par `branche`, fermée une seule fois.
            unsafe {
                let r = DetachVirtualDisk(h, DETACH_VIRTUAL_DISK_FLAG(0), 0);
                let _ = CloseHandle(h);
                r.ok().unwrap();
            }
        }
    }
}

impl Drop for Disque {
    fn drop(&mut self) {
        self.arrache();
    }
}

struct Muet;

impl Suivi for Muet {
    fn conflit(&mut self, _: &Conflit) -> Choix {
        Choix::Remplace
    }

    fn echec(&mut self, _: &Echec) -> Reaction {
        Reaction::Passe
    }
}

/// Le programme qui déplace. Lancé par `campagne`, sans effet sinon.
#[test]
fn ouvrier() {
    let Some(b) = std::env::var_os("OUTREVERRE_ARRACHE").map(PathBuf::from) else {
        return;
    };
    let journaux = std::env::var_os("OUTREVERRE_JOURNAUX").unwrap().into();
    let r = Reglages {
        journaux,
        sans_raccourci: false,
    };
    let controle = Controle::default();
    fs::write(b.join("parti"), "").unwrap();
    let suite = interrompues(&r.journaux).unwrap();
    let mut bilans: Vec<Bilan> = suite
        .into_iter()
        .map(|i| i.reprend(&r, &mut Muet, &controle).unwrap())
        .collect();
    let src = b.join("source\\d");
    if src.exists() {
        let o = Ordre {
            genre: Genre::Deplacement,
            sources: vec![src],
            vers: b.join("vers"),
        };
        bilans.push(execute(&o, &r, &mut Muet, &controle).unwrap());
    }
    assert!(bilans.iter().all(|b| b.echecs.is_empty()), "{bilans:?}");
}

fn contenus(racine: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut v = BTreeMap::new();
    let mut pile = vec![racine.to_owned()];
    while let Some(d) = pile.pop() {
        let Ok(suite) = fs::read_dir(&d) else {
            assert!(!d.exists(), "illisible : {d:?}");
            continue;
        };
        for e in suite {
            let p = e.unwrap().path();
            if p.is_dir() {
                pile.push(p);
            } else {
                let contenu = fs::read(&p).unwrap();
                v.insert(p.strip_prefix(racine).unwrap().to_owned(), contenu);
            }
        }
    }
    v
}

#[derive(Default)]
struct Compte {
    coupures: usize,
    ordres: usize,
    temoins_perdus: usize,
}

/// `quoi` : 0, les deux disques ; 1, celui d'arrivée ; 2, celui de départ.
fn campagne(base: &Path, quoi: usize) -> Compte {
    let b = base.join(format!("campagne-{quoi}"));
    let (mut source, mut vers) = (Disque::new(&b, "source"), Disque::new(&b, "vers"));
    // Le journal vit sur un disque arraché dans le premier cas, et survit dans les autres.
    let journaux = [&source.la, &source.la, &vers.la][quoi].join("journaux");
    let mut hasard = 0x2545_f491_4f6c_dd1d_u64 ^ ((quoi as u64 + 1) << 32);
    let mut c = Compte::default();
    let depart = Instant::now();
    while depart.elapsed() < DUREE {
        let (ici, la) = (source.la.join("d"), vers.la.join("d"));
        let _ = fs::remove_dir_all(&la);
        for i in 0..FICHIERS {
            let d = ici.join(format!("s{}", i % 7));
            fs::create_dir_all(&d).unwrap();
            let taille = [10, 5000, 40_000, 150_000][i % 4] + i;
            let mut f = fs::File::create(d.join(format!("f{i}"))).unwrap();
            std::io::Write::write_all(&mut f, &vec![(i + c.ordres) as u8; taille]).unwrap();
            f.sync_all().unwrap();
        }
        let attendu = contenus(&ici);
        let lance = || {
            let mut e = Command::new(std::env::current_exe().unwrap());
            e.args(["--exact", "ouvrier"])
                .env("OUTREVERRE_ARRACHE", &b)
                .env("OUTREVERRE_JOURNAUX", &journaux)
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            e
        };
        while ici.exists() {
            let _ = fs::remove_file(b.join("parti"));
            let mut e = lance().spawn().unwrap();
            while !b.join("parti").exists() && e.try_wait().unwrap().is_none() {
                std::thread::sleep(Duration::from_millis(1));
            }
            hasard ^= hasard << 13;
            hasard ^= hasard >> 7;
            hasard ^= hasard << 17;
            std::thread::sleep(Duration::from_millis(hasard % 500));
            let temoins: Vec<_> = [(quoi != 1, &source), (quoi != 2, &vers)]
                .into_iter()
                .filter(|(part, _)| *part)
                .map(|(_, d)| d.la.join("temoin"))
                .collect();
            for t in &temoins {
                fs::write(t, [7; 300_000]).unwrap();
            }
            let vivant = e.try_wait().unwrap().is_none();
            if quoi != 1 {
                source.arrache();
            }
            if quoi != 2 {
                vers.arrache();
            }
            c.coupures += usize::from(vivant);
            // Un disque seul : le programme voit les erreurs et réagit. Il ne doit rien abîmer.
            if quoi != 0 {
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = e.kill();
            e.wait().unwrap();
            source.rebranche();
            vers.rebranche();
            for t in &temoins {
                let entier = fs::read(t).is_ok_and(|t| t == [7; 300_000]);
                c.temoins_perdus += usize::from(!entier);
                let _ = fs::remove_file(t);
            }
            let (s, v) = (contenus(&ici), contenus(&la));
            for (n, p) in &attendu {
                assert!(
                    s.get(n) == Some(p) || v.get(n) == Some(p),
                    "perdu : {n:?}, campagne {quoi}, coupure {}",
                    c.coupures
                );
                assert!(
                    v.get(n).is_none_or(|x| x == p),
                    "incomplet : {n:?}, campagne {quoi}, coupure {}",
                    c.coupures
                );
            }
        }
        // Une dernière fois sans coupure, pour finir ce qui reste à nettoyer.
        let r = lance().status().unwrap();
        assert!(r.success());
        assert!(contenus(&la) == attendu, "campagne {quoi}");
        assert!(interrompues(&journaux).unwrap().is_empty());
        c.ordres += 1;
    }
    c
}

#[test]
fn disques_arraches_rien_ne_se_perd() {
    let Some(base) = std::env::var_os("OUTREVERRE_DISQUES").map(PathBuf::from) else {
        eprintln!("OUTREVERRE_DISQUES absente : rien à faire ici");
        return;
    };
    let base = base.join(format!("outreverre-arrache-{}", std::process::id()));
    for quoi in 0..3 {
        fs::create_dir_all(base.join(format!("campagne-{quoi}"))).unwrap();
    }
    let v: Vec<_> = std::thread::scope(|s| {
        let v: Vec<_> = (0..3)
            .map(|q| {
                s.spawn({
                    let base = &base;
                    move || campagne(base, q)
                })
            })
            .collect();
        v.into_iter().map(|t| t.join().unwrap()).collect()
    });
    for (c, nom) in v.iter().zip(["les deux", "arrivée", "départ"]) {
        println!(
            "{nom} : {} coupures, {} déplacements finis, {} témoins perdus",
            c.coupures, c.ordres, c.temoins_perdus
        );
    }
    let _ = fs::remove_dir_all(&base);
    assert!(v.iter().all(|c| c.coupures > 10 && c.ordres > 0));
    // Sans cela, l'essai ne prouverait pas plus que de tuer le programme.
    assert!(v.iter().all(|c| c.temoins_perdus > 0));
}
