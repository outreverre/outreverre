//! Vraie Corbeille, sur un disque jetable seulement : voir `OUTREVERRE_JETABLE` dans
//! `outreverre-ops`.

#![cfg(windows)]
#![allow(clippy::unwrap_used)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use outreverre_ops::restaure;
use outreverre_shell::hote::{Jete, jette};

fn hote() -> PathBuf {
    // Dans la machine virtuelle, l'hôte est à côté de l'essai.
    std::env::var_os("OUTREVERRE_HOTE")
        .map_or_else(|| env!("CARGO_BIN_EXE_outreverre-hote").into(), Into::into)
}

#[test]
fn jeter_puis_restaurer() {
    let Some(base) = std::env::var_os("OUTREVERRE_JETABLE").map(PathBuf::from) else {
        eprintln!("OUTREVERRE_JETABLE absente : rien à faire ici");
        return;
    };
    let base = base.join(format!("outreverre-corbeille-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let (d, f, temoin) = (base.join("d"), base.join("é.txt"), base.join("temoin"));
    fs::create_dir(&d).unwrap();
    fs::create_dir(&temoin).unwrap();
    fs::write(temoin.join("intact"), "x").unwrap();
    fs::write(d.join("dedans"), "contenu").unwrap();
    fs::write(&f, "accent").unwrap();
    let j = d.join("j");
    let lie = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([&j, &temoin])
        .output()
        .unwrap();
    assert!(lie.status.success());

    let absent = base.join("absent");
    let v = jette(&hote(), &[d.clone(), absent, f.clone()]).unwrap();
    let [Jete::Corbeille(rd), Jete::Erreur(_), Jete::Corbeille(rf)] = v.as_slice() else {
        panic!("{v:?}");
    };
    assert!(!d.exists() && !f.exists());
    assert_eq!(fs::read_to_string(rf).unwrap(), "accent");
    assert_eq!(fs::read_to_string(temoin.join("intact")).unwrap(), "x");

    // La place reprise entre-temps ne s'écrase pas.
    fs::write(&f, "nouveau").unwrap();
    assert!(restaure(Path::new(rf), &f).is_err());
    assert_eq!(fs::read_to_string(&f).unwrap(), "nouveau");
    fs::remove_file(&f).unwrap();
    restaure(Path::new(rf), &f).unwrap();
    restaure(Path::new(rd), &d).unwrap();
    assert_eq!(fs::read_to_string(&f).unwrap(), "accent");
    assert_eq!(fs::read_to_string(d.join("dedans")).unwrap(), "contenu");
    assert!(j.join("intact").exists());
    assert!(restaure(&f, &d).is_err());

    // Par le réseau, pas de Corbeille : rien ne doit partir.
    let p = f.to_str().unwrap();
    let reseau = PathBuf::from(format!(r"\\localhost\{}${}", &p[..1], &p[2..]));
    if reseau.exists() {
        let v = jette(&hote(), std::slice::from_ref(&reseau)).unwrap();
        assert_eq!(v, [Jete::SansCorbeille]);
        assert!(f.exists());
        println!("réseau vérifié");
    } else {
        eprintln!("partage d'administration absent : cas du réseau non vérifié");
    }
    fs::remove_dir(&j).unwrap();
    fs::remove_dir_all(&base).unwrap();
}
