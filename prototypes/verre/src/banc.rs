//! Composition des scènes, captures, mesures de temps et de contraste.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use windows::Win32::Graphics::Direct3D11::{ID3D11BlendState, ID3D11Buffer, ID3D11SamplerState};
use windows::core::{PCSTR, s};

use crate::gpu::{Chrono, Gpu, Image, Passe, Res, prise_dxgi, prise_gdi};
use crate::scene::{
    AUBE, Ambiance, Forme, NUIT, Rect, SOUFRIERE, contraste, demarrer, fenetre, ilots, reglages,
    rvb,
};

/// Portée du déplacement et du flou d'un panneau, en pixels logiques.
const MARGE: f32 = 72.0;

#[repr(C)]
#[derive(Clone, Copy)]
struct CbSoie {
    taille: [f32; 2],
    graine: f32,
    claire: f32,
    couleurs: [[f32; 4]; 4],
    fond: u32,
    _vide: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CbScene {
    ecran: [f32; 2],
    dpr: f32,
    refraction: f32,
    origine: [f32; 2],
    source: [f32; 2],
    teinte: [f32; 3],
    claire: f32,
    contenu: [f32; 3],
    densite: f32,
    aplat: u32,
    _vide: [f32; 3],
}

#[derive(Clone, Copy)]
struct Plan {
    amb: Ambiance,
    fond: u32,
    fenetre: bool,
    panneau: Option<Forme>,
    aplat: bool,
}

/// Une façon de calculer le verre. `flou` prépare l'image floutée, si elle en utilise une.
struct Variante {
    nom: &'static str,
    verre: Passe,
    flou: Option<Passe>,
}

/// Image nette et sa version floutée, à demi-définition.
struct Source {
    nette: Image,
    floue: Image,
}

struct Banc<'g> {
    g: &'g Gpu,
    soie: Passe,
    ech: ID3D11SamplerState,
    melange: ID3D11BlendState,
    cb_soie: ID3D11Buffer,
    cb_scene: ID3D11Buffer,
    cb_forme: ID3D11Buffer,
}

/// Une taille d'écran : le fond figé, la cible, et la zone prélevée sous le panneau.
struct Ecran {
    fond: Source,
    cible: Image,
    dpr: f32,
    log: [f32; 2],
}

impl Source {
    fn new(g: &Gpu, l: u32, h: u32) -> Res<Self> {
        Ok(Self {
            nette: g.image(l, h)?,
            floue: g.image(l.div_ceil(2), h.div_ceil(2))?,
        })
    }
}

impl Ecran {
    fn new(g: &Gpu, l: u32, h: u32) -> Res<Self> {
        let dpr = l as f32 / 1440.0;
        Ok(Self {
            fond: Source::new(g, l, h)?,
            cible: g.image(l, h)?,
            dpr,
            log: [1440.0, h as f32 / dpr],
        })
    }

    /// Zone à prélever sous un panneau, marge comprise, en pixels de l'écran.
    fn zone(&self, r: Rect) -> [u32; 4] {
        let [x, y, l, h] = r;
        let borne = |v: f32, max: u32| ((v * self.dpr).max(0.0) as u32).min(max);
        let (x0, y0) = (
            borne(x - MARGE, self.cible.l),
            borne(y - MARGE, self.cible.h),
        );
        let (x1, y1) = (
            borne(x + l + MARGE, self.cible.l),
            borne(y + h + MARGE, self.cible.h),
        );
        [x0, y0, x1 - x0, y1 - y0]
    }
}

impl<'g> Banc<'g> {
    fn new(g: &'g Gpu) -> Res<Self> {
        let (ech, melange) = g.etats()?;
        Ok(Self {
            g,
            soie: g.passe(include_str!("soie.hlsl"), &[])?,
            ech,
            melange,
            cb_soie: g.constantes::<CbSoie>()?,
            cb_scene: g.constantes::<CbScene>()?,
            cb_forme: g.constantes::<Forme>()?,
        })
    }

    fn variante(&self, nom: &'static str, n: PCSTR, centre: PCSTR, prepare: bool) -> Res<Variante> {
        let source = include_str!("verre.hlsl");
        let m = [
            (s!("ECHANTILLONS"), n),
            (s!("CENTRE_SIMPLE"), centre),
            (s!("PREPARE"), if prepare { s!("1") } else { s!("0") }),
        ];
        let flou = [(s!("ECHANTILLONS"), n), (s!("FLOU_SEUL"), s!("1"))];
        Ok(Variante {
            nom,
            verre: self.g.passe(source, &m)?,
            flou: if prepare {
                Some(self.g.passe(source, &flou)?)
            } else {
                None
            },
        })
    }

    /// Niveaux réduits, puis flou préparé. Suppose `cb_scene` réglé sur cette source.
    fn prepare(&self, v: &Variante, s: &Source, flou: f32) {
        self.g.niveaux(&s.nette);
        if let Some(p) = &v.flou {
            let f = Forme::simple(
                [0.0, 0.0, s.floue.l as f32, s.floue.h as f32],
                0.0,
                flou,
                0.0,
            );
            self.g.remplit(&self.cb_forme, &f);
            let t = [Some(self.cb_scene.clone()), Some(self.cb_forme.clone())];
            self.g
                .dessine(p, &s.floue, [Some(&s.nette), None], None, &self.ech, &t);
        }
    }

    fn fond(&self, e: &Ecran, p: &Plan) {
        let c = CbSoie {
            taille: [e.cible.l as f32, e.cible.h as f32],
            graine: p.amb.graine,
            claire: f32::from(u8::from(p.amb.claire)),
            couleurs: p.amb.couleurs.map(|c| {
                let [r, v, b] = rvb(c);
                [r, v, b, 1.0]
            }),
            fond: p.fond,
            _vide: [0.0; 3],
        };
        self.g.remplit(&self.cb_soie, &c);
        self.g.dessine(
            &self.soie,
            &e.fond.nette,
            [None, None],
            None,
            &self.ech,
            &[Some(self.cb_soie.clone())],
        );
    }

    fn scene(&self, e: &Ecran, p: &Plan, origine: [f32; 2], source: [f32; 2]) {
        let [teinte, ..] = p.amb.couleurs;
        let c = CbScene {
            ecran: e.log,
            dpr: e.dpr,
            refraction: 1.0,
            origine,
            source,
            teinte: rvb(teinte),
            claire: f32::from(u8::from(p.amb.claire)),
            contenu: if p.amb.claire { [1.0; 3] } else { rvb(teinte) },
            densite: 1.0,
            aplat: u32::from(p.aplat),
            _vide: [0.0; 3],
        };
        self.g.remplit(&self.cb_scene, &c);
    }

    fn forme(&self, v: &Variante, e: &Ecran, source: &Source, f: &Forme, prepare: bool) {
        let mut f = *f;
        let [_, _, _, p] = &mut f.matiere;
        *p = f32::from(u8::from(prepare));
        self.g.remplit(&self.cb_forme, &f);
        let t = [Some(self.cb_scene.clone()), Some(self.cb_forme.clone())];
        self.g.dessine(
            &v.verre,
            &e.cible,
            [Some(&source.nette), Some(&source.floue)],
            Some(&self.melange),
            &self.ech,
            &t,
        );
    }

    /// Bornes : 0 début, 1 îlots, 2 fenêtre, 3 prise sous le panneau, 4 panneau.
    fn image(&self, v: &Variante, e: &Ecran, p: &Plan, prise: Option<&Source>, c: Option<&Chrono>) {
        let borne = |i| {
            if let Some(c) = c {
                c.borne(self.g, i);
            }
        };
        let [l, h] = e.log;
        self.g.preleve(&e.fond.nette, &e.cible, 0, 0);
        self.scene(e, p, [0.0; 2], e.log);
        if let Some(c) = c {
            c.debut(self.g);
        }
        borne(0);
        for f in &ilots(l, h) {
            self.forme(v, e, &e.fond, f, false);
        }
        borne(1);
        if p.fenetre {
            self.forme(v, e, &e.fond, &fenetre(l, h), true);
        }
        borne(2);
        if let (Some(f), Some(prise)) = (&p.panneau, prise) {
            let [x, y, zl, zh] = e.zone(f.rect);
            self.g.preleve(&e.cible, &prise.nette, x, y);
            let px = |v: u32| v as f32 / e.dpr;
            self.scene(e, p, [px(x), px(y)], [px(zl), px(zh)]);
            let [_, flou, ..] = f.matiere;
            self.prepare(v, prise, flou);
            borne(3);
            self.forme(v, e, prise, f, true);
        } else {
            borne(3);
        }
        borne(4);
    }

    fn prise(&self, e: &Ecran, p: &Plan) -> Res<Option<Source>> {
        p.panneau
            .map(|f| {
                let [_, _, l, h] = e.zone(f.rect);
                Source::new(self.g, l, h)
            })
            .transpose()
    }

    /// Tout ce qui se calcule une fois par taille d'écran.
    fn fige(&self, v: &Variante, e: &Ecran, p: &Plan) {
        self.fond(e, p);
        self.scene(e, p, [0.0; 2], e.log);
        self.prepare(v, &e.fond, 7.0);
    }

    fn rend(&self, v: &Variante, e: &Ecran, p: &Plan) -> Res<Vec<u8>> {
        self.fige(v, e, p);
        self.image(v, e, p, self.prise(e, p)?.as_ref(), None);
        self.g.relit(&e.cible)
    }
}

fn centile(v: &mut [f64], c: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    let i = (v.len().saturating_sub(1) as f64 * c).round() as usize;
    v.get(i).copied().unwrap_or(f64::NAN)
}

fn png(chemin: &Path, l: u32, h: u32, rvba: &[u8]) -> Res<()> {
    let mut e = png::Encoder::new(std::io::BufWriter::new(fs::File::create(chemin)?), l, h);
    e.set_color(png::ColorType::Rgba);
    e.write_header()?.write_image_data(rvba)?;
    Ok(())
}

/// Écart moyen et maximal par canal, sur 255.
fn ecart(a: &[u8], b: &[u8]) -> (f64, u8) {
    let (mut s, mut m) = (0u64, 0u8);
    for (x, y) in a.iter().zip(b) {
        let d = x.abs_diff(*y);
        s += u64::from(d);
        m = m.max(d);
    }
    (s as f64 / a.len().max(1) as f64, m)
}

/// Contraste le plus faible entre le texte et les pixels d'une zone.
fn pire(rvba: &[u8], l: u32, dpr: f32, zone: Rect, texte: u32) -> f32 {
    let [x, y, zl, zh] = zone.map(|v| (v * dpr) as usize);
    let mut min = f32::MAX;
    for ligne in rvba.chunks_exact(l as usize * 4).skip(y).take(zh) {
        for p in ligne.as_chunks::<4>().0.iter().skip(x).take(zl) {
            let [r, v, b, _] = *p;
            min = min.min(contraste(
                [r, v, b].map(|c| f32::from(c) / 255.0),
                rvb(texte),
            ));
        }
    }
    min
}

pub(crate) fn lance(sortie: &Path) -> Res<String> {
    fs::create_dir_all(sortie)?;
    let g = Gpu::new()?;
    let b = Banc::new(&g)?;
    let mut r = format!("GPU : {}\n", g.carte);

    let variantes = [
        b.variante("fidèle, 3 x 32", s!("32"), s!("0"), false)?,
        b.variante("centre simple, 32", s!("32"), s!("1"), false)?,
        b.variante("centre simple, 12", s!("12"), s!("1"), false)?,
        b.variante("flou préparé, 12", s!("12"), s!("1"), true)?,
    ];

    // Captures, sur la mise en page des images de référence.
    let e = Ecran::new(&g, 1440, 900)?;
    let e2 = Ecran::new(&g, 2880, 1800)?;
    let [l, h] = e.log;
    let nu = Plan {
        amb: NUIT,
        fond: 0,
        fenetre: true,
        panneau: None,
        aplat: false,
    };
    let plans = [
        nu,
        Plan {
            amb: SOUFRIERE,
            panneau: Some(demarrer(h)),
            ..nu
        },
        Plan {
            amb: AUBE,
            panneau: Some(reglages(l, h)),
            ..nu
        },
    ];
    let [fidele, autres @ ..] = &variantes;
    writeln!(
        r,
        "\nÉcart avec la version fidèle (moyen, maximal, sur 255)"
    )?;
    for p in &plans {
        let a = b.rend(fidele, &e, p)?;
        png(
            &sortie.join(format!("{}-1x.png", p.amb.nom)),
            e.cible.l,
            e.cible.h,
            &a,
        )?;
        png(
            &sortie.join(format!("{}.png", p.amb.nom)),
            e2.cible.l,
            e2.cible.h,
            &b.rend(fidele, &e2, p)?,
        )?;
        for v in autres {
            let i = b.rend(v, &e, p)?;
            let (m, x) = ecart(&a, &i);
            writeln!(r, "{:<10} {:<18} {m:.3} / {x}", p.amb.nom, v.nom)?;
            if v.flou.is_some() {
                let c = sortie.join(format!("{}-prepare-1x.png", p.amb.nom));
                png(&c, e.cible.l, e.cible.h, &i)?;
            }
        }
    }
    let aplat = Plan { aplat: true, ..nu };
    png(
        &sortie.join("nuit-repli.png"),
        e2.cible.l,
        e2.cible.h,
        &b.rend(fidele, &e2, &aplat)?,
    )?;

    // Temps GPU.
    writeln!(
        r,
        "\nTemps GPU en ms, médiane (95e centile), Démarrer ouvert sur une fenêtre"
    )?;
    for (l, h) in [(1920, 1080), (2560, 1440), (3840, 2160)] {
        let e = Ecran::new(&g, l, h)?;
        let p = Plan {
            panneau: Some(demarrer(e.log[1])),
            ..nu
        };
        let prise = b.prise(&e, &p)?;
        let (cf, c) = (Chrono::new(&g, 3)?, Chrono::new(&g, 5)?);
        let mut fond = [const { Vec::new() }; 2];
        for _ in 0..60 {
            cf.debut(&g);
            cf.borne(&g, 0);
            b.fond(&e, &p);
            cf.borne(&g, 1);
            b.scene(&e, &p, [0.0; 2], e.log);
            if let Some(v) = variantes.last() {
                b.prepare(v, &e.fond, 7.0);
            }
            cf.borne(&g, 2);
            for (v, t) in fond.iter_mut().zip(cf.fin(&g)?.unwrap_or_default()) {
                v.push(t);
            }
        }
        let [mut soie, mut niv] = fond;
        writeln!(
            r,
            "{l} x {h} : fond {:.2}, niveaux réduits et flou préparé {:.2} (une seule fois)",
            centile(&mut soie, 0.5),
            centile(&mut niv, 0.5)
        )?;
        for v in &variantes {
            b.fige(v, &e, &p);
            let mut t = [const { Vec::new() }; 5];
            for i in 0..360 {
                b.image(v, &e, &p, prise.as_ref(), Some(&c));
                let Some(d) = c.fin(&g)? else { continue };
                if i < 60 {
                    continue; // mise en fréquence du GPU
                }
                let total = d.iter().sum::<f64>();
                for (v, x) in t.iter_mut().zip(d.into_iter().chain([total])) {
                    v.push(x);
                }
            }
            let [i, f, k, d, s] = t.map(|mut v| (centile(&mut v, 0.5), centile(&mut v, 0.95)));
            writeln!(
                r,
                "  {:<18} îlots {:.2} ({:.2})  fenêtre {:.2} ({:.2})  prise {:.2} ({:.2})  Démarrer {:.2} ({:.2})  total {:.2} ({:.2})",
                v.nom, i.0, i.1, f.0, f.1, k.0, k.1, d.0, d.1, s.0, s.1
            )?;
        }
    }

    // Contraste du texte sur les pires fonds, sans et avec le repli.
    writeln!(r, "\nContraste minimal du texte (objectif 4,5)")?;
    for amb in [NUIT, AUBE] {
        for (nom, fond) in [("blanc", 1), ("noir", 2), ("chargé", 3), ("soie", 0)] {
            for aplat in [false, true] {
                let p = Plan {
                    amb,
                    fond,
                    fenetre: true,
                    panneau: None,
                    aplat,
                };
                let i = b.rend(fidele, &e, &p)?;
                let q = Plan {
                    fenetre: false,
                    panneau: Some(demarrer(h)),
                    ..p
                };
                let j = b.rend(fidele, &e, &q)?;
                let m = |img: &[u8], z| pire(img, 1440, 1.0, z, amb.texte);
                writeln!(
                    r,
                    "{:<6} fond {nom:<7} {:<5} contenu {:>5.2}  bandeau {:>5.2}  îlot {:>5.2}  panneau {:>5.2}",
                    amb.nom,
                    if aplat { "repli" } else { "verre" },
                    m(&i, [430.0, 200.0, 780.0, 480.0]),
                    m(&i, [225.0, 150.0, 150.0, 480.0]),
                    m(&i, [1330.0, 840.0, 60.0, 20.0]),
                    m(&j, [60.0, 420.0, 500.0, 340.0]),
                )?;
            }
        }
    }

    // Prise unique de l'écran, avant l'ouverture d'un panneau.
    writeln!(r, "\nPrise de l'écran, 10 essais")?;
    let (mut t, mut vides) = (Vec::new(), 0);
    for _ in 0..10 {
        match prise_dxgi(&g) {
            Ok((ms, n)) => {
                t.push(ms);
                vides += n;
            }
            Err(e) => writeln!(r, "duplication DXGI : échec, {e}")?,
        }
    }
    writeln!(
        r,
        "duplication DXGI : {} réussis, médiane {:.1} ms, maximum {:.1} ms, {vides} images vides sautées",
        t.len(),
        centile(&mut t, 0.5),
        centile(&mut t, 1.0)
    )?;
    let mut t = Vec::new();
    for _ in 0..10 {
        match prise_gdi() {
            Ok((ms, true)) => t.push(ms),
            Ok((_, false)) => writeln!(r, "GDI : image vide")?,
            Err(e) => writeln!(r, "GDI : échec, {e}")?,
        }
    }
    writeln!(
        r,
        "GDI, zone de 744 x 568 : {} réussis, médiane {:.1} ms, maximum {:.1} ms",
        t.len(),
        centile(&mut t, 0.5),
        centile(&mut t, 1.0)
    )?;
    Ok(r)
}
