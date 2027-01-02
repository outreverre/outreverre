//! Le vrai programme, à travers ses tuyaux. Sur un disque jetable seulement : voir
//! `OUTREVERRE_JETABLE` dans `outreverre-ops`.

#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use outreverre_ipc::travail::{Consigne, Fin, Reponse, Suite, Travail};

fn bac(nom: &str) -> Option<PathBuf> {
    let Some(base) = std::env::var_os("OUTREVERRE_JETABLE") else {
        eprintln!("OUTREVERRE_JETABLE absente : rien à faire ici");
        return None;
    };
    let p = Path::new(&base).join(format!("outreverre-{nom}-{}", std::process::id()));
    fs::create_dir(&p).unwrap();
    for d in ["a", "b"] {
        fs::create_dir(p.join(d)).unwrap();
        fs::write(p.join(d).join("f"), d).unwrap();
    }
    fs::write(p.join("a\\g"), "g").unwrap();
    Some(p)
}

fn lance(b: &Path, t: &Travail) -> Child {
    // Dans la machine virtuelle, le programme est à côté de l'essai.
    let programme = std::env::var_os("OUTREVERRE_TRAVAIL")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_outreverre-travail").into());
    let mut e = Command::new(programme)
        .arg(b.join("journaux"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    t.ecrit(e.stdin.as_mut().unwrap()).unwrap();
    e
}

/// Va jusqu'au bout. Répond aux questions avec `f`.
fn suit(mut e: Child, mut f: impl FnMut(&Suite) -> Reponse) -> Suite {
    let (mut vers, mut de) = (e.stdin.take().unwrap(), e.stdout.take().unwrap());
    loop {
        let s = Suite::lit(&mut de).unwrap();
        match s {
            Suite::Total { .. } | Suite::Avance { .. } => {}
            Suite::Conflit { .. } | Suite::Echec { .. } => Consigne::Reponse {
                choix: f(&s),
                pour_tous: false,
            }
            .ecrit(&mut vers)
            .unwrap(),
            Suite::Fin(_) | Suite::Refus(_) | Suite::Cede(_) | Suite::Jetes(_) => {
                assert!(e.wait().unwrap().success());
                return s;
            }
        }
    }
}

fn fin(s: Suite) -> Fin {
    match s {
        Suite::Fin(f) => f,
        s => panic!("{s:?}"),
    }
}

fn t(p: impl AsRef<Path>) -> String {
    p.as_ref().to_str().unwrap().to_owned()
}

#[test]
fn questions_et_annulation() {
    let Some(b) = bac("questions") else { return };
    let sources = vec![t(b.join("a\\f")), t(b.join("a\\g")), t(b.join("absent"))];
    let vers = t(b.join("b"));
    let mut vu = Vec::new();
    let f = fin(suit(lance(&b, &Travail::Copie { sources, vers }), |s| {
        vu.push(s.clone());
        match s {
            Suite::Conflit { .. } => Reponse::LesDeux,
            _ => Reponse::Passe,
        }
    }));
    assert_eq!((f.faits, f.echecs), (2, 1), "{f:?}");
    let conflit = Suite::Conflit {
        source: t(b.join("a\\f")),
        finale: t(b.join("b\\f")),
        remplacable: true,
    };
    assert!(vu.len() == 2 && vu.contains(&conflit), "{vu:?}");
    assert_eq!(fs::read(b.join("b\\f")).unwrap(), b"b");
    let f = fin(suit(lance(&b, &Travail::Annule(f.id)), |s| panic!("{s:?}")));
    let mut v = f.a_jeter;
    v.sort();
    assert_eq!(v, [t(b.join("b\\f (2)")), t(b.join("b\\g"))]);

    let r = suit(lance(&b, &Travail::Annule("inconnu".into())), |_| {
        Reponse::Passe
    });
    assert!(matches!(r, Suite::Refus(_)), "{r:?}");
    let noms = vec![(t(b.join("a\\f")), "n".into())];
    let f = fin(suit(lance(&b, &Travail::Renomme(noms)), |s| {
        panic!("{s:?}")
    }));
    assert!(b.join("a\\n").exists());
    fin(suit(lance(&b, &Travail::Annule(f.id)), |s| panic!("{s:?}")));
    assert!(b.join("a\\f").exists());
    fs::remove_dir_all(b).unwrap();
}

/// Interdit d'écrire dans ce dossier, même à un administrateur, ou le permet de nouveau.
fn interdit(d: &Path, oui: bool) {
    let mut c = Command::new("icacls");
    c.arg(d);
    if oui {
        c.args(["/deny", "*S-1-1-0:(WD,AD)"]);
    } else {
        c.args(["/remove:d", "*S-1-1-0"]);
    }
    assert!(c.output().unwrap().status.success());
}

/// Ce qui manque de droits se cède en entier, et se finit ailleurs.
#[test]
fn ceder_puis_finir() {
    let Some(b) = bac("cede") else { return };
    let vers = b.join("b");
    interdit(&vers, true);
    let cede = |t: &Travail| {
        let s = suit(lance(&b, t), |s| {
            assert!(matches!(s, Suite::Echec { droits: true, .. }), "{s:?}");
            Reponse::Cede
        });
        match s {
            Suite::Cede(t) => t,
            s => panic!("{s:?}"),
        }
    };
    // Un fichier, pas un dossier : le serveur de GitHub a le privilège d'en créer malgré tout.
    let fichier = Travail::CreeFichier {
        parent: t(&vers),
        nom: "n".into(),
        contenu: Vec::new(),
    };
    assert_eq!(cede(&fichier), fichier);
    let noms = Travail::Renomme(vec![(t(vers.join("f")), "x".into())]);
    interdit(&vers, false);
    fin(suit(lance(&b, &noms), |s| panic!("{s:?}")));
    interdit(&vers, true);
    let reste = cede(&Travail::Copie {
        sources: vec![t(b.join("a\\f")), t(b.join("a\\g"))],
        vers: t(&vers),
    });
    assert!(matches!(reste, Travail::Poursuit(_)), "{reste:?}");
    assert!(!vers.join("f").exists() && !vers.join("g").exists());
    // Toujours pas les droits : on peut encore céder, autant de fois qu'il faut.
    assert_eq!(cede(&reste), reste);
    interdit(&vers, false);
    let f = fin(suit(lance(&b, &reste), |s| panic!("{s:?}")));
    assert_eq!((f.faits, f.echecs), (2, 0), "{f:?}");
    assert_eq!(fs::read(vers.join("g")).unwrap(), b"g");
    // Une seule opération, donc une seule annulation.
    let f = fin(suit(lance(&b, &Travail::Annule(f.id)), |s| panic!("{s:?}")));
    assert_eq!(f.a_jeter.len(), 2, "{f:?}");
    fs::remove_dir_all(b).unwrap();
}

/// La fenêtre se ferme en plein travail : il finit, sans rien remplacer.
#[test]
fn survit_a_la_fenetre() {
    let Some(b) = bac("survit") else { return };
    let mut e = lance(
        &b,
        &Travail::Deplace {
            sources: vec![t(b.join("a\\f")), t(b.join("a\\g"))],
            vers: t(b.join("b")),
        },
    );
    drop((e.stdin.take(), e.stdout.take()));
    let limite = Instant::now() + Duration::from_secs(20);
    while e.try_wait().unwrap().is_none() {
        assert!(Instant::now() < limite);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(fs::read(b.join("a\\f")).unwrap(), b"a");
    assert_eq!(fs::read(b.join("b\\f")).unwrap(), b"b");
    assert_eq!(fs::read(b.join("b\\g")).unwrap(), b"g");
    assert!(!b.join("a\\g").exists());
    fs::remove_dir_all(b).unwrap();
}
