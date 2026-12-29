//! Lieux du Shell, lus par le vrai hôte.

#![cfg(windows)]
#![allow(clippy::unwrap_used)]

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::channel,
    time::{Duration, Instant},
};

use outreverre_core::{Adresse, Cle, Propriete, Sens, Tri};
use outreverre_shell::{
    Dossier, Etat, Lieu, Source, Vue,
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

/// Écrit quelques secondes de silence.
fn silence(wav: &Path, secondes: u32) {
    let (cadence, n) = (8000_u32, 8000 * secondes);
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
    std::fs::write(wav, t).unwrap();
}

type Voulu<'a> = &'a dyn Fn(&Vue, &[&str]) -> bool;

fn suit(source: Source, tri: Tri) -> (Dossier, impl Fn(Voulu<'_>)) {
    let (tx, rx) = channel::<Vue>();
    let d = Dossier::ouvre(source, tri, false, move |v| {
        let _ = tx.send(v);
    });
    (d.unwrap(), move |f| {
        loop {
            let v = rx.recv_timeout(Duration::from_secs(20)).unwrap();
            let noms: Vec<_> = (0..v.liste.len())
                .map(|i| &*v.liste.entree(i).unwrap().nom)
                .collect();
            eprintln!("{:?}, {} à lire : {noms:?}", v.etat, v.a_lire);
            if f(&v, &noms) {
                return;
            }
        }
    })
}

#[test]
fn tri_par_duree() {
    let b = Bac::new("durees");
    for (nom, s) in [("a.wav", 10), ("b.wav", 2), ("c.wav", 3)] {
        silence(&b.0.join(nom), s);
    }
    std::fs::write(b.0.join("0.txt"), "x").unwrap();
    let source = Source::Disque {
        chemin: b.0.clone(),
        hote: hote().into(),
    };
    let tri = |sens| Tri {
        cle: Cle::Propriete(Propriete::Duree),
        sens,
    };
    let (d, attend) = suit(source, tri(Sens::Croissant));
    attend(&|v, n| v.a_lire == 0 && n == ["b.wav", "c.wav", "a.wav", "0.txt"]);
    d.trie(tri(Sens::Decroissant));
    attend(&|v, n| v.a_lire == 0 && n == ["a.wav", "c.wav", "b.wav", "0.txt"]);
    // Un fichier réécrit reprend sa place.
    silence(&b.0.join("b.wav"), 5);
    attend(&|v, n| v.a_lire == 0 && n == ["a.wav", "b.wav", "c.wav", "0.txt"]);
}

/// Un document Word, réduit à ce qui porte ses propriétés.
fn document(b: &Bac, nom: &str, auteurs: &str, pages: u32) {
    let src = b.0.join("src");
    let ecrit = |chemin: &str, texte: &str| {
        let p = src.join(chemin);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let entete = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
        std::fs::write(p, format!("{entete}{texte}")).unwrap();
    };
    let paquet = "http://schemas.openxmlformats.org/package/2006";
    let bureau = "http://schemas.openxmlformats.org/officeDocument/2006";
    let mot = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
    ecrit(
        "[Content_Types].xml",
        &format!(
            r#"<Types xmlns="{paquet}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="{mot}"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/></Types>"#
        ),
    );
    ecrit(
        "_rels/.rels",
        &format!(
            r#"<Relationships xmlns="{paquet}/relationships"><Relationship Id="r1" Type="{bureau}/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="r2" Type="{paquet}/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="r3" Type="{bureau}/relationships/extended-properties" Target="docProps/app.xml"/></Relationships>"#
        ),
    );
    ecrit(
        "docProps/core.xml",
        &format!(
            r#"<cp:coreProperties xmlns:cp="{paquet}/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Titre de {nom}</dc:title><dc:creator>{auteurs}</dc:creator></cp:coreProperties>"#
        ),
    );
    ecrit(
        "docProps/app.xml",
        &format!(
            r#"<Properties xmlns="{bureau}/extended-properties"><Pages>{pages}</Pages></Properties>"#
        ),
    );
    ecrit(
        "word/document.xml",
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body/></w:document>"#,
    );
    let zip = b.0.join("document.zip");
    let tar = format!(
        "{}\\System32\\tar.exe",
        std::env::var("SystemRoot").unwrap()
    );
    let fait = Command::new(tar)
        .args(["-a", "-c", "-f"])
        .arg(&zip)
        .arg("-C")
        .arg(&src)
        .arg("*")
        .status()
        .unwrap();
    assert!(fait.success());
    std::fs::rename(zip, b.0.join(nom)).unwrap();
}

/// Office apporte à Windows de quoi lire ses documents. Sans lui, il n'y a rien à trier.
fn windows_lit_les_documents() -> bool {
    let cle =
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\PropertySystem\PropertyHandlers\.docx";
    let r = Command::new("reg").args(["query", cle]).output();
    r.is_ok_and(|r| r.status.success())
}

#[test]
fn tri_des_documents() {
    if !windows_lit_les_documents() {
        eprintln!("Office absent : rien à vérifier");
        return;
    }
    let b = Bac::new("documents");
    let dossier = Bac::new("documents-tri");
    for (nom, auteurs, pages) in [
        ("a.docx", "Zoé", 12),
        ("b.docx", "Ali; Zoé", 3),
        ("c.docx", "Bea", 100),
    ] {
        document(&b, nom, auteurs, pages);
        std::fs::rename(b.0.join(nom), dossier.0.join(nom)).unwrap();
    }
    let source = Source::Disque {
        chemin: dossier.0.clone(),
        hote: hote().into(),
    };
    let tri = |p| Tri {
        cle: Cle::Propriete(p),
        sens: Sens::Croissant,
    };
    let (d, attend) = suit(source, tri(Propriete::Pages));
    attend(&|v, n| v.a_lire == 0 && n == ["b.docx", "a.docx", "c.docx"]);
    d.trie(tri(Propriete::Auteur));
    attend(&|v, n| v.a_lire == 0 && n == ["b.docx", "c.docx", "a.docx"]);
    d.trie(tri(Propriete::Titre));
    attend(&|v, n| v.a_lire == 0 && n == ["a.docx", "b.docx", "c.docx"]);
}

#[test]
fn un_lieu_du_shell_se_suit() {
    let b = Bac::new("suivi");
    std::fs::write(b.0.join("un"), "x").unwrap();
    let source = Source::Shell {
        hote: hote().into(),
        adresse: b.0.to_str().unwrap().into(),
    };
    let (_d, attend) = suit(source, Tri::default());
    attend(&|v, n| v.etat == Etat::Pret && n == ["un"]);
    std::fs::write(b.0.join("deux"), "x").unwrap();
    attend(&|_, n| n == ["deux", "un"]);
    std::fs::remove_file(b.0.join("un")).unwrap();
    attend(&|_, n| n == ["deux"]);
}

#[test]
fn une_archive_remplacee_se_relit() {
    let b = Bac::new("rezip");
    let zip = archive(&b);
    let source = Source::Shell {
        hote: hote().into(),
        adresse: zip.to_str().unwrap().into(),
    };
    let (_d, attend) = suit(source, Tri::default());
    attend(&|v, n| v.etat == Etat::Pret && n == ["Été", "lisez.txt"]);
    let tar = format!(
        "{}\\System32\\tar.exe",
        std::env::var("SystemRoot").unwrap()
    );
    let fait = Command::new(tar)
        .args(["-a", "-c", "-f"])
        .arg(&zip)
        .arg("-C")
        .arg(b.0.join("src"))
        .arg("lisez.txt")
        .status()
        .unwrap();
    assert!(fait.success());
    attend(&|_, n| n == ["lisez.txt"]);
}

#[test]
fn proprietes_d_un_son() {
    use outreverre_ipc::DemandeProprietes;
    use outreverre_shell::service::Service;

    let b = Bac::new("son");
    let wav = b.0.join("silence.wav");
    silence(&wav, 2);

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
