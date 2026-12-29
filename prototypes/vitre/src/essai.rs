//! L'essai : trois fenêtres à nous, la vitre devant, et quatre temps mesurés.

use std::{
    fmt::Write as _,
    fs,
    path::Path,
    process::{Child, Command},
    time::{Duration, Instant},
};

use windows::Win32::{
    Foundation::{FILETIME, HWND, POINT, RECT},
    Graphics::{
        Dwm::DwmFlush,
        Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
            DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HGDIOBJ, MONITOR_DEFAULTTOPRIMARY,
            MonitorFromPoint, ReleaseDC, SRCCOPY, SelectObject,
        },
    },
    System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::{CreateEventW, GetCurrentProcess, GetProcessTimes},
    },
};

use crate::{
    derriere::{Direct, objet_ecran, objet_fenetre, peripherique},
    gpu::{Gpu, Res},
    miniatures::Miniatures,
    mire::Mire,
    vitre::{self, Vitre, pompe},
};

const VITRE: RECT = RECT {
    left: 300,
    top: 160,
    right: 1360,
    bottom: 820,
};
/// Début et fin de chaque temps, en secondes après l'ouverture des mires.
const TEMPS: [(&str, f32, f32); 4] = [
    ("tout est immobile", 5.0, 15.0),
    ("une fenêtre s'anime derrière", 16.0, 26.0),
    ("une fenêtre bouge derrière", 27.0, 37.0),
    ("la vitre bouge", 38.0, 48.0),
];

struct Mires(Vec<Child>);

impl Drop for Mires {
    fn drop(&mut self) {
        for m in &mut self.0 {
            let _ = m.kill();
            let _ = m.wait();
        }
    }
}

fn mires() -> Res<Mires> {
    let base = Mire {
        rect: [200, 60, 1300, 880],
        ..Mire::default()
    };
    let v = [
        base.clone(),
        Mire {
            rect: [420, 240, 760, 420],
            clair: true,
            anime: (TEMPS[1].1 - 0.5, TEMPS[1].2),
            bouge: (TEMPS[2].1 - 0.5, TEMPS[2].2),
            ..base.clone()
        },
        // Une fenêtre qui refuse d'être capturée.
        Mire {
            rect: [1000, 560, 300, 200],
            protege: true,
            clair: true,
            ..base
        },
    ];
    let mut m = Mires(Vec::new());
    for x in v {
        m.0.push(
            Command::new(std::env::current_exe()?)
                .arg("mire")
                .args(x.args())
                .spawn()?,
        );
        std::thread::sleep(Duration::from_millis(400));
    }
    Ok(m)
}

/// Temps de processeur du processus en ms, et mémoire privée en Mo.
fn processus() -> (f64, f64) {
    let mut t = [FILETIME::default(); 4];
    let mut m = PROCESS_MEMORY_COUNTERS::default();
    let [a, b, c, d] = &mut t;
    // SAFETY: sorties locales.
    unsafe {
        let p = GetCurrentProcess();
        let _ = GetProcessTimes(p, a, b, c, d);
        let _ = K32GetProcessMemoryInfo(p, &mut m, size_of_val(&m) as u32);
    }
    let v =
        |f: &FILETIME| ((u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)) as f64;
    ((v(c) + v(d)) / 1e4, m.PagefileUsage as f64 / 1_048_576.0)
}

fn ecrit(chemin: &Path, l: u32, h: u32, px: &[u8]) -> Res<()> {
    let mut e = png::Encoder::new(std::io::BufWriter::new(fs::File::create(chemin)?), l, h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header()?.write_image_data(px)?;
    Ok(())
}

/// Ce que l'écran montre dans `r`, par GDI.
fn photo(chemin: &Path, r: RECT) -> Res<()> {
    let (l, h) = (r.right - r.left, r.bottom - r.top);
    let infos = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: l,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: la section fait `l * h * 4` octets et vit jusqu'à la copie ; tout est libéré.
    let mut px = unsafe {
        let _ = DwmFlush();
        let ecran = GetDC(None);
        let dc = CreateCompatibleDC(Some(ecran));
        let i = CreateDIBSection(Some(dc), &infos, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let ancien = SelectObject(dc, HGDIOBJ(i.0));
        let copie = BitBlt(dc, 0, 0, l, h, Some(ecran), r.left, r.top, SRCCOPY);
        let px = std::slice::from_raw_parts(bits.cast::<u8>(), (l * h * 4) as usize).to_vec();
        SelectObject(dc, ancien);
        let _ = DeleteObject(HGDIOBJ(i.0));
        let _ = DeleteDC(dc);
        ReleaseDC(None, ecran);
        copie?;
        px
    };
    for [b, _, r, a] in px.as_chunks_mut::<4>().0 {
        std::mem::swap(b, r);
        *a = 255;
    }
    ecrit(chemin, l as u32, h as u32, &px)
}

/// Ce que voit un partage d'écran ou de fenêtre. Seule la zone de la vitre est écrite.
fn partage(dossier: &Path, hwnd: HWND) -> Res<String> {
    let g = Gpu::new()?;
    let d = peripherique(&g)?;
    // SAFETY: sans pointeur.
    let (reveil, ecran) = unsafe {
        (
            CreateEventW(None, false, false, None)?,
            MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY),
        )
    };
    let mut s = String::new();
    for (nom, objet) in [
        ("ecran", objet_ecran(ecran)?),
        ("fenetre", objet_fenetre(hwnd)?),
    ] {
        let mut c = Direct::de(&d, &objet, hwnd, VITRE, reveil)?;
        let depart = Instant::now();
        while c.texture().is_none() && depart.elapsed().as_secs() < 3 {
            pompe();
            std::thread::sleep(Duration::from_millis(30));
            c.avance(&g, &d)?;
        }
        let Some(t) = c.texture() else {
            writeln!(s, "partage de {nom} : aucune image")?;
            continue;
        };
        let zone = if nom == "ecran" {
            VITRE
        } else {
            RECT {
                left: 0,
                top: 0,
                right: VITRE.right - VITRE.left,
                bottom: VITRE.bottom - VITRE.top,
            }
        };
        let (px, l, h) = g.relit_zone(&t, zone)?;
        ecrit(&dossier.join(format!("partage-{nom}.png")), l, h, &px)?;
        writeln!(
            s,
            "partage de {nom} : image {l} x {h}, bordure exigée {}",
            c.bordure
        )?;
    }
    Ok(s)
}

enum Voie {
    Capture(Box<Vitre>),
    Miniatures(Miniatures),
    Rien,
}

pub(crate) fn lance(dossier: &Path, voie: &str) -> Res<()> {
    fs::create_dir_all(dossier)?;
    let depart = Instant::now();
    let m = mires()?;
    let pids: Vec<u32> = m.0.iter().map(Child::id).collect();
    let t = Instant::now();
    let mut v = match voie {
        "capture" => Voie::Capture(Box::new(Vitre::new(VITRE, Some(pids))?)),
        "miniatures" => Voie::Miniatures(Miniatures::new(VITRE, pids)?),
        _ => Voie::Rien,
    };
    let mut s = format!(
        "voie : {voie}\nouverture : {:.0} ms\n",
        t.elapsed().as_secs_f64() * 1000.0
    );
    if let Voie::Capture(v) = &v {
        writeln!(s, "carte : {}", v.g.carte)?;
        writeln!(
            s,
            "fenêtres suivies : {}, refusées : {}",
            v.directs.len(),
            v.refus.len()
        )?;
        for d in &v.directs {
            writeln!(s, "  bordure jaune exigée : {}", d.bordure)?;
        }
    }
    let sec = || depart.elapsed().as_secs_f32();
    let mut partage_fait = false;
    for (i, (nom, de, a)) in TEMPS.into_iter().enumerate() {
        let mut debut = None;
        while sec() < a {
            if !pompe() {
                return Ok(());
            }
            let x = VITRE.left
                + if i == 3 && sec() > de {
                    ((sec() * 3.0).sin() * 80.0) as i32
                } else {
                    0
                };
            match &mut v {
                Voie::Capture(v) => {
                    let bouge = x != v.rect.left;
                    if bouge {
                        v.va(x, VITRE.top);
                    }
                    v.avance(bouge)?;
                    if i == 3 && sec() > de {
                        v.attend(1)
                    } else {
                        v.attend(200)
                    }
                }
                Voie::Miniatures(m) => {
                    if x != m.rect.left {
                        m.va(x, VITRE.top)?;
                    } else if vitre::ordre_change() {
                        m.pose()?;
                    }
                    if i == 3 && sec() > de {
                        // SAFETY: attend la prochaine composition.
                        let _ = unsafe { DwmFlush() };
                    } else {
                        vitre::attend(&[], 200);
                    }
                }
                Voie::Rien => vitre::attend(&[], 200),
            }
            if sec() >= de && debut.is_none() {
                let n = if let Voie::Capture(v) = &mut v {
                    v.durees.clear();
                    v.dessins
                } else {
                    0
                };
                println!("TEMPS {i}");
                debut = Some((Instant::now(), processus().0, n));
            }
        }
        let Some((t, cpu, n)) = debut else { continue };
        let duree = t.elapsed().as_secs_f64();
        let (fin, mo) = processus();
        println!("FIN {i}");
        write!(
            s,
            "{nom} : processeur {:.2} % d'un cœur, {mo:.0} Mo",
            (fin - cpu) / duree / 10.0
        )?;
        if let Voie::Capture(v) = &mut v {
            v.durees.sort_by(f64::total_cmp);
            write!(s, ", {:.1} images/s", f64::from(v.dessins - n) / duree)?;
            if let Some(m) = v.durees.get(v.durees.len() / 2) {
                write!(
                    s,
                    ", carte graphique {m:.2} ms par image (médiane de {})",
                    v.durees.len()
                )?;
            }
        }
        s.push('\n');
        // La vitre qui bouge peut découvrir le bureau : pas de photo à ce moment-là.
        if i < 3 && voie != "rien" {
            photo(&dossier.join(format!("{voie}-{i}.png")), VITRE)?;
        }
        if let Voie::Capture(v) = &v
            && !partage_fait
        {
            partage_fait = true;
            s.push_str(&partage(dossier, v.hwnd)?);
        }
    }
    print!("{s}");
    fs::write(dossier.join(format!("mesures-{voie}.txt")), s)?;
    Ok(())
}
