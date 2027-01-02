//! Les gestes, de la touche au disque, dans une fenêtre simulée et avec les vrais programmes.
//!
//! Ceux qui effacent, déplacent, ou prennent le presse-papiers et la Corbeille demandent un disque
//! jetable : voir `OUTREVERRE_JETABLE` dans `outreverre-ops`. Les autres ne font que créer, copier
//! et renommer dans un dossier temporaire à eux.

#![allow(clippy::unwrap_used)]

use std::{fs, path::Path};

use gpui::{
    Entity, FileDropEvent, Modifiers, MouseButton, TestAppContext, VisualTestContext, point,
};

use super::*;
use crate::fenetre::{
    Depart, Etat,
    menu::Choix,
    tests::{Banc, actif, attend, pret},
};

fn ouvre<'a>(b: &Banc, cx: &'a mut TestAppContext) -> (Entity<Fenetre>, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    let depart = b.0.display().to_string();
    let (f, cx) = cx.add_window_view(|w, cx| Fenetre::new(Depart::Adresse(Some(depart)), w, cx));
    f.update(cx, |f, _| {
        let a = &mut f.ecriture.atelier;
        a.journaux = b.journaux();
        for p in [&a.travail, &a.hote] {
            assert!(
                p.exists(),
                "{} manque : lancer `cargo build` d'abord",
                p.display()
            );
        }
    });
    attend(&f, cx, "dossier lu", |f| {
        pret(f, &b.0) && f.o.vue.liste.len() == 6
    });
    (f, cx)
}

fn jetable(nom: &str) -> Option<Banc> {
    let Some(base) = std::env::var_os("OUTREVERRE_JETABLE") else {
        eprintln!("OUTREVERRE_JETABLE absente : rien à faire ici");
        return None;
    };
    Some(Banc::dans(Path::new(&base), nom))
}

fn a(f: &Fenetre, nom: &str) -> bool {
    rang(f, nom).is_some()
}

fn rang(f: &Fenetre, nom: &str) -> Option<usize> {
    let l = &f.o.vue.liste;
    (0..l.len()).find(|&i| l.entree(i).is_some_and(|e| &*e.nom == nom))
}

fn choisit(f: &Entity<Fenetre>, cx: &mut VisualTestContext, noms: &[&str]) {
    f.update(cx, |f, cx| {
        f.o.selection.vide();
        for n in noms {
            let r = rang(f, n).unwrap();
            f.o.selection.bascule(&f.o.vue.liste, r);
        }
        cx.notify();
    });
}

fn fini(f: &Fenetre) -> bool {
    f.ecriture.cours.is_empty() && f.ecriture.boite().is_none()
}

/// Milieu d'une ligne, en vue détails.
fn place(f: &Fenetre, nom: &str) -> Point<Pixels> {
    let b = f.o.defilement.0.borrow().base_handle.bounds();
    let y = f.o.hauteur() * (f.o.plan.ligne(rang(f, nom).unwrap()) as f32 + 0.5);
    point(b.left() + px(120.0), b.top() + px(y))
}

fn glisse(
    f: &Entity<Fenetre>,
    cx: &mut VisualTestContext,
    de: &str,
    vers: &str,
    touches: Modifiers,
) {
    cx.run_until_parked();
    let (a, b) = f.read_with(cx, |f, _| (place(f, de), place(f, vers)));
    cx.simulate_mouse_down(a, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(a + point(px(9.0), px(0.0)), MouseButton::Left, touches);
    cx.simulate_mouse_move(b, MouseButton::Left, touches);
    cx.simulate_mouse_up(b, MouseButton::Left, touches);
}

#[gpui::test]
fn creer_nommer_annuler(cx: &mut TestAppContext) {
    let b = Banc::new("creer");
    let (f, cx) = ouvre(&b, cx);
    cx.simulate_keystrokes("ctrl-shift-n");
    attend(&f, cx, "champ du nom ouvert", |f| {
        matches!(f.mode, Mode::Nom(_)) && actif(f).as_deref() == Some("Nouveau dossier")
    });
    // Le texte arrive bien dans le champ, pas dans la recherche de la liste.
    cx.simulate_input("bravo");
    let tape = f.read_with(cx, |f, cx| (f.saisie.read(cx).texte().to_owned(), actif(f)));
    assert_eq!(tape, ("bravo".into(), Some("Nouveau dossier".into())));
    cx.simulate_keystrokes("enter");
    attend(&f, cx, "nommé", |f| a(f, "bravo") && fini(f));
    assert!(b.0.join("bravo").is_dir());

    // Un nom interdit reste à corriger, et rien ne bouge.
    cx.simulate_keystrokes("f2");
    cx.simulate_input("a:b");
    cx.simulate_keystrokes("enter");
    f.read_with(cx, |f, _| {
        assert!(matches!(f.mode, Mode::Nom(_)) && f.o.message.is_some());
    });
    cx.simulate_keystrokes("escape");
    f.read_with(cx, |f, _| assert_eq!(f.mode, Mode::Liste));

    // Annuler puis rétablir le nom.
    cx.simulate_keystrokes("ctrl-z");
    attend(&f, cx, "nom d'avant", |f| {
        a(f, "Nouveau dossier") && fini(f)
    });
    cx.simulate_keystrokes("ctrl-y");
    attend(&f, cx, "nom rétabli", |f| a(f, "bravo") && fini(f));
}

#[gpui::test]
fn renommer_garde_l_extension(cx: &mut TestAppContext) {
    let b = Banc::new("renommer");
    let (f, cx) = ouvre(&b, cx);
    choisit(&f, cx, &["alpha.txt"]);
    cx.simulate_keystrokes("f2");
    cx.simulate_input("été");
    cx.simulate_keystrokes("enter");
    attend(&f, cx, "renommé", |f| {
        actif(f).as_deref() == Some("été.txt") && fini(f)
    });
    assert_eq!(fs::read(b.0.join("été.txt")).unwrap(), b"alpha.txt");

    // Un nom déjà pris n'écrase rien.
    cx.simulate_keystrokes("f2");
    cx.simulate_input("bravo");
    cx.simulate_keystrokes("enter");
    attend(&f, cx, "refusé", |f| f.o.message.is_some() && fini(f));
    assert_eq!(fs::read(b.0.join("bravo.txt")).unwrap(), b"bravo.txt");
    assert!(b.0.join("été.txt").exists());
}

#[gpui::test]
fn coller_sur_un_nom_pris(cx: &mut TestAppContext) {
    let b = Banc::new("coller");
    let beta = b.0.join("Beta");
    fs::write(beta.join("bravo.txt"), "ancien").unwrap();
    let (f, cx) = ouvre(&b, cx);
    let colle = |f: &Entity<Fenetre>, cx: &mut VisualTestContext| {
        let quoi = Fichiers {
            chemins: vec![b.0.join("bravo.txt"), b.0.join("alpha.txt")],
            coupe: false,
            numero: 0,
        };
        let vers = beta.clone();
        f.update(cx, |f, cx| f.colle_ceci(quoi, vers, cx));
    };
    let question = |f: &Fenetre| f.ecriture.boite().is_some();
    let contenu = |n: &str| fs::read_to_string(beta.join(n)).unwrap_or_default();

    // Entrée prend le choix sûr : garder les deux.
    colle(&f, cx);
    attend(&f, cx, "question", question);
    cx.simulate_keystrokes("enter");
    attend(&f, cx, "copié", fini);
    assert_eq!(contenu("bravo.txt"), "ancien");
    assert_eq!(contenu("bravo (2).txt"), "bravo.txt");
    assert_eq!(contenu("alpha.txt"), "alpha.txt");

    // Passer, une fois pour toutes : rien de neuf, rien de changé.
    let avant = fs::read_dir(&beta).unwrap().count();
    colle(&f, cx);
    attend(&f, cx, "question", question);
    cx.simulate_keystrokes("right right left right right");
    f.read_with(cx, |f, _| assert_eq!(f.ecriture.vise, Some(3)));
    cx.simulate_keystrokes("right enter left left enter");
    attend(&f, cx, "passé", fini);
    assert_eq!(fs::read_dir(&beta).unwrap().count(), avant);
    f.read_with(cx, |f, _| {
        let m = f.o.message.clone().unwrap_or_default();
        assert!(m.contains("2 éléments de côté"), "{m}");
    });
}

#[gpui::test]
fn prendre_et_lacher(cx: &mut TestAppContext) {
    let b = Banc::new("glisser");
    let (f, cx) = ouvre(&b, cx);
    // Appuyer sur un élément déjà choisi garde les autres ; relâcher sans bouger le laisse seul.
    choisit(&f, cx, &["alpha.txt", "bravo.txt"]);
    cx.run_until_parked();
    let p = f.read_with(cx, |f, _| place(f, "bravo.txt"));
    cx.simulate_mouse_down(p, MouseButton::Left, Modifiers::default());
    assert_eq!(f.read_with(cx, |f, _| f.o.selection.len()), 2);
    cx.simulate_mouse_up(p, MouseButton::Left, Modifiers::default());
    assert_eq!(f.read_with(cx, |f, _| f.o.selection.len()), 1);

    // Ctrl copie les deux dans le dossier.
    choisit(&f, cx, &["alpha.txt", "bravo.txt"]);
    glisse(&f, cx, "bravo.txt", "Beta", Modifiers::control());
    attend(&f, cx, "copiés", |f| {
        fini(f) && b.0.join("Beta\\alpha.txt").exists() && b.0.join("Beta\\bravo.txt").exists()
    });
    assert!(b.0.join("alpha.txt").exists() && b.0.join("bravo.txt").exists());
    assert_eq!(f.read_with(cx, |f, _| f.o.selection.len()), 2);

    // Sur place, ou sur soi-même, rien ne se passe.
    glisse(&f, cx, "alpha.txt", "Charlie.txt", Modifiers::default());
    attend(&f, cx, "sur place", fini);
    choisit(&f, cx, &["Beta"]);
    glisse(&f, cx, "Beta", "Beta", Modifiers::default());
    attend(&f, cx, "sur soi", fini);
    f.read_with(cx, |f, _| {
        assert!(f.o.vue.liste.len() == 6 && f.o.message.is_none());
    });
}

#[gpui::test]
fn recevoir_d_un_autre_programme(cx: &mut TestAppContext) {
    let b = Banc::new("recevoir");
    let (f, cx) = ouvre(&b, cx);
    let dehors = Banc::new("dehors");
    let depose = |cx: &mut VisualTestContext, ou: Point<Pixels>| {
        let v = [dehors.0.join("alpha.txt"), "relatif.txt".into()];
        let paths = ExternalPaths(v.into_iter().collect());
        cx.simulate_event(FileDropEvent::Entered {
            position: ou,
            paths,
        });
        cx.simulate_event(FileDropEvent::Pending { position: ou });
        cx.simulate_event(FileDropEvent::Submit { position: ou });
    };
    // Sur un dossier de la liste, puis ailleurs dans la liste.
    cx.run_until_parked();
    let beta = f.read_with(cx, |f, _| place(f, "Beta"));
    depose(cx, beta);
    attend(&f, cx, "dans le dossier", |f| {
        fini(f) && b.0.join("Beta\\alpha.txt").exists()
    });
    fs::write(dehors.0.join("alpha.txt"), "dehors").unwrap();
    let charlie = f.read_with(cx, |f, _| place(f, "Charlie.txt"));
    depose(cx, charlie);
    attend(&f, cx, "question", |f| f.ecriture.boite().is_some());
    cx.simulate_keystrokes("enter");
    attend(&f, cx, "ici", |f| a(f, "alpha (2).txt") && fini(f));
    // C'est une copie : l'autre programme garde les siens.
    assert!(dehors.0.join("alpha.txt").exists());
}

/// Interdit d'écrire dans ce dossier, même à un administrateur, ou le permet de nouveau.
fn interdit(d: &Path, oui: bool) {
    let mut c = std::process::Command::new("icacls");
    c.arg(d);
    if oui {
        c.args(["/deny", "*S-1-1-0:(WD,AD)"]);
    } else {
        c.args(["/remove:d", "*S-1-1-0"]);
    }
    assert!(c.output().unwrap().status.success());
}

/// Sur un serveur jetable, Windows donne vraiment les droits, sans rien demander. Ailleurs, le même
/// programme repart avec les droits ordinaires.
#[gpui::test]
fn continuer_en_administrateur(cx: &mut TestAppContext) {
    let b = Banc::new("droits");
    let (f, cx) = ouvre(&b, cx);
    let beta = b.0.join("Beta");
    let premier = |f: &Fenetre| f.ecriture.boite().map(|b| b.choix.first().unwrap().0);
    let propose = move |f: &Fenetre| premier(f) == Some(EN_ADMINISTRATEUR);
    interdit(&beta, true);
    f.update(cx, |f, _| f.ecriture.atelier.accord = Accord::Refuse);
    glisse(&f, cx, "alpha.txt", "Beta", Modifiers::control());
    attend(&f, cx, "droits proposés", propose);
    // L'accord refusé à Windows, la question revient au lieu de se perdre.
    cx.simulate_keystrokes("enter");
    f.read_with(cx, |f, _| assert!(f.ecriture.boite().is_none()));
    attend(&f, cx, "question revenue", propose);
    interdit(&beta, false);
    f.update(cx, |f, _| {
        if std::env::var_os("OUTREVERRE_JETABLE").is_some() {
            f.ecriture.atelier.accord = Accord::Demande;
        } else {
            f.ecriture.atelier.accord = Accord::Suppose;
        }
    });
    cx.simulate_keystrokes("enter");
    attend(&f, cx, "copié avec des droits", |f| {
        fini(f) && beta.join("alpha.txt").exists()
    });
    f.read_with(cx, |f, _| {
        assert_eq!(f.o.message, None);
        assert!(f.peut_defaire(Origine::Annulation));
    });
    assert!(b.0.join("alpha.txt").exists());
    assert!(
        outreverre_ops::interrompues(&b.journaux())
            .unwrap()
            .is_empty()
    );
}

#[gpui::test]
fn supprimer_pour_de_bon_demande(cx: &mut TestAppContext) {
    let b = Banc::new("definitif");
    let (f, cx) = ouvre(&b, cx);
    choisit(&f, cx, &["alpha.txt"]);
    for touches in ["shift-delete enter", "shift-delete escape"] {
        cx.simulate_keystrokes(touches);
        attend(&f, cx, "renoncé", fini);
        assert!(b.0.join("alpha.txt").exists());
    }
}

#[gpui::test]
fn menu_du_clic_droit(cx: &mut TestAppContext) {
    let b = Banc::new("menu");
    let (f, cx) = ouvre(&b, cx);
    let choix = |f: &Fenetre| f.menu.as_ref().map(|m| m.choix()).unwrap_or_default();
    let clic = |cx: &mut VisualTestContext, p| {
        cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::default());
        cx.run_until_parked();
    };

    // Sur un élément hors de la sélection : lui seul. Sur un élément choisi : tous.
    choisit(&f, cx, &["alpha.txt", "bravo.txt"]);
    cx.run_until_parked();
    let (bravo, charlie) = f.read_with(cx, |f, _| (place(f, "bravo.txt"), place(f, "Charlie.txt")));
    clic(cx, bravo);
    f.read_with(cx, |f, _| {
        assert_eq!(f.o.selection.len(), 2);
        assert!(!choix(f).contains(&Choix::Renomme) && choix(f).contains(&Choix::Jette));
    });
    cx.simulate_keystrokes("escape");
    f.read_with(cx, |f, _| {
        assert!(f.menu.is_none() && f.o.selection.len() == 2);
    });
    clic(cx, charlie);
    f.read_with(cx, |f, _| {
        assert_eq!(actif(f).as_deref(), Some("Charlie.txt"));
        assert!(choix(f).contains(&Choix::OuvreAvec));
    });

    // Un clic ailleurs le ferme.
    cx.simulate_click(bravo + point(px(500.0), px(0.0)), Modifiers::default());
    assert!(f.read_with(cx, |f, _| f.menu.is_none()));

    // Renommer par le menu, à la souris.
    clic(cx, charlie);
    let rang = f.read_with(cx, |f, _| {
        choix(f).iter().position(|c| *c == Choix::Renomme).unwrap()
    });
    // Deux filets de 9 pixels au-dessus de ce groupe, et la marge du menu.
    let p = charlie + point(px(40.0), px(4.0 + 18.0 + 32.0 * rang as f32 + 16.0));
    cx.simulate_click(p, Modifiers::default());
    f.read_with(cx, |f, _| assert!(matches!(f.mode, Mode::Nom(_))));
    cx.simulate_input("zoulou");
    cx.simulate_keystrokes("enter");
    attend(&f, cx, "renommé", |f| a(f, "zoulou.txt") && fini(f));

    // Dans le vide, puis au clavier : annuler ce nom.
    clic(cx, charlie + point(px(0.0), px(32.0 * 5.0)));
    f.read_with(cx, |f, _| {
        assert!(f.o.selection.is_empty() && choix(f).contains(&Choix::NouveauDossier));
        assert!(!choix(f).contains(&Choix::Retablit));
    });
    cx.simulate_keystrokes("down down down enter");
    attend(&f, cx, "annulé", |f| a(f, "Charlie.txt") && fini(f));

    // Maj+F10 ouvre le menu de l'élément actif, sur son premier choix.
    choisit(&f, cx, &["Beta"]);
    cx.simulate_keystrokes("shift-f10 down enter");
    attend(&f, cx, "onglet à côté", |f| f.rangs.len() == 2);
}

/// Sur un disque jetable : le presse-papiers, la Corbeille, et tout ce qui enlève.
#[gpui::test]
fn aller_et_retour_complet(cx: &mut TestAppContext) {
    let Some(b) = jetable("complet") else { return };
    let beta = b.0.join("Beta");
    let (f, cx) = ouvre(&b, cx);

    // Copier, coller au même endroit, annuler, rétablir.
    choisit(&f, cx, &["alpha.txt"]);
    cx.simulate_keystrokes("ctrl-c");
    std::thread::sleep(Duration::from_millis(500));
    cx.simulate_keystrokes("ctrl-v");
    attend(&f, cx, "copie", |f| a(f, "alpha - Copie.txt") && fini(f));
    cx.simulate_keystrokes("ctrl-z");
    attend(&f, cx, "copie annulée", |f| {
        !a(f, "alpha - Copie.txt") && fini(f)
    });
    cx.simulate_keystrokes("ctrl-y");
    attend(&f, cx, "copie rétablie", |f| {
        a(f, "alpha - Copie.txt") && fini(f)
    });

    // Couper pâlit ; coller déplace et rend le presse-papiers.
    choisit(&f, cx, &["bravo.txt"]);
    cx.simulate_keystrokes("ctrl-x");
    attend(&f, cx, "coupé", |f| f.ecriture.coupes.is_some());
    f.update(cx, |f, _| f.va(Lieu::Dossier(beta.clone())));
    attend(&f, cx, "dans Beta", |f| pret(f, &beta));
    cx.simulate_keystrokes("ctrl-v");
    attend(&f, cx, "déplacé", |f| a(f, "bravo.txt") && fini(f));
    assert!(!b.0.join("bravo.txt").exists());
    f.read_with(cx, |f, _| assert!(f.ecriture.coupes.is_none()));

    // Deux annulations d'affilée se font dans l'ordre.
    cx.simulate_keystrokes("ctrl-z ctrl-z");
    attend(&f, cx, "deux annulées", |f| fini(f) && !a(f, "bravo.txt"));
    assert!(b.0.join("bravo.txt").exists());
    assert!(!b.0.join("alpha - Copie.txt").exists());

    // Jeter deux éléments, les rendre, les rejeter.
    f.update(cx, |f, _| f.va(Lieu::Dossier(b.0.clone())));
    attend(&f, cx, "revenu", |f| {
        pret(f, &b.0) && f.o.vue.liste.len() == 6 && f.o.vue.etat == Etat::Pret
    });
    choisit(&f, cx, &["Charlie.txt", "Beta"]);
    cx.simulate_keystrokes("delete");
    attend(&f, cx, "jetés", |f| f.o.vue.liste.len() == 4 && fini(f));
    cx.simulate_keystrokes("ctrl-z");
    attend(&f, cx, "rendus", |f| f.o.vue.liste.len() == 6 && fini(f));
    assert_eq!(fs::read(beta.join("dedans.txt")).unwrap(), b"x");
    cx.simulate_keystrokes("ctrl-y");
    attend(&f, cx, "rejetés", |f| f.o.vue.liste.len() == 4 && fini(f));
    cx.simulate_keystrokes("ctrl-z");
    attend(&f, cx, "rendus encore", |f| {
        f.o.vue.liste.len() == 6 && fini(f)
    });

    // Glisser déplace, sur le même disque.
    choisit(&f, cx, &["alpha.txt"]);
    glisse(&f, cx, "alpha.txt", "Beta", Modifiers::default());
    attend(&f, cx, "glissé", |f| !a(f, "alpha.txt") && fini(f));
    assert!(beta.join("alpha.txt").exists());

    // Remplacer, puis effacer pour de bon, une fois confirmé.
    fs::write(b.0.join("alpha.txt"), "neuf").unwrap();
    attend(&f, cx, "nouvel alpha", |f| a(f, "alpha.txt"));
    choisit(&f, cx, &["alpha.txt"]);
    glisse(&f, cx, "alpha.txt", "Beta", Modifiers::default());
    attend(&f, cx, "question", |f| f.ecriture.boite().is_some());
    cx.simulate_keystrokes("right enter");
    attend(&f, cx, "remplacé", |f| !a(f, "alpha.txt") && fini(f));
    assert_eq!(fs::read(beta.join("alpha.txt")).unwrap(), b"neuf");
    choisit(&f, cx, &["Charlie.txt"]);
    cx.simulate_keystrokes("shift-delete left enter");
    attend(&f, cx, "effacé", |f| !a(f, "Charlie.txt") && fini(f));
    assert!(!b.0.join("Charlie.txt").exists() && b.0.join("bravo.txt").exists());
}
