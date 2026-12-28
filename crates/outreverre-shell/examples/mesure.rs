//! Mesure la lecture d'un grand dossier d'essai.
//!
//! `cargo run --release -p outreverre-shell --example mesure -- <dossier> [nombre]`
//! Crée le dossier et ses fichiers vides s'il n'existe pas. Ne touche jamais à un dossier existant.

#[cfg(windows)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
fn main() {
    use outreverre_core::{Cle, Selection, Sens, Tri};
    use outreverre_shell::{Dossier, Etat};
    use std::{fs, path::PathBuf, sync::mpsc::channel, time::Instant};

    let mut args = std::env::args_os().skip(1);
    let chemin = PathBuf::from(args.next().expect("dossier attendu"));
    let nombre: usize = args
        .next()
        .and_then(|n| n.to_str()?.parse().ok())
        .unwrap_or(100_000);
    if !chemin.exists() {
        fs::create_dir_all(&chemin).unwrap();
        std::thread::scope(|s| {
            for f in 0..8 {
                let c = &chemin;
                s.spawn(move || {
                    for i in (f..nombre).step_by(8) {
                        let ext = ["txt", "jpg", "pdf", "docx"].get(i % 4).unwrap();
                        fs::File::create(c.join(format!("Fichier d'essai {i}.{ext}"))).unwrap();
                    }
                });
            }
        });
    }
    for passe in 1..=5 {
        let (tx, rx) = channel();
        let t = Instant::now();
        let d = Dossier::ouvre(chemin.clone(), Tri::default(), false, move |v| {
            let _ = tx.send((Instant::now(), v));
        })
        .unwrap();
        let (premier, v) = rx.recv().unwrap();
        let n = v.liste.len();
        let (fini, v) = rx.iter().find(|(_, v)| v.etat != Etat::EnCours).unwrap();
        let ms = |a: Instant| (a - t).as_secs_f64() * 1000.0;
        let depart = Instant::now();
        d.trie(Tri {
            cle: Cle::Type,
            sens: Sens::Decroissant,
        });
        let (trie, v2) = rx.recv().unwrap();
        let tri = (trie - depart).as_secs_f64() * 1000.0;

        // Ce que le fil d'interface fait lui-même.
        let chrono = |f: &mut dyn FnMut()| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1000.0
        };
        let mut s = Selection::default();
        let tout = chrono(&mut || s.tout(&v.liste));
        let suit = chrono(&mut || s.suit(&v.liste, &v2.liste));
        let cherche = chrono(&mut || assert!(v.liste.cherche("zz", 0).is_none()));
        let total = v.liste.len();
        let mut ancienne = Some(v);
        let lache = chrono(&mut || drop(ancienne.take()));
        println!(
            "passe {passe} : premier lot {n} en {:.1} ms, {total} en {:.0} ms, nouveau tri {tri:.0} ms | interface : tout {tout:.1}, suivre {suit:.1}, chercher {cherche:.1}, lâcher {lache:.1} ms",
            ms(premier),
            ms(fini),
        );
    }
}

#[cfg(not(windows))]
fn main() {}
