//! Copies, déplacements et suppressions, sur de vrais fichiers.
//!
//! Ces essais effacent. Ils ne tournent que si `OUTREVERRE_JETABLE` désigne un dossier d'un disque
//! jetable : machine virtuelle ou serveur de GitHub, jamais un poste de travail. Sans cette variable,
//! ils ne font rien.

#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use outreverre_ops::{
    Annulation, Bilan, Choix, Conflit, Controle, Echec, Reaction, Reglages, Suivi, annule,
    cree_dossier, cree_fichier, execute, interrompue, interrompues,
    journal::{Genre, Note, Ordre, lit},
    renomme, supprime,
};

/// Où il est permis d'effacer.
fn jetable() -> Option<PathBuf> {
    let p = std::env::var_os("OUTREVERRE_JETABLE");
    if p.is_none() {
        eprintln!("OUTREVERRE_JETABLE absente : rien à faire ici");
    }
    p.map(Into::into)
}

/// Dossier d'essai, effacé à la fin. Son nom est à nous, et neuf.
struct Bac(PathBuf);

impl Bac {
    fn new(nom: &str) -> Self {
        let p = jetable()
            .unwrap()
            .join(format!("outreverre-{nom}-{}", std::process::id()));
        fs::create_dir(&p).unwrap();
        Self(fs::canonicalize(p).unwrap())
    }

    fn dossier(&self, nom: &str) -> PathBuf {
        let p = self.0.join(nom);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn reglages(&self, sans_raccourci: bool) -> Reglages {
        Reglages {
            journaux: self.0.join("journaux"),
            sans_raccourci,
        }
    }
}

impl Drop for Bac {
    fn drop(&mut self) {
        // Les fichiers en lecture seule résistent à `remove_dir_all` : `rd` ne suit pas les liens.
        let _ = cmd(&[
            "attrib",
            "-r",
            "-h",
            &format!("{}\\*", clair(&self.0)),
            "/s",
            "/d",
        ]);
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn clair(p: &Path) -> String {
    p.to_str().unwrap().trim_start_matches(r"\\?\").to_owned()
}

fn cmd(args: &[&str]) -> bool {
    let r = Command::new("cmd").arg("/c").args(args).output().unwrap();
    r.status.success()
}

/// Répond toujours la même chose, et retient les questions.
struct Repond {
    choix: Choix,
    reaction: Reaction,
    conflits: usize,
}

impl Repond {
    fn new(choix: Choix) -> Self {
        Self {
            choix,
            reaction: Reaction::Passe,
            conflits: 0,
        }
    }
}

impl Suivi for Repond {
    fn conflit(&mut self, _: &Conflit) -> Choix {
        self.conflits += 1;
        self.choix
    }

    fn echec(&mut self, _: &Echec) -> Reaction {
        self.reaction
    }
}

fn va(genre: Genre, sources: &[&Path], vers: &Path, r: &Reglages, s: &mut Repond) -> Bilan {
    let o = Ordre {
        genre,
        sources: sources.iter().map(|p| (*p).into()).collect(),
        vers: vers.into(),
    };
    execute(&o, r, s, &Controle::default()).unwrap()
}

/// Tout ce qu'on doit retrouver d'un élément : contenu, flux, attributs, dates, cible d'un lien.
type Portrait = (Vec<u8>, Option<Vec<u8>>, u32, u64, u64, Option<PathBuf>);

fn portrait(racine: &Path) -> BTreeMap<PathBuf, Portrait> {
    let mut v = BTreeMap::new();
    let mut pile = vec![racine.to_owned()];
    while let Some(p) = pile.pop() {
        let m = fs::symlink_metadata(&p).unwrap();
        let lien = m
            .file_type()
            .is_symlink()
            .then(|| fs::read_link(&p).unwrap());
        if m.is_dir() && lien.is_none() {
            pile.extend(fs::read_dir(&p).unwrap().map(|e| e.unwrap().path()));
        }
        let contenu = if m.is_file() {
            fs::read(&p).unwrap()
        } else {
            Vec::new()
        };
        let mut flux = p.clone().into_os_string();
        flux.push(":note");
        let r = p.strip_prefix(racine).unwrap().to_owned();
        let attributs = m.file_attributes() & 0x427;
        v.insert(
            r,
            (
                contenu,
                fs::read(flux).ok(),
                attributs,
                m.creation_time(),
                m.last_write_time(),
                lien,
            ),
        );
    }
    v
}

/// Compare sans afficher des mégaoctets.
#[track_caller]
fn identiques(a: &BTreeMap<PathBuf, Portrait>, b: &BTreeMap<PathBuf, Portrait>) {
    let ecarts: Vec<_> = a
        .keys()
        .chain(b.keys())
        .filter(|n| a.get(*n) != b.get(*n))
        .map(|n| {
            let court = |p: &Portrait| (p.0.len(), p.1.is_some(), p.2, p.3, p.4, p.5.clone());
            (n, a.get(n).map(court), b.get(n).map(court))
        })
        .collect();
    assert!(ecarts.is_empty(), "{ecarts:#?}");
}

/// Un arbre avec tout ce qui se perd facilement.
fn arbre(b: &Bac) -> PathBuf {
    let a = b.dossier("source\\arbre");
    let temoin = b.dossier("temoin");
    fs::write(temoin.join("intact"), "ne pas toucher").unwrap();
    fs::write(a.join("vide"), "").unwrap();
    fs::write(a.join("Été €.txt"), "bonjour").unwrap();
    let mut n = a.join("Été €.txt").into_os_string();
    n.push(":note");
    fs::write(n, "un flux").unwrap();
    fs::write(
        a.join("gros"),
        (0..3_000_001).map(|i| (i % 251) as u8).collect::<Vec<_>>(),
    )
    .unwrap();
    fs::create_dir(a.join("dossier vide")).unwrap();
    let mut long = a.join("long");
    for _ in 0..4 {
        long.push("d".repeat(90));
    }
    fs::create_dir_all(&long).unwrap();
    fs::write(long.join("fond"), "loin").unwrap();
    // Un nom que Win32 refuserait sans `\\?\`.
    fs::write(a.join("point."), "final").unwrap();
    let date = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let f = OpenOptions::new()
        .write(true)
        .open(a.join("Été €.txt"))
        .unwrap();
    let t = std::os::windows::fs::FileTimesExt::set_created(
        fs::FileTimes::new().set_modified(date + Duration::from_secs(9)),
        date,
    );
    f.set_times(t).unwrap();
    drop(f);
    assert!(cmd(&["attrib", "+r", "+h", &clair(&a.join("Été €.txt"))]));
    assert!(cmd(&[
        "mklink",
        "/J",
        &clair(&a.join("jonction")),
        &clair(&temoin)
    ]));
    let d = OpenOptions::new()
        .access_mode(0x100)
        .custom_flags(0x0200_0000)
        .open(a.join("dossier vide"))
        .unwrap();
    d.set_times(fs::FileTimes::new().set_modified(date))
        .unwrap();
    a
}

fn sans_reste(d: &Path) {
    let mut pile = vec![d.to_owned()];
    while let Some(p) = pile.pop() {
        for e in fs::read_dir(p).unwrap().map(Result::unwrap) {
            assert!(!e.file_name().to_string_lossy().ends_with(".tmp"), "{e:?}");
            if e.file_type().unwrap().is_dir() {
                pile.push(e.path());
            }
        }
    }
}

#[test]
fn copie_fidele() {
    if jetable().is_none() {
        return;
    }
    let b = Bac::new("fidele");
    let a = arbre(&b);
    let avant = portrait(&a);
    let vers = b.dossier("vers");
    let mut s = Repond::new(Choix::Arrete);
    let r = va(Genre::Copie, &[&a], &vers, &b.reglages(false), &mut s);
    assert!(r.echecs.is_empty() && !r.arretee, "{r:?}");
    assert_eq!(s.conflits, 0);
    identiques(&portrait(&vers.join("arbre")), &avant);
    identiques(&portrait(&a), &avant);
    sans_reste(&vers);
}

#[test]
fn deplacement_fidele() {
    if jetable().is_none() {
        return;
    }
    for sans_raccourci in [false, true] {
        let b = Bac::new(&format!("deplace-{sans_raccourci}"));
        let a = arbre(&b);
        let avant = portrait(&a);
        let vers = b.dossier("vers");
        let mut s = Repond::new(Choix::Arrete);
        let r = va(
            Genre::Deplacement,
            &[&a],
            &vers,
            &b.reglages(sans_raccourci),
            &mut s,
        );
        assert!(r.echecs.is_empty() && !r.arretee, "{r:?}");
        identiques(&portrait(&vers.join("arbre")), &avant);
        assert!(!a.exists());
        // La jonction est partie, pas ce qu'elle montrait.
        assert_eq!(
            fs::read(b.0.join("temoin\\intact")).unwrap(),
            b"ne pas toucher"
        );
        sans_reste(&vers);
    }
}

#[test]
fn droits_propres_conserves() {
    if jetable().is_none() {
        return;
    }
    let b = Bac::new("droits");
    let (src, vers) = (b.dossier("src"), b.dossier("vers"));
    for n in ["ordinaire", "propre", "ferme"] {
        fs::write(src.join(n), n).unwrap();
    }
    // Droit de lecture ajouté pour tous, puis héritage coupé.
    assert!(cmd(&[
        "icacls",
        &clair(&src.join("propre")),
        "/grant",
        "*S-1-1-0:(R)"
    ]));
    assert!(cmd(&[
        "icacls",
        &clair(&src.join("ferme")),
        "/inheritance:d"
    ]));
    // Ce que le dossier d'accueil donne à ses enfants.
    assert!(cmd(&[
        "icacls",
        &clair(&vers),
        "/grant",
        "*S-1-5-32-546:(OI)(CI)(R)"
    ]));
    let v = [src.join("ordinaire"), src.join("propre"), src.join("ferme")];
    let v: Vec<_> = v.iter().map(PathBuf::as_path).collect();
    va(
        Genre::Copie,
        &v,
        &vers,
        &b.reglages(false),
        &mut Repond::new(Choix::Arrete),
    );
    let sddl = |n: &str| {
        let r = Command::new("powershell")
            .args(["-NoProfile", "-Command"])
            .arg(format!(
                "(Get-Acl -LiteralPath '{}').Sddl",
                clair(&vers.join(n))
            ))
            .output()
            .unwrap();
        String::from_utf8(r.stdout).unwrap()
    };
    let (ordinaire, propre, ferme) = (sddl("ordinaire"), sddl("propre"), sddl("ferme"));
    assert!(
        ordinaire.contains(";ID;") && ordinaire.contains(";BG)"),
        "{ordinaire}"
    );
    assert!(!ordinaire.contains(";;;WD)"), "{ordinaire}");
    assert!(
        propre.contains(";;;WD)") && propre.contains(";BG)"),
        "{propre}"
    );
    assert!(ferme.contains("D:P") && !ferme.contains(";BG)"), "{ferme}");
}

#[test]
fn conflits() {
    if jetable().is_none() {
        return;
    }
    let b = Bac::new("conflits");
    let (src, vers) = (b.dossier("src"), b.dossier("vers"));
    let f = src.join("a.txt");
    fs::write(&f, "neuf").unwrap();
    fs::write(vers.join("a.txt"), "ancien").unwrap();
    let r = b.reglages(false);
    let lit = |n: &str| fs::read_to_string(vers.join(n)).unwrap();
    let mut s = Repond::new(Choix::Passe);
    assert_eq!(va(Genre::Copie, &[&f], &vers, &r, &mut s).passes, 1);
    assert_eq!((lit("a.txt").as_str(), s.conflits), ("ancien", 1));
    va(
        Genre::Copie,
        &[&f],
        &vers,
        &r,
        &mut Repond::new(Choix::LesDeux),
    );
    assert_eq!(
        (lit("a.txt"), lit("a (2).txt")),
        ("ancien".into(), "neuf".into())
    );
    va(
        Genre::Copie,
        &[&f],
        &vers,
        &r,
        &mut Repond::new(Choix::Remplace),
    );
    assert_eq!(lit("a.txt"), "neuf");
    // À côté de l'original, sans question.
    let mut s = Repond::new(Choix::Arrete);
    va(Genre::Copie, &[&f], &src, &r, &mut s);
    va(Genre::Copie, &[&f], &src, &r, &mut s);
    va(Genre::Deplacement, &[&f], &src, &r, &mut s);
    assert_eq!(s.conflits, 0);
    let mut noms: Vec<_> = fs::read_dir(&src)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    noms.sort();
    assert_eq!(noms, ["a - Copie (2).txt", "a - Copie.txt", "a.txt"]);
}

#[test]
fn dossiers_verses() {
    if jetable().is_none() {
        return;
    }
    for sans_raccourci in [false, true] {
        let b = Bac::new(&format!("verse-{sans_raccourci}"));
        let (src, vers) = (b.dossier("src\\d"), b.dossier("vers\\d"));
        for n in ["pris", "libre"] {
            fs::write(src.join(n), "neuf").unwrap();
        }
        fs::write(vers.join("pris"), "ancien").unwrap();
        fs::write(vers.join("autre"), "autre").unwrap();
        let r = b.reglages(sans_raccourci);
        let mut s = Repond::new(Choix::Passe);
        let bilan = va(
            Genre::Deplacement,
            &[&src],
            vers.parent().unwrap(),
            &r,
            &mut s,
        );
        assert_eq!((bilan.passes, bilan.echecs.len()), (1, 0));
        assert_eq!(fs::read_to_string(vers.join("libre")).unwrap(), "neuf");
        assert_eq!(fs::read_to_string(vers.join("pris")).unwrap(), "ancien");
        // Laissé de côté : il reste où il était, et son dossier aussi.
        assert_eq!(fs::read_to_string(src.join("pris")).unwrap(), "neuf");
        assert!(!src.join("libre").exists());
        // Au second passage, tout part.
        va(
            Genre::Deplacement,
            &[&src],
            vers.parent().unwrap(),
            &r,
            &mut Repond::new(Choix::Remplace),
        );
        assert!(!src.exists());
        assert_eq!(fs::read_to_string(vers.join("pris")).unwrap(), "neuf");
    }
}

#[test]
fn jamais_dans_soi_meme() {
    if jetable().is_none() {
        return;
    }
    let b = Bac::new("soi");
    let a = b.dossier("a\\b");
    let o = Ordre {
        genre: Genre::Copie,
        sources: vec![b.0.join("a")],
        vers: a,
    };
    let r = b.reglages(false);
    assert!(
        execute(
            &o,
            &r,
            &mut Repond::new(Choix::Arrete),
            &Controle::default()
        )
        .is_err()
    );
}

#[test]
fn un_fichier_occupe_ne_se_perd_pas() {
    if jetable().is_none() {
        return;
    }
    let b = Bac::new("occupe");
    let (src, vers) = (b.dossier("src"), b.dossier("vers"));
    let f = src.join("a");
    fs::write(&f, "a").unwrap();
    // Quelqu'un peut encore y écrire.
    let tenu = OpenOptions::new().append(true).open(&f).unwrap();
    let r = b.reglages(true);
    let bilan = va(
        Genre::Deplacement,
        &[&f],
        &vers,
        &r,
        &mut Repond::new(Choix::Arrete),
    );
    assert_eq!(bilan.echecs.len(), 1, "{bilan:?}");
    assert_eq!(fs::read(&f).unwrap(), b"a");
    assert_eq!(fs::read_dir(&vers).unwrap().count(), 0);
    drop(tenu);
    // Une place occupée ne se remplace pas, et garde son contenu.
    fs::write(vers.join("a"), "ancien").unwrap();
    let tenu = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(vers.join("a"))
        .unwrap();
    let bilan = va(
        Genre::Copie,
        &[&f],
        &vers,
        &r,
        &mut Repond::new(Choix::Remplace),
    );
    assert_eq!(bilan.echecs.len(), 1, "{bilan:?}");
    drop(tenu);
    assert_eq!(fs::read(vers.join("a")).unwrap(), b"ancien");
    sans_reste(&vers);
}

/// Céder à un programme qui a plus de droits, c'est une coupure choisie : la suite finit tout.
#[test]
fn ceder_puis_reprendre() {
    if jetable().is_none() {
        return;
    }
    let b = Bac::new("cede");
    let (src, vers) = (b.dossier("src"), b.dossier("vers"));
    for n in ["a", "b", "c"] {
        fs::write(src.join(n), n).unwrap();
    }
    let avant = portrait(&src);
    let r = b.reglages(true);
    let mut s = Repond::new(Choix::Arrete);
    s.reaction = Reaction::Cede;
    let tenu = |p: &Path| OpenOptions::new().read(true).share_mode(0).open(p).unwrap();
    let t = tenu(&src.join("b"));
    let bilan = va(Genre::Deplacement, &[&src], &vers, &r, &mut s);
    assert!(
        bilan.cedee && bilan.arretee && bilan.echecs.is_empty(),
        "{bilan:?}"
    );
    assert!(src.join("b").exists() && src.join("c").exists());
    drop(t);
    let i = interrompue(&r.journaux, &bilan.id).unwrap().unwrap();
    let suite = i.reprend(&r, &mut s, &Controle::default()).unwrap();
    assert!(!suite.cedee && suite.id == bilan.id, "{suite:?}");
    assert!(!src.exists());
    identiques(&portrait(&vers.join("src")), &avant);
    assert!(interrompue(&r.journaux, &suite.id).unwrap().is_none());

    // De même pour son annulation.
    let retour = || match annule(&r.journaux, &suite.id).unwrap() {
        Annulation::Remettre(v) => v,
        a => panic!("{a:?}"),
    };
    let t = tenu(&vers.join("src\\b"));
    let bilan = retour().va(&r, &mut s, &Controle::default()).unwrap();
    assert!(bilan.cedee, "{bilan:?}");
    drop(t);
    let i = interrompue(&r.journaux, &bilan.id).unwrap().unwrap();
    let fin = i.reprend(&r, &mut s, &Controle::default()).unwrap();
    assert!(!fin.cedee && fin.echecs.is_empty(), "{fin:?}");
    identiques(&portrait(&src), &avant);
    sans_reste(&vers);
}

#[test]
fn annuler_ne_laisse_rien_a_moitie() {
    if jetable().is_none() {
        return;
    }
    let b = Bac::new("annule");
    let (src, vers) = (b.dossier("src"), b.dossier("vers"));
    let f = src.join("gros");
    File::create(&f).unwrap().set_len(1 << 30).unwrap();
    let c = Controle::default();
    let fini = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            // Une copie refusée d'emblée n'avance jamais : l'essai doit échouer, pas attendre.
            while c.avance().0 == 0 && !fini.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1));
            }
            c.pause(true);
            std::thread::sleep(Duration::from_millis(200));
            let a = c.avance();
            std::thread::sleep(Duration::from_millis(200));
            // En pause, plus rien n'avance.
            assert_eq!(c.avance(), a);
            c.pause(false);
            c.annule();
        });
        let o = Ordre {
            genre: Genre::Copie,
            sources: vec![f.clone()],
            vers: vers.clone(),
        };
        let r = execute(&o, &b.reglages(false), &mut Repond::new(Choix::Arrete), &c);
        fini.store(true, std::sync::atomic::Ordering::Relaxed);
        let r = r.unwrap();
        assert!(r.arretee && r.echecs.is_empty(), "{r:?}");
    });
    assert_eq!(fs::read_dir(&vers).unwrap().count(), 0);
    assert!(interrompues(&b.0.join("journaux")).unwrap().is_empty());
}

/// Lancé par la campagne ci-dessous, dans un processus qu'elle tue. Seul, ne fait rien.
#[test]
fn ouvrier() {
    let Some(b) = std::env::var_os("OUTREVERRE_OUVRIER") else {
        return;
    };
    let b = PathBuf::from(b);
    let r = Reglages {
        journaux: b.join("journaux"),
        sans_raccourci: true,
    };
    fs::write(b.join("parti"), "").unwrap();
    let mut s = Repond::new(Choix::Remplace);
    // Coupé une fois l'opération finie : la refaire serait une autre copie, par-dessus la première.
    let finie = fs::read_dir(&r.journaux).is_ok_and(|mut d| {
        d.any(|f| lit(&fs::read(f.unwrap().path()).unwrap()).0.last() == Some(&Note::Fin))
    });
    let suite = interrompues(&r.journaux).unwrap();
    if suite.is_empty() && !finie {
        let genre = if std::env::var_os("OUTREVERRE_COPIE").is_some() {
            Genre::Copie
        } else {
            Genre::Deplacement
        };
        let bilan = va(genre, &[&b.join("src\\d")], &b.join("vers"), &r, &mut s);
        assert!(bilan.echecs.is_empty(), "{bilan:?}");
    }
    for i in suite {
        let bilan = i.reprend(&r, &mut s, &Controle::default()).unwrap();
        assert!(bilan.echecs.is_empty(), "{bilan:?}");
    }
    // Une coupure peut tomber ici, l'opération finie. Le délai la rend fréquente.
    std::thread::sleep(Duration::from_millis(150));
    fs::write(b.join("fini"), "").unwrap();
}

#[test]
fn tue_n_importe_quand_rien_ne_se_perd() {
    if jetable().is_none() {
        return;
    }
    let coupures: usize = std::thread::scope(|s| {
        let v: Vec<_> = (0..6).map(|t| s.spawn(move || campagne(t))).collect();
        v.into_iter().map(|t| t.join().unwrap()).sum()
    });
    eprintln!("{coupures} coupures");
    assert!(coupures > 20, "{coupures}");
}

/// Un ordre, coupé jusqu'à ce qu'il finisse. Rend le nombre de coupures.
fn campagne(tour: u64) -> usize {
    let copie = tour % 2 == 1;
    let mut hasard = 0x2545_f491_4f6c_dd1d_u64 ^ (tour << 32);
    let mut coupures = 0;
    let b = Bac::new(&format!("coupures-{tour}"));
    let src = b.dossier("src\\d");
    for i in 0..100 {
        let d = src.join(format!("s{}", i % 7));
        fs::create_dir_all(&d).unwrap();
        let taille = [10, 5000, 40_000, 150_000][i % 4];
        fs::write(d.join(format!("f{i}")), vec![i as u8; taille + i]).unwrap();
    }
    // Certains existent déjà, avec un autre contenu.
    fs::create_dir_all(b.0.join("vers\\d\\s1")).unwrap();
    fs::write(b.0.join("vers\\d\\s1\\f1"), "ancien").unwrap();
    let tout = portrait(&src);
    let fichiers = |m: &BTreeMap<PathBuf, Portrait>| {
        m.iter()
            .filter(|(_, p)| !p.0.is_empty())
            .map(|(n, p)| (n.clone(), (p.0.clone(), p.4)))
            .collect::<BTreeMap<_, _>>()
    };
    let attendu = fichiers(&tout);
    let depart = Instant::now();
    while !b.0.join("fini").exists() {
        assert!(depart.elapsed() < Duration::from_secs(120));
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.args(["--exact", "ouvrier"])
            .env("OUTREVERRE_OUVRIER", &b.0);
        if copie {
            c.env("OUTREVERRE_COPIE", "1");
        }
        let mut e = c.stdout(std::process::Stdio::null()).spawn().unwrap();
        hasard ^= hasard << 13;
        hasard ^= hasard >> 7;
        hasard ^= hasard << 17;
        // Compté depuis son vrai départ : un PC chargé le retarde.
        while !b.0.join("parti").exists() && e.try_wait().unwrap().is_none() {
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(hasard % 200));
        coupures += usize::from(e.kill().is_ok() && !b.0.join("fini").exists());
        e.wait().unwrap();
        let _ = fs::remove_file(b.0.join("parti"));
        // À tout instant : chaque fichier existe entier, à un endroit au moins, et rien
        // d'incomplet ne porte un nom définitif.
        let ici = if src.exists() {
            fichiers(&portrait(&src))
        } else {
            BTreeMap::new()
        };
        let la = fichiers(&portrait(&b.0.join("vers\\d")));
        for (n, p) in &attendu {
            let bon = |m: &BTreeMap<_, _>| m.get(n) == Some(p);
            assert!(bon(&ici) || bon(&la), "perdu : {n:?}");
            if copie {
                assert!(bon(&ici), "source touchée : {n:?}");
            }
            if let Some(x) = la.get(n) {
                assert!(x == p || x.0 == b"ancien", "incomplet : {n:?}");
            }
        }
    }
    // Ces deux dossiers existaient : ils gardent leurs dates.
    let sans = |mut m: BTreeMap<PathBuf, Portrait>| {
        m.remove(Path::new(""));
        m.remove(Path::new("s1"));
        m
    };
    identiques(&sans(portrait(&b.0.join("vers\\d"))), &sans(tout));
    assert_eq!(src.exists(), copie);
    sans_reste(&b.0.join("vers"));
    coupures
}

#[test]
fn supprimer_ne_suit_aucun_lien() {
    if jetable().is_none() {
        return;
    }
    let b = Bac::new("supprime");
    let a = arbre(&b);
    let r = b.reglages(false);
    let mut s = Repond::new(Choix::Arrete);
    let bilan = supprime(std::slice::from_ref(&a), &r, &mut s, &Controle::default()).unwrap();
    assert!(bilan.echecs.is_empty(), "{bilan:?}");
    assert!(!a.exists());
    assert_eq!(
        fs::read(b.0.join("temoin\\intact")).unwrap(),
        b"ne pas toucher"
    );
    // La jonction donnée elle-même.
    let (temoin, j) = (b.0.join("temoin"), b.0.join("j"));
    assert!(cmd(&["mklink", "/J", &clair(&j), &clair(&temoin)]));
    supprime(std::slice::from_ref(&j), &r, &mut s, &Controle::default()).unwrap();
    assert!(fs::symlink_metadata(&j).is_err() && temoin.join("intact").exists());
}

#[test]
fn noms_echanges() {
    if jetable().is_none() {
        return;
    }
    let b = Bac::new("noms");
    let d = b.dossier("d");
    let r = b.reglages(false);
    for n in ["a", "b", "c", "d"] {
        fs::write(d.join(n), n).unwrap();
    }
    let va = |v: &[(&str, &str)]| {
        let v: Vec<_> = v.iter().map(|(a, b)| (d.join(a), b.into())).collect();
        renomme(&v, &r)
    };
    let vu = || {
        let mut v: Vec<_> = fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap())
            .map(|e| {
                let n = e.file_name().into_string().unwrap();
                format!("{n}={}", fs::read_to_string(e.path()).unwrap())
            })
            .collect();
        v.sort();
        v.join(" ")
    };
    va(&[("a", "b"), ("b", "c"), ("c", "a")]).unwrap();
    assert_eq!(vu(), "a=c b=a c=b d=d");
    va(&[("a", "A")]).unwrap();
    assert_eq!(vu(), "A=c b=a c=b d=d");
    // Pris, ou demandé deux fois : rien ne change.
    assert!(va(&[("b", "x"), ("c", "d")]).is_err());
    assert!(va(&[("b", "x"), ("c", "X")]).is_err());
    assert_eq!(vu(), "A=c b=a c=b d=d");
    // Échec au milieu de la série.
    let tenu = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(d.join("c"))
        .unwrap();
    assert!(va(&[("b", "c"), ("c", "b"), ("d", "e")]).is_err());
    assert_eq!(vu(), "A=c b=a c=b d=d");
    drop(tenu);
    assert!(interrompues(&b.0.join("journaux")).unwrap().is_empty());
}

/// Un fichier creux annonce une taille qu'aucun disque d'essai n'a de libre.
#[test]
fn disque_plein_ne_laisse_rien() {
    if jetable().is_none() {
        return;
    }
    let b = Bac::new("plein");
    let (src, vers) = (b.dossier("src"), b.dossier("vers"));
    let f = src.join("creux");
    File::create(&f).unwrap();
    assert!(cmd(&["fsutil", "sparse", "setflag", &clair(&f)]));
    OpenOptions::new()
        .write(true)
        .open(&f)
        .unwrap()
        .set_len(8 << 40)
        .unwrap();
    for genre in [Genre::Copie, Genre::Deplacement] {
        let r = Reglages {
            sans_raccourci: true,
            ..b.reglages(false)
        };
        let mut s = Repond::new(Choix::Arrete);
        let bilan = va(genre, &[&f], &vers, &r, &mut s);
        assert_eq!(bilan.echecs.len(), 1, "{bilan:?}");
        assert_eq!(fs::metadata(&f).unwrap().len(), 8 << 40);
        assert_eq!(fs::read_dir(&vers).unwrap().count(), 0);
    }
    assert!(interrompues(&b.0.join("journaux")).unwrap().is_empty());
}

#[test]
fn creer_sous_un_nom_libre() {
    if jetable().is_none() {
        return;
    }
    let b = Bac::new("cree");
    let d = b.dossier("d");
    let nom = |p: PathBuf| p.file_name().unwrap().to_str().unwrap().to_owned();
    assert_eq!(
        nom(cree_dossier(&d, "Nouveau dossier").unwrap()),
        "Nouveau dossier"
    );
    assert_eq!(
        nom(cree_dossier(&d, "Nouveau dossier").unwrap()),
        "Nouveau dossier (2)"
    );
    assert_eq!(nom(cree_fichier(&d, "a.txt", b"un").unwrap()), "a.txt");
    // Un dossier du même nom compte aussi, et le contenu déjà là ne change pas.
    fs::create_dir(d.join("a (2).txt")).unwrap();
    assert_eq!(
        nom(cree_fichier(&d, "A.txt", b"deux").unwrap()),
        "A (3).txt"
    );
    assert_eq!(fs::read(d.join("a.txt")).unwrap(), b"un");
    assert!(cree_dossier(&d, "CON").is_err());
    assert!(cree_dossier(&d.join("absent"), "x").is_err());
}

/// Défait une opération, ou la refait si elle l'était déjà. Rend de quoi recommencer.
fn defait(id: &str, r: &Reglages) -> Option<String> {
    let mut s = Repond::new(Choix::Arrete);
    match annule(&r.journaux, id).unwrap() {
        Annulation::Remettre(v) => {
            let b = v.va(r, &mut s, &Controle::default()).unwrap();
            assert!(b.echecs.is_empty() && b.passes == 0, "{b:?}");
            Some(b.id)
        }
        // La Corbeille a son propre essai, avec l'hôte.
        Annulation::Jeter { chemins, remplaces } => {
            assert_eq!(remplaces, 0);
            let b = supprime(&chemins, r, &mut s, &Controle::default()).unwrap();
            assert!(b.echecs.is_empty(), "{b:?}");
            None
        }
        Annulation::Impossible => panic!("{id}"),
    }
}

#[test]
fn annuler_puis_retablir() {
    if jetable().is_none() {
        return;
    }
    let b = Bac::new("retour");
    let a = arbre(&b);
    let avant = portrait(&a);
    let vers = b.dossier("vers");
    let ici = vers.join("arbre");
    for sans_raccourci in [true, false] {
        let r = b.reglages(sans_raccourci);
        let mut s = Repond::new(Choix::Arrete);
        let mut id = va(Genre::Deplacement, &[&a], &vers, &r, &mut s).id;
        for tour in 0..5 {
            let (plein, absent) = if tour % 2 == 0 {
                (&ici, &a)
            } else {
                (&a, &ici)
            };
            assert!(!absent.exists(), "tour {tour}");
            identiques(&portrait(plein), &avant);
            id = defait(&id, &r).unwrap();
        }
        identiques(&portrait(&a), &avant);
        // Une copie se défait sans toucher l'original.
        let id = va(Genre::Copie, &[&a], &vers, &r, &mut s).id;
        assert!(defait(&id, &r).is_none());
        identiques(&portrait(&a), &avant);
        assert_eq!(fs::read_dir(&vers).unwrap().count(), 0);
    }
    assert!(b.0.join("temoin\\intact").exists());
}

/// Ce qu'une annulation ne doit pas abîmer.
#[test]
fn annuler_respecte_le_reste() {
    if jetable().is_none() {
        return;
    }
    let b = Bac::new("respect");
    let (src, vers) = (b.dossier("src"), b.dossier("vers\\d"));
    let r = b.reglages(true);
    fs::create_dir(src.join("d")).unwrap();
    fs::write(src.join("d\\a"), "a").unwrap();
    fs::write(vers.join("deja"), "x").unwrap();
    let mut s = Repond::new(Choix::Remplace);
    let id = va(
        Genre::Deplacement,
        &[&src.join("d")],
        &b.0.join("vers"),
        &r,
        &mut s,
    )
    .id;
    // Versé dans un dossier qui existait : lui et son contenu restent.
    fs::write(vers.join("ajout"), "y").unwrap();
    defait(&id, &r).unwrap();
    assert_eq!(fs::read(src.join("d\\a")).unwrap(), b"a");
    assert!(vers.join("deja").exists() && vers.join("ajout").exists());
    assert!(!vers.join("a").exists());
    // Un fichier remplacé par une copie n'est pas jeté.
    fs::write(vers.join("a"), "ancien").unwrap();
    let id = va(
        Genre::Copie,
        &[&src.join("d")],
        &b.0.join("vers"),
        &r,
        &mut s,
    )
    .id;
    match annule(&r.journaux, &id).unwrap() {
        Annulation::Jeter { chemins, remplaces } => {
            assert!(chemins.is_empty() && remplaces == 1, "{chemins:?}");
        }
        autre => panic!("{autre:?}"),
    }
}

/// Suites au hasard, puis retour à l'état de départ, puis tout refait.
#[test]
fn suites_au_hasard() {
    if jetable().is_none() {
        return;
    }
    let mut h: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut tire = move |n: usize| {
        h ^= h << 13;
        h ^= h >> 7;
        h ^= h << 17;
        (h % n as u64) as usize
    };
    for tour in 0..40 {
        let b = Bac::new(&format!("hasard-{tour}"));
        let c = b.dossier("c");
        let lieux: Vec<PathBuf> = ["x", "y", "z"].iter().map(|n| c.join(n)).collect();
        for (i, l) in lieux.iter().enumerate() {
            fs::create_dir(l).unwrap();
            for n in ["a", "b.txt"] {
                fs::write(l.join(n), format!("{i}{n}")).unwrap();
            }
            fs::create_dir_all(l.join("d\\e")).unwrap();
            fs::write(l.join("d\\e\\f"), format!("{i}f")).unwrap();
        }
        // Les dates d'un dossier changent avec son contenu : seuls noms et contenus comptent ici.
        let vu = || {
            portrait(&c)
                .into_iter()
                .map(|(p, q)| (p, q.0))
                .collect::<BTreeMap<_, _>>()
        };
        let mut etats = vec![vu()];
        let mut faits = Vec::new();
        for _ in 0..12 {
            let l = &lieux[tire(3)];
            let contenu: Vec<_> = fs::read_dir(l).unwrap().map(|e| e.unwrap()).collect();
            if contenu.is_empty() {
                continue;
            }
            let p = contenu[tire(contenu.len())].path();
            let r = b.reglages(tire(2) == 0);
            let id = match tire(3) {
                0 => {
                    let n = format!("n{}", tire(1000));
                    let q = contenu[tire(contenu.len())].path();
                    let mut v = vec![(p.clone(), q.file_name().unwrap().to_owned())];
                    if q == p {
                        v[0].1 = n.into();
                    } else {
                        v.push((q, p.file_name().unwrap().to_owned()));
                    }
                    renomme(&v, &r).unwrap().unwrap()
                }
                g => {
                    let genre = if g == 1 {
                        Genre::Copie
                    } else {
                        Genre::Deplacement
                    };
                    let mut s = Repond::new(Choix::LesDeux);
                    va(genre, &[&p], &lieux[tire(3)], &r, &mut s).id
                }
            };
            faits.push(id);
            etats.push(vu());
        }
        let r = b.reglages(false);
        while let Some(id) = faits.pop() {
            let ici = etats.pop().unwrap();
            let refait = defait(&id, &r);
            assert_eq!(&vu(), etats.last().unwrap(), "tour {tour}, {}", faits.len());
            // Rétablir puis annuler encore ne change rien.
            if let Some(id) = refait {
                let id = defait(&id, &r).unwrap();
                assert_eq!(vu(), ici, "tour {tour}, rétabli, {}", faits.len());
                defait(&id, &r).unwrap();
                assert_eq!(&vu(), etats.last().unwrap());
            }
        }
        assert!(interrompues(&r.journaux).unwrap().is_empty());
    }
}
