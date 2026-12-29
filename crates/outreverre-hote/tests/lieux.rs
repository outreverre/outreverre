//! Lieux du Shell, lus par le vrai hôte.

#![cfg(windows)]
#![allow(clippy::unwrap_used)]

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::channel,
    time::{Duration, Instant},
};

use outreverre_core::{Adresse, Tri};
use outreverre_shell::{
    Dossier, Etat, Lieu, Source,
    hote::{contenu, ouvre},
    lieux::{self, Cible},
};

fn hote() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_outreverre-hote"))
}

/// Dossier temporaire, effacé à la fin. Son nom est à nous, et neuf.
struct Bac(PathBuf);

impl Bac {
    fn new(nom: &str) -> Self {
        let p = std::env::temp_dir().join(format!("outreverre-{nom}-{}", std::process::id()));
        std::fs::create_dir(&p).unwrap();
        // Forme longue : le Shell ne rend jamais les noms courts.
        let long = std::fs::canonicalize(&p).unwrap();
        Self(long.to_str().unwrap().trim_start_matches(r"\\?\").into())
    }
}

impl Drop for Bac {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Une archive avec un fichier à la racine et un autre dans un dossier, faite par Windows.
fn archive(b: &Bac) -> PathBuf {
    let src = b.0.join("src");
    std::fs::create_dir_all(src.join("Été")).unwrap();
    std::fs::write(src.join("lisez.txt"), "bonjour").unwrap();
    std::fs::write(src.join("Été").join("note.txt"), "12345").unwrap();
    let zip = b.0.join("Essai.zip");
    let tar = format!(
        "{}\\System32\\tar.exe",
        std::env::var("SystemRoot").unwrap()
    );
    let fait = Command::new(tar)
        .args(["-a", "-c", "-f"])
        .arg(&zip)
        .arg("-C")
        .arg(&src)
        .args(["lisez.txt", "Été"])
        .status()
        .unwrap();
    assert!(fait.success());
    zip
}

#[test]
fn une_archive_se_parcourt() {
    let b = Bac::new("zip");
    let zip = archive(&b);
    assert!(matches!(lieux::archive(&zip), Some(Lieu::Virtuel(v)) if v.nom == "Essai.zip"));
    assert!(lieux::archive(&b.0.join("src").join("lisez.txt")).is_none());
    let v = contenu(hote(), zip.to_str().unwrap()).unwrap();
    let vu: Vec<_> = v.iter().map(|e| (&*e.nom, e.est_dossier())).collect();
    assert!(
        vu.contains(&("lisez.txt", false)) && vu.contains(&("Été", true)),
        "{vu:?}"
    );
    let dossier = v.iter().find(|e| e.est_dossier()).unwrap();
    let Some(Adresse::Shell(a)) = &dossier.adresse else {
        panic!("{dossier:?}")
    };
    let dedans = contenu(hote(), a).unwrap();
    assert_eq!(dedans.len(), 1);
    assert_eq!((&*dedans[0].nom, dedans[0].taille), ("note.txt", 5));

    // La même adresse, tapée à la main, retrouve le chemin complet.
    let Ok(Cible::Lieu(l)) = lieux::comprend(a, &Lieu::CePc, hote()) else {
        panic!("{a}")
    };
    let noms: Vec<_> = l.etapes().into_iter().map(|(n, _)| n).collect();
    let fin = noms.get(noms.len() - 3..).unwrap();
    assert_eq!(
        fin,
        [
            b.0.file_name().unwrap().to_str().unwrap(),
            "Essai.zip",
            "Été"
        ]
    );
}

#[test]
fn noms_du_shell() {
    let va = |t: &str| lieux::comprend(t, &Lieu::CePc, hote());
    let win = std::env::var("SystemRoot").unwrap();
    let Ok(Cible::Lieu(l)) = va("shell:Windows") else {
        panic!("Windows")
    };
    assert!(l.adresse().eq_ignore_ascii_case(&win));
    assert_eq!(va("shell:MyComputerFolder"), Ok(Cible::Lieu(Lieu::CePc)));
    let Ok(Cible::Lieu(Lieu::Virtuel(v))) = va("shell:NetworkPlacesFolder") else {
        panic!("réseau")
    };
    assert_eq!((v.parent, v.adresse.as_str()), (Lieu::CePc, lieux::RESEAU));
    assert!(va("shell:n'existe pas").is_err());
    assert!(ouvre(hote(), "C:\\n'existe pas").is_err());
}

#[test]
fn ce_pc_contient_les_disques() {
    let v = contenu(hote(), lieux::CE_PC).unwrap();
    assert!(
        v.iter()
            .any(|e| matches!(&e.adresse, Some(Adresse::Disque(d)) if d.ends_with(":\\")))
    );
}

#[test]
fn un_lieu_qui_plante_ou_se_fige_ne_retient_rien() {
    let lance = |adresse: &str| {
        let (tx, rx) = channel();
        let source = Source::Shell {
            hote: hote().into(),
            adresse: adresse.into(),
        };
        let d = Dossier::ouvre(source, Tri::default(), false, move |v| {
            let _ = tx.send(v.etat);
        });
        (d.unwrap(), rx)
    };
    let (_d, rx) = lance("?plante");
    let etat = rx.recv_timeout(Duration::from_secs(20)).unwrap();
    assert!(matches!(etat, Etat::Erreur(_)), "{etat:?}");

    let (d, rx) = lance("?fige");
    std::thread::sleep(Duration::from_millis(300));
    let depart = Instant::now();
    drop(d);
    // Le canal se ferme quand le fil est fini, hôte compris.
    assert!(rx.recv_timeout(Duration::from_secs(20)).is_err());
    assert!(depart.elapsed() < Duration::from_secs(2));
}

#[test]
fn proprietes_d_un_son() {
    use outreverre_ipc::DemandeProprietes;
    use outreverre_shell::service::Service;

    // Deux secondes de silence, avec un artiste dans ses étiquettes.
    let b = Bac::new("son");
    let wav = b.0.join("silence.wav");
    let (cadence, n) = (8000_u32, 16_000_u32);
    let mut t = b"RIFF".to_vec();
    t.extend((36 + n).to_le_bytes());
    t.extend(b"WAVEfmt ");
    t.extend(16_u32.to_le_bytes());
    t.extend([1, 0, 1, 0]);
    t.extend(cadence.to_le_bytes());
    t.extend(cadence.to_le_bytes());
    t.extend([1, 0, 8, 0]);
    t.extend(b"data");
    t.extend(n.to_le_bytes());
    t.resize(t.len() + n as usize, 128);
    std::fs::write(&wav, t).unwrap();

    let (tx, rx) = channel();
    let s = Service::new(hote().into(), Duration::from_secs(10), move |c: u8, r| {
        let _ = tx.send((c, r));
    });
    let demande = |adresse: &str| DemandeProprietes {
        adresse: adresse.into(),
        noms: vec!["System.Media.Duration".into(), "System.N'existe.Pas".into()],
    };
    s.demande(vec![
        (1, demande(wav.to_str().unwrap())),
        (2, demande("?plante")),
        (3, demande("C:\\n'existe pas")),
    ]);
    let attend = || rx.recv_timeout(Duration::from_secs(20)).unwrap();
    let (c, r) = attend();
    assert_eq!((c, r.0), (1, vec!["00:00:02".into(), String::new()]));
    let (c, r) = attend();
    assert_eq!((c, r.0.len()), (2, 0));
    let (c, r) = attend();
    assert_eq!((c, r.0), (3, vec![String::new(); 2]));
}

#[test]
fn epingles_lisibles() {
    // Un compte neuf peut n'en avoir aucune : seule la lecture compte.
    let v = outreverre_shell::hote::epingles(hote()).unwrap();
    assert!(v.iter().all(|e| !e.nom.is_empty()));
    eprintln!("{} épingles", v.len());
}
