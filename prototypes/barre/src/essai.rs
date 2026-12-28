//! L'essai : focus, placement, échelle, repos. Rien n'est supposé, tout est relu dans Windows.

use std::{
    error::Error,
    fmt::Write as _,
    path::Path,
    sync::atomic::Ordering::Relaxed,
    time::{Duration, Instant},
};

use gpui::AsyncApp;
use windows::Win32::Foundation::{HWND, RECT};

use crate::{
    barre::{self, Barre},
    scene::NUIT,
    verre::{self, Atelier},
    win,
};

/// Vrais clics envoyés à chaque barre.
const CLICS: u32 = 10;

type Res<T> = Result<T, Box<dyn Error>>;

async fn attend(cx: &AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

fn rect(r: RECT) -> String {
    format!(
        "({}, {}) {} x {}",
        r.left,
        r.top,
        r.right - r.left,
        r.bottom - r.top
    )
}

/// Ce qu'un vrai clic a produit.
enum Clic {
    /// Clic reçu par la barre ? Premier plan inchangé ?
    Fait { recu: bool, focus_garde: bool },
    /// L'utilisateur n'a pas lâché la souris, ou une fenêtre couvre la barre.
    Impossible(&'static str),
}

impl std::fmt::Display for Clic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Fait { recu, focus_garde } => write!(
                f,
                "clic {}, focus {}",
                if *recu { "reçu" } else { "PERDU" },
                if *focus_garde { "gardé" } else { "VOLÉ" }
            ),
            Self::Impossible(raison) => write!(f, "non essayé : {raison}"),
        }
    }
}

async fn clique(b: &Barre, cx: &AsyncApp) -> Res<Clic> {
    // Ne jamais cliquer pendant que quelqu'un se sert du poste.
    let mut essais = 0;
    while win::inactivite_ms() < 2000 {
        essais += 1;
        if essais > 600 {
            return Ok(Clic::Impossible("saisie continue pendant deux minutes"));
        }
        attend(cx, 200).await;
    }
    let avant = win::premier_plan();
    let clics = b.compteurs.clics.load(Relaxed);
    let Some(pointeur) = win::clique_au_centre(b.hwnd)? else {
        return Ok(Clic::Impossible("une fenêtre couvre la barre"));
    };
    attend(cx, 250).await;
    let apres = win::premier_plan();
    win::remet_pointeur(pointeur);
    if apres == b.hwnd && avant != b.hwnd {
        win::rend_premier_plan(avant);
        attend(cx, 100).await;
    }
    Ok(Clic::Fait {
        recu: b.compteurs.clics.load(Relaxed) == clics + 1,
        focus_garde: apres == avant,
    })
}

fn decrit(r: &mut String, nom: usize, b: &Barre) -> Res<()> {
    let e = win::etat(b.hwnd)?;
    writeln!(
        r,
        "  barre {nom} : {} ; attendu {} ; {} ; écran {} ppp, fenêtre {} ppp, GPUI {} % ; au-dessus : {}",
        rect(e.rect),
        rect(e.attendu),
        if e.rect == e.attendu {
            "exact"
        } else {
            "ÉCART"
        },
        e.dpi_ecran,
        e.dpi_fenetre,
        b.compteurs.echelle.load(Relaxed),
        e.au_dessus,
    )?;
    Ok(())
}

pub(crate) async fn lance(dossier: &Path, cx: &mut AsyncApp) -> Res<String> {
    std::fs::create_dir_all(dossier)?;
    let mut r = String::new();
    let avant: HWND = win::premier_plan();
    let barres = barre::ouvre_toutes(cx, false).await?;
    attend(cx, 700).await;
    writeln!(
        r,
        "Ouverture de {} barres : focus {}",
        barres.len(),
        if win::premier_plan() == avant {
            "gardé"
        } else {
            "CHANGÉ"
        }
    )?;

    writeln!(r, "\nPlacement par GPUI")?;
    for (i, b) in barres.iter().enumerate() {
        decrit(&mut r, i + 1, b)?;
    }

    writeln!(r, "\nVrai clic au centre de la barre")?;
    if let Some(b) = barres.first() {
        writeln!(r, "  GPUI seul : {}", clique(b, cx).await?)?;
    }
    for b in &barres {
        win::finit_fenetre(b.hwnd)?;
    }
    attend(cx, 500).await;
    for (i, b) in barres.iter().enumerate() {
        let (mut faits, mut bons) = (0, 0);
        for _ in 0..CLICS {
            match clique(b, cx).await? {
                Clic::Fait { recu, focus_garde } => {
                    faits += 1;
                    bons += u32::from(recu && focus_garde);
                }
                Clic::Impossible(raison) => {
                    writeln!(r, "  barre {} : arrêt, {raison}", i + 1)?;
                    break;
                }
            }
        }
        writeln!(
            r,
            "  avec WS_EX_NOACTIVATE, barre {} : {bons} clics reçus sans perte de focus sur {faits} (style posé : {})",
            i + 1,
            win::etat(b.hwnd)?.sans_activation
        )?;
    }

    writeln!(r, "\nPlacement après correction (WS_POPUP et SetWindowPos)")?;
    for (i, b) in barres.iter().enumerate() {
        decrit(&mut r, i + 1, b)?;
    }

    // Laisse finir le survol et les dernières images avant de mesurer le repos.
    attend(cx, 2000).await;
    let rendus = || {
        barres
            .iter()
            .map(|b| b.compteurs.rendus.load(Relaxed))
            .sum::<u32>()
    };
    let (n0, (cpu0, _, _)) = (rendus(), win::consommation()?);
    attend(cx, 20_000).await;
    let (n1, (cpu1, privee, travail)) = (rendus(), win::consommation()?);
    writeln!(
        r,
        "\nRepos, 20 s : {} image redessinée, {:.1} ms de processeur, {privee:.0} Mo privés, {travail:.0} Mo en mémoire",
        n1 - n0,
        (cpu1 - cpu0) as f64 / 1000.0,
    )?;

    writeln!(
        r,
        "\nChangement d'échelle simulé (WM_DPICHANGED envoyé à la dernière barre)"
    )?;
    for (i, b) in barres.iter().enumerate() {
        win::capture(b.hwnd, &dossier.join(format!("barre-{}.png", i + 1)))?;
    }
    if let Some(b) = barres.last() {
        for dpi in [120, 144, 96] {
            let voulu = win::simule_echelle(b.hwnd, dpi)?;
            attend(cx, 500).await;
            let e = win::etat(b.hwnd)?;
            writeln!(
                r,
                "  {} % : {} ; voulu {} ; {} ; GPUI {} %",
                dpi * 100 / 96,
                rect(e.rect),
                rect(voulu),
                if e.rect == voulu { "exact" } else { "ÉCART" },
                b.compteurs.echelle.load(Relaxed),
            )?;
            if dpi != 96 {
                let nom = format!("barre-{}-{}pc.png", barres.len(), dpi * 100 / 96);
                win::capture(b.hwnd, &dossier.join(nom))?;
            }
        }
        writeln!(r, "  les autres barres après ces changements :")?;
        for (i, b) in barres.iter().enumerate() {
            decrit(&mut r, i + 1, b)?;
        }
    }
    std::fs::write(dossier.join("mesures.txt"), &r)?;
    Ok(r)
}

/// L'assemblage : fond à nous, verre pris et taillé une fois, barre GPUI transparente.
pub(crate) async fn lance_verre(dossier: &Path, cx: &mut AsyncApp) -> Res<String> {
    std::fs::create_dir_all(dossier)?;
    let mut r = String::new();
    let avant = win::premier_plan();
    let t = Instant::now();
    let atelier = Atelier::new()?;
    writeln!(
        r,
        "Préparation de Direct3D et des nuanceurs, une fois : {:.0} ms",
        t.elapsed().as_secs_f64() * 1000.0
    )?;
    let ecrans = win::ecrans()?;
    let (mut fonds, mut plaques) = (Vec::new(), Vec::new());
    for e in &ecrans {
        // Le fond couvre la barre et 160 px logiques au-dessus : assez pour la prise.
        let zone = RECT {
            top: e.barre.top - (160 * e.dpi as i32) / 96,
            bottom: e.barre.bottom,
            ..e.entier
        };
        let fond = atelier.fond(e.entier, zone, NUIT)?;
        verre::montre(&fond);
        fonds.push(fond);
    }
    attend(cx, 500).await;
    for (i, e) in ecrans.iter().enumerate() {
        let largeur = (e.barre.right - e.barre.left) as f32 * 96.0 / e.dpi as f32;
        let (p, d) = atelier.verre(e.entier, e.barre, e.dpi, &barre::formes(largeur), NUIT)?;
        verre::montre(&p);
        writeln!(
            r,
            "Écran {} à {} % : prise {:.1} ms, dessin et pose {:.1} ms",
            i + 1,
            e.dpi * 100 / 96,
            d.prise,
            d.pose
        )?;
        plaques.push(p);
    }
    let barres = barre::ouvre_toutes(cx, true).await?;
    for b in &barres {
        win::finit_fenetre(b.hwnd)?;
    }
    attend(cx, 700).await;
    writeln!(
        r,
        "Focus après l'ouverture : {}",
        if win::premier_plan() == avant {
            "gardé"
        } else {
            "CHANGÉ"
        }
    )?;

    for (i, (b, p)) in barres.iter().zip(&plaques).enumerate() {
        let n = i + 1;
        writeln!(r, "\nÉcran {n}")?;
        decrit(&mut r, n, b)?;
        let remonte = |quand: &str, r: &mut String| -> Res<()> {
            verre::remonte(p)?;
            let ordre = verre::au_dessus(b.hwnd, p.hwnd);
            writeln!(
                r,
                "  verre remonté de force, {quand} : barre {}",
                if ordre { "au-dessus" } else { "RECOUVERTE" }
            )?;
            Ok(())
        };
        remonte("sans lien", &mut r)?;
        verre::attache(b.hwnd, p);
        remonte("verre propriétaire de la barre", &mut r)?;
        attend(cx, 300).await;
        // Au-dessus de la barre, l'ombre du verre ne doit rien intercepter.
        let milieu = i32::midpoint(p.rect.left, p.rect.right);
        writeln!(
            r,
            "  clic dans l'ombre, hors de la barre : {}",
            if verre::sous(milieu, p.rect.top + 5) == p.hwnd {
                "INTERCEPTÉ"
            } else {
                "traverse le verre"
            }
        )?;
        let (mut faits, mut bons) = (0, 0);
        for _ in 0..CLICS {
            match clique(b, cx).await? {
                Clic::Fait { recu, focus_garde } => {
                    faits += 1;
                    bons += u32::from(recu && focus_garde);
                }
                Clic::Impossible(raison) => {
                    writeln!(r, "  arrêt des clics : {raison}")?;
                    break;
                }
            }
        }
        writeln!(r, "  {bons} clics reçus sans perte de focus sur {faits}")?;
    }

    attend(cx, 2000).await;
    let rendus = || {
        barres
            .iter()
            .map(|b| b.compteurs.rendus.load(Relaxed))
            .sum::<u32>()
    };
    let (n0, (cpu0, _, _)) = (rendus(), win::consommation()?);
    attend(cx, 20_000).await;
    let (n1, (cpu1, privee, travail)) = (rendus(), win::consommation()?);
    writeln!(
        r,
        "\nRepos, 20 s : {} image GPUI redessinée, verre présenté une seule fois, {:.1} ms de processeur, {privee:.0} Mo privés, {travail:.0} Mo en mémoire",
        n1 - n0,
        (cpu1 - cpu0) as f64 / 1000.0,
    )?;

    // Capture du seul rectangle couvert par notre fond.
    for (i, f) in fonds.iter().enumerate() {
        let (l, h) = (f.rect.right - f.rect.left, f.rect.bottom - f.rect.top);
        let px = verre::prend(f.rect)?;
        win::ecrit_png(
            &dossier.join(format!("verre-{}.png", i + 1)),
            l as u32,
            h as u32,
            &px,
        )?;
    }
    for b in &barres {
        verre::detache(b.hwnd);
    }
    std::fs::write(dossier.join("mesures-verre.txt"), &r)?;
    Ok(r)
}
