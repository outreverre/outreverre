//! Essai de coupure de courant, à lancer dans une machine virtuelle jetable.
//!
//! `coupure prepare|va|verifie|reprend <source> <destination> <journaux> [fichiers]`
//!
//! Le contenu de chaque fichier se déduit de son numéro : vérifier ne demande aucune référence.

#![allow(clippy::unwrap_used, clippy::panic)]

#[cfg(windows)]
fn main() {
    use outreverre_ops::{
        Choix, Conflit, Controle, Echec, Reaction, Reglages, Suivi, execute, interrompues,
        journal::{Genre, Ordre},
    };
    use std::{fs, path::Path, time::Instant};

    struct S;
    impl Suivi for S {
        fn conflit(&mut self, c: &Conflit) -> Choix {
            println!("conflit inattendu : {c:?}");
            Choix::Passe
        }
        fn echec(&mut self, e: &Echec) -> Reaction {
            println!("échec : {e:?}");
            Reaction::Passe
        }
    }
    let contenu = |i: usize| {
        let taille = [100, 6000, 80_000, 1_500_000].get(i % 4).unwrap() + i;
        (0..taille)
            .map(|k| (k.wrapping_mul(31) ^ i ^ (k >> 8)) as u8)
            .collect::<Vec<_>>()
    };
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [mode, source, vers, journaux, reste @ ..] = a.as_slice() else {
        panic!("arguments")
    };
    let n: usize = reste.first().map_or(400, |n| n.parse().unwrap());
    let nom = |i: usize| format!("lot\\s{}\\f{i}", i % 9);
    let (source, vers) = (Path::new(source), Path::new(vers));
    let r = Reglages {
        journaux: journaux.into(),
        sans_raccourci: true,
    };
    match mode.as_str() {
        "prepare" => {
            for d in [source.join("lot"), vers.join("lot"), journaux.into()] {
                let _ = fs::remove_dir_all(d);
            }
            fs::create_dir_all(vers).unwrap();
            for i in 0..n {
                let p = source.join(nom(i));
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                fs::write(&p, contenu(i)).unwrap();
                fs::File::options()
                    .write(true)
                    .open(p)
                    .unwrap()
                    .sync_all()
                    .unwrap();
            }
            println!("prêt : {n} fichiers");
        }
        "va" => {
            let o = Ordre {
                genre: Genre::Deplacement,
                sources: vec![source.join("lot")],
                vers: vers.into(),
            };
            let t = Instant::now();
            let b = execute(&o, &r, &mut S, &Controle::default()).unwrap();
            println!("{b:?} en {:?}", t.elapsed());
        }
        "verifie" => {
            let (mut ici, mut la) = (0, 0);
            for i in 0..n {
                let bon = contenu(i);
                let s = fs::read(source.join(nom(i))).ok();
                let v = fs::read(vers.join(nom(i))).ok();
                let (s_bon, v_bon) = (s.as_ref() == Some(&bon), v.as_ref() == Some(&bon));
                ici += usize::from(s_bon);
                la += usize::from(v_bon);
                if !s_bon && !v_bon {
                    println!("PERDU : {i}");
                }
                if v.is_some() && !v_bon {
                    println!("INCOMPLET : {i}");
                }
            }
            println!("source {ici}, destination {la}, sur {n}");
        }
        "reprend" => {
            for i in interrompues(&r.journaux).unwrap() {
                println!("repris après {} gestes", i.faits());
                let b = i.reprend(&r, &mut S, &Controle::default()).unwrap();
                println!("{b:?}");
            }
        }
        m => panic!("{m}"),
    }
}

#[cfg(not(windows))]
fn main() {}
