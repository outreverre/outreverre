//! Mesure, de l'extérieur, les blocages du fil d'interface pendant l'usage d'un grand dossier.
//!
//! `cargo run --release -p outreverre-fichiers --example blocage -- <programme> <dossier> <captures>`
//! Un fil demande sans arrêt à la fenêtre de répondre à `WM_NULL` ; le délai de réponse est le
//! blocage. Les touches sont postées à cette seule fenêtre, qui n'a pas besoin du focus.

#[cfg(windows)]
#[allow(unsafe_code, clippy::unwrap_used, clippy::expect_used)]
fn main() {
    use std::{
        fs::File,
        io::BufWriter,
        path::{Path, PathBuf},
        process::Command,
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering::Relaxed},
        },
        thread::sleep,
        time::{Duration, Instant, SystemTime, UNIX_EPOCH},
    };
    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM, RECT, WPARAM},
            Graphics::Gdi::{
                BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC,
                DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject,
            },
            Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
            UI::HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
            },
            UI::WindowsAndMessaging::{
                EnumWindows, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
                PostMessageW, SMTO_NORMAL, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
                SendMessageTimeoutW, SetWindowPos, WM_KEYDOWN, WM_KEYUP, WM_NULL,
            },
        },
        core::BOOL,
    };

    unsafe extern "system" fn cherche(h: HWND, p: LPARAM) -> BOOL {
        // SAFETY: `p` vise le couple local de l'appelant, vivant pendant EnumWindows.
        unsafe {
            let c = &mut *(p.0 as *mut (u32, HWND));
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == c.0 && IsWindowVisible(h).as_bool() {
                c.1 = h;
                return false.into();
            }
        }
        true.into()
    }

    /// Capture de cette seule fenêtre, jamais de l'écran.
    fn capture(h: HWND, sortie: &Path) {
        let mut r = RECT::default();
        // SAFETY: objets GDI créés puis détruits ici, tampon à la taille de l'image.
        let (pixels, l, a) = unsafe {
            GetWindowRect(h, &mut r).unwrap();
            let (l, a) = (r.right - r.left, r.bottom - r.top);
            let ecran = GetDC(None);
            let dc = CreateCompatibleDC(Some(ecran));
            let bmp = CreateCompatibleBitmap(ecran, l, a);
            let avant = SelectObject(dc, bmp.into());
            // 2 : PW_RENDERFULLCONTENT, nécessaire aux fenêtres dessinées par le GPU.
            let _ = PrintWindow(h, dc, PRINT_WINDOW_FLAGS(2));
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: l,
                    biHeight: -a,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut p = vec![0_u8; (l * a * 4) as usize];
            SelectObject(dc, avant);
            GetDIBits(
                dc,
                bmp,
                0,
                a as u32,
                Some(p.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            );
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
            ReleaseDC(None, ecran);
            (p, l as u32, a as u32)
        };
        let rvb: Vec<u8> = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|[b, v, r, _]| [*r, *v, *b])
            .collect();
        let mut e = png::Encoder::new(BufWriter::new(File::create(sortie).unwrap()), l, a);
        e.set_color(png::ColorType::Rgb);
        e.write_header().unwrap().write_image_data(&rvb).unwrap();
    }

    // SAFETY: réglage du processus, avant toute fenêtre. Sans lui, la capture est rognée.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let programme = args.next().expect("programme attendu");
    let dossier = args.next().expect("dossier attendu");
    let captures = args.next().expect("dossier des captures attendu");
    let depart = Instant::now();
    // « - » : pas de dossier, le programme rouvre les onglets retenus sous LOCALAPPDATA.
    let dossier = Some(dossier).filter(|d| d.as_os_str() != "-");
    let mut enfant = Command::new(programme)
        .args(dossier)
        .arg("--sans-focus")
        .spawn()
        .unwrap();
    let mut c = (enfant.id(), HWND::default());
    while c.1.is_invalid() && depart.elapsed() < Duration::from_secs(15) {
        // SAFETY: `c` vit pendant tout l'appel.
        unsafe {
            let _ = EnumWindows(Some(cherche), LPARAM(&raw mut c as isize));
        }
        sleep(Duration::from_millis(2));
    }
    let h = c.1;
    println!(
        "fenêtre visible en {:.0} ms",
        depart.elapsed().as_secs_f64() * 1e3
    );

    let fini = Arc::new(AtomicBool::new(false));
    let delais = Arc::new(Mutex::new(Vec::<f64>::new()));
    // OUTREVERRE_TRACE dit quand chaque blocage finit.
    let trace = std::env::var_os("OUTREVERRE_TRACE").is_some();
    let sonde = {
        let (fini, delais, h) = (fini.clone(), delais.clone(), h.0 as isize);
        std::thread::spawn(move || {
            while !fini.load(Relaxed) {
                let t = Instant::now();
                // SAFETY: message sans contenu, délai borné.
                unsafe {
                    SendMessageTimeoutW(
                        HWND(h as *mut _),
                        WM_NULL,
                        WPARAM(0),
                        LPARAM(0),
                        SMTO_NORMAL,
                        5000,
                        None,
                    );
                }
                let ms = t.elapsed().as_secs_f64() * 1e3;
                delais.lock().unwrap().push(ms);
                if ms > 6.0 && trace {
                    let fin = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
                    eprintln!("{:>9.1} bloquée {ms:.1} ms", fin.as_secs_f64() * 1e3 % 1e6);
                }
                sleep(Duration::from_micros(500));
            }
        })
    };
    // Un fil qui ne fait que dormir : s'il se réveille tard lui aussi, le PC était occupé ailleurs.
    if trace {
        let fini = fini.clone();
        std::thread::spawn(move || {
            while !fini.load(Relaxed) {
                let t = Instant::now();
                sleep(Duration::from_micros(500));
                let ms = t.elapsed().as_secs_f64() * 1e3;
                if ms > 6.0 {
                    let fin = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
                    eprintln!(
                        "{:>9.1} témoin en retard {ms:.1} ms",
                        fin.as_secs_f64() * 1e3 % 1e6
                    );
                }
            }
        });
    }
    let bilan = |nom: &str| {
        let mut d = std::mem::take(&mut *delais.lock().unwrap());
        d.sort_by(f64::total_cmp);
        let au = |p: f64| d.get(((d.len() - 1) as f64 * p) as usize).copied().unwrap();
        println!(
            "{nom:<28} {:>5} mesures, médiane {:.2} ms, 99 % {:.1} ms, pire {:.1} ms",
            d.len(),
            au(0.5),
            au(0.99),
            au(1.0)
        );
    };
    let touche = |vk: usize| {
        // SAFETY: messages postés à la fenêtre de l'enfant que nous avons lancé.
        unsafe {
            let _ = PostMessageW(Some(h), WM_KEYDOWN, WPARAM(vk), LPARAM(1));
            let _ = PostMessageW(Some(h), WM_KEYUP, WPARAM(vk), LPARAM(0xC000_0001));
        }
    };
    let image = |nom: &str| capture(h, &captures.join(nom));

    sleep(Duration::from_millis(1500));
    bilan("ouverture et lecture");
    if std::env::var_os("OUTREVERRE_OUVERTURE_SEULE").is_some() {
        fini.store(true, Relaxed);
        sonde.join().unwrap();
        enfant.kill().unwrap();
        enfant.wait().unwrap();
        return;
    }
    image("1-ouvert.png");
    delais.lock().unwrap().clear();
    let suite: [(&str, usize, u32, u64); 7] = [
        ("flèche bas, 100 fois", 0x28, 100, 16),
        ("page suivante, 100 fois", 0x22, 100, 16),
        ("fin et début, 20 fois", 0x23, 20, 40),
        ("lettre f, 20 fois", 0x46, 20, 40),
        ("actualiser F5, 5 fois", 0x74, 5, 400),
        ("remonter au début", 0x24, 1, 100),
        ("repos", 0, 0, 0),
    ];
    for (i, (nom, vk, fois, pause)) in suite.into_iter().enumerate() {
        for n in 0..fois {
            touche(if vk == 0x23 && n % 2 == 1 { 0x24 } else { vk });
            sleep(Duration::from_millis(pause));
        }
        sleep(Duration::from_millis(400));
        bilan(nom);
        if i == 1 {
            image("2-pages.png");
            delais.lock().unwrap().clear();
        }
    }
    // Le verre se recale à chaque pas.
    delais.lock().unwrap().clear();
    let mut r = RECT::default();
    for i in 0..120 {
        // SAFETY: fenêtre de l'enfant que nous avons lancé, déplacée sans l'activer.
        unsafe {
            GetWindowRect(h, &mut r).unwrap();
            let pas = if i % 60 < 30 { 4 } else { -4 };
            let _ = SetWindowPos(
                h,
                None,
                r.left + pas,
                r.top + pas / 2,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        sleep(Duration::from_millis(16));
    }
    bilan("déplacer, 120 pas");
    image("3-fin.png");
    fini.store(true, Relaxed);
    sonde.join().unwrap();
    println!("encore vivante : {}", enfant.try_wait().unwrap().is_none());
    enfant.kill().unwrap();
}

#[cfg(not(windows))]
fn main() {}
