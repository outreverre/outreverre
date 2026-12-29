//! Le vrai hôte, avec de vrais fichiers et de vraies pannes.

#![cfg(windows)]
#![allow(clippy::unwrap_used)]

use std::{
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

use outreverre_ipc::{DemandeImage, Image};
use outreverre_shell::service::Service;

fn service() -> (
    Service<&'static str, DemandeImage>,
    Receiver<(&'static str, Image)>,
) {
    let (tx, rx) = channel();
    let i = Service::new(
        env!("CARGO_BIN_EXE_outreverre-hote").into(),
        Duration::from_secs(3),
        move |cle, image| {
            let _ = tx.send((cle, image));
        },
    );
    (i, rx)
}

fn demande(chemin: &str, icone_seule: bool) -> DemandeImage {
    DemandeImage {
        cote: 48,
        icone_seule,
        chemin: chemin.encode_utf16().collect(),
    }
}

/// Un programme présent sur tout Windows.
fn programme() -> String {
    format!(
        "{}\\System32\\cmd.exe",
        std::env::var("SystemRoot").unwrap()
    )
}

#[test]
fn icone_et_vignette() {
    let (s, rx) = service();
    // Une image bleue de 64 × 32, sans bibliothèque.
    let bmp = std::env::temp_dir().join(format!("outreverre-{}.bmp", std::process::id()));
    let mut t = b"BM".to_vec();
    for x in [
        54 + 64 * 32 * 4,
        0,
        54,
        40,
        64,
        32,
        1 | 32 << 16,
        0,
        0,
        0,
        0,
        0,
        0_u32,
    ] {
        t.extend(x.to_le_bytes());
    }
    t.extend([255, 0, 0, 255].repeat(64 * 32));
    std::fs::write(&bmp, t).unwrap();
    s.demande(vec![
        ("icone", demande(&programme(), true)),
        ("vignette", demande(&bmp.display().to_string(), false)),
        ("absent", demande("C:\\n'existe pas\\x.png", false)),
    ]);
    let attend = || rx.recv_timeout(Duration::from_secs(20)).unwrap();
    let (cle, i) = attend();
    assert_eq!((cle, i.largeur, i.hauteur), ("icone", 48, 48));
    assert!(i.pixels.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
    let (cle, i) = attend();
    let _ = std::fs::remove_file(&bmp);
    assert_eq!((cle, i.largeur, i.hauteur), ("vignette", 48, 24));
    assert_eq!(i.pixels.get(..4), Some([255, 0, 0, 255].as_slice()));
    assert_eq!(attend(), ("absent", Image::default()));
}

#[test]
fn un_hote_plante_ou_fige_est_remplace() {
    let (s, rx) = service();
    let bon = || demande(&programme(), true);
    s.demande(vec![
        ("plante", demande("?plante", true)),
        ("apres", bon()),
        ("fige", demande("?fige", true)),
        ("fin", bon()),
    ]);
    let depart = Instant::now();
    for (voulu, vide) in [
        ("plante", true),
        ("apres", false),
        ("fige", true),
        ("fin", false),
    ] {
        let (cle, i) = rx.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!((cle, i.pixels.is_empty()), (voulu, vide));
    }
    assert!(depart.elapsed() < Duration::from_secs(15));
}
