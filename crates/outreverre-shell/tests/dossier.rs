//! Un vrai dossier temporaire, de vrais changements. Rien n'est touché ailleurs.

#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]

use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, RecvTimeoutError, channel},
    time::{Duration, Instant},
};

use outreverre_core::{Liste, Tri};
use outreverre_shell::{Dossier, Etat, Vue};

/// Dossier temporaire à nous, retiré à la fin.
struct Banc(PathBuf);

impl Banc {
    fn new(nom: &str) -> Self {
        let p = std::env::temp_dir().join(format!("outreverre-{nom}-{}", std::process::id()));
        fs::create_dir(&p).unwrap();
        Self(p)
    }

    fn ouvre(&self) -> (Dossier, Receiver<Vue>) {
        let (tx, rx) = channel();
        let d = Dossier::ouvre(self.0.clone(), Tri::default(), true, move |v| {
            let _ = tx.send(v);
        });
        (d.unwrap(), rx)
    }
}

impl Drop for Banc {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn contenu(l: &Liste) -> Vec<(String, u64)> {
    let mut v: Vec<_> = (0..l.len())
        .filter_map(|i| l.entree(i))
        .map(|e| {
            (
                e.nom.to_string(),
                if e.est_dossier() { 0 } else { e.taille },
            )
        })
        .collect();
    v.sort();
    v
}

fn disque(p: &Path) -> Vec<(String, u64)> {
    let mut v: Vec<_> = fs::read_dir(p)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            let m = fs::metadata(e.path()).unwrap();
            let taille = if m.is_dir() { 0 } else { m.len() };
            (e.file_name().into_string().unwrap(), taille)
        })
        .collect();
    v.sort();
    v
}

/// Attend que la vue soit identique au disque.
fn attend_exacte(rx: &Receiver<Vue>, p: &Path) {
    let voulu = disque(p);
    let fin = Instant::now() + Duration::from_secs(20);
    let mut vu = Vec::new();
    while Instant::now() < fin {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(v) => {
                vu = contenu(&v.liste);
                if vu == voulu {
                    return;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(e) => panic!("{e}"),
        }
    }
    let ecarts: Vec<_> = vu.iter().filter(|x| !voulu.contains(x)).take(5).collect();
    panic!("{} vus, {} voulus, {ecarts:?}", vu.len(), voulu.len());
}

fn attend(rx: &Receiver<Vue>, f: impl Fn(&Vue) -> bool) -> Vue {
    loop {
        let v = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        if f(&v) {
            return v;
        }
    }
}

#[test]
fn suit_creations_ecritures_renommages_et_suppressions() {
    let b = Banc::new("suivi");
    fs::write(b.0.join("avant.txt"), "abc").unwrap();
    let (_d, rx) = b.ouvre();
    let v = attend(&rx, |v| v.etat == Etat::Pret);
    assert_eq!(contenu(&v.liste), [("avant.txt".into(), 3)]);

    fs::write(b.0.join("nouveau.txt"), vec![0; 5000]).unwrap();
    fs::create_dir(b.0.join("sous-dossier")).unwrap();
    attend_exacte(&rx, &b.0);
    fs::rename(b.0.join("avant.txt"), b.0.join("après.txt")).unwrap();
    attend_exacte(&rx, &b.0);
    fs::write(b.0.join("après.txt"), "plus long").unwrap();
    attend_exacte(&rx, &b.0);
    fs::remove_file(b.0.join("nouveau.txt")).unwrap();
    attend_exacte(&rx, &b.0);
}

#[test]
fn dix_mille_creations_en_rafale() {
    let b = Banc::new("rafale");
    let (_d, rx) = b.ouvre();
    attend(&rx, |v| v.etat == Etat::Pret);
    // Quatre fils, pour déborder le tampon du noyau si c'est possible.
    std::thread::scope(|s| {
        for f in 0..4 {
            let p = &b.0;
            s.spawn(move || {
                for i in 0..2500 {
                    fs::write(p.join(format!("{f}-{i}.txt")), vec![1; i % 7]).unwrap();
                    if i % 10 == 0 {
                        fs::remove_file(p.join(format!("{f}-{i}.txt"))).unwrap();
                    }
                }
            });
        }
    });
    attend_exacte(&rx, &b.0);
}

#[test]
fn le_dossier_disparait_puis_revient() {
    let b = Banc::new("disparu");
    let p = b.0.join("ici");
    fs::create_dir(&p).unwrap();
    let (tx, rx) = channel();
    let d = Dossier::ouvre(p.clone(), Tri::default(), true, move |v| {
        let _ = tx.send(v);
    })
    .unwrap();
    attend(&rx, |v| v.etat == Etat::Pret);
    fs::remove_dir(&p).unwrap();
    attend(&rx, |v| matches!(v.etat, Etat::Erreur(_)));
    fs::create_dir(&p).unwrap();
    d.relit();
    attend(&rx, |v| v.etat == Etat::Pret);
    fs::write(p.join("a"), "a").unwrap();
    attend_exacte(&rx, &p);
}

#[test]
fn chemin_de_plus_de_260_caracteres() {
    let b = Banc::new("long");
    let mut p = b.0.clone();
    for _ in 0..4 {
        p.push("d".repeat(90));
    }
    fs::create_dir_all(&p).unwrap();
    fs::write(p.join("fin.txt"), "x").unwrap();
    let (tx, rx) = channel();
    let _d = Dossier::ouvre(p, Tri::default(), true, move |v| {
        let _ = tx.send(v);
    })
    .unwrap();
    assert_eq!(attend(&rx, |v| v.etat == Etat::Pret).liste.len(), 1);
}

#[test]
fn dossier_absent() {
    let b = Banc::new("absent");
    let (tx, rx) = channel();
    let _d = Dossier::ouvre(b.0.join("rien"), Tri::default(), true, move |v| {
        let _ = tx.send(v);
    })
    .unwrap();
    attend(&rx, |v| matches!(&v.etat, Etat::Erreur(m) if !m.is_empty()));
}
