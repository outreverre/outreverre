//! Le vrai geste, d'une fenêtre à celle d'un autre programme : la nôtre, lancée deux fois.
//!
//! L'essai prend la souris. Il ne tourne que sur une machine jetable : voir `OUTREVERRE_JETABLE`
//! dans `outreverre-ops`.

#![cfg(windows)]
#![allow(unsafe_code, clippy::unwrap_used)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT},
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
                SetProcessDpiAwarenessContext,
            },
            Input::KeyboardAndMouse::{
                MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE,
                mouse_event,
            },
            WindowsAndMessaging::{
                EnumWindows, GA_ROOT, GetAncestor, GetWindowThreadProcessId, HWND_TOPMOST,
                IsWindowVisible, SWP_NOACTIVATE, SetCursorPos, SetWindowPos, WindowFromPoint,
            },
        },
    },
    core::BOOL,
};

struct Fenetre(Child, HWND);

impl Drop for Fenetre {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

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

/// Ouvre `dossier` dans une fenêtre de 560 sur 340, à cette hauteur de l'écran.
fn ouvre(dossier: &Path, donnees: &Path, haut: i32) -> Fenetre {
    let e = Command::new(env!("CARGO_BIN_EXE_outreverre-fichiers"))
        .arg(dossier)
        .arg("--sans-focus")
        .env("LOCALAPPDATA", donnees)
        .spawn()
        .unwrap();
    let mut f = Fenetre(e, HWND::default());
    let limite = Instant::now() + Duration::from_secs(30);
    let mut c = (f.0.id(), HWND::default());
    while c.1.is_invalid() {
        assert!(Instant::now() < limite, "la fenêtre ne s'ouvre pas");
        // SAFETY: `c` vit pendant tout l'appel.
        let _ = unsafe { EnumWindows(Some(cherche), LPARAM(&raw mut c as isize)) };
        sleep(Duration::from_millis(50));
    }
    f.1 = c.1;
    let p = f.point(560, 340);
    // SAFETY: fenêtre de notre enfant.
    unsafe { SetWindowPos(f.1, Some(HWND_TOPMOST), 0, haut, p.x, p.y, SWP_NOACTIVATE) }.unwrap();
    f
}

impl Fenetre {
    /// De la mesure de l'interface aux pixels.
    fn point(&self, x: i32, y: i32) -> POINT {
        // SAFETY: simple lecture.
        let d = unsafe { GetDpiForWindow(self.1) }.cast_signed();
        POINT {
            x: x * d / 96,
            y: y * d / 96,
        }
    }
}

fn souris(m: MOUSE_EVENT_FLAGS) {
    // SAFETY: machine jetable : personne d'autre ne tient la souris.
    unsafe { mouse_event(m, 0, 0, 0, 0) };
    sleep(Duration::from_millis(60));
}

fn va(p: POINT) {
    // SAFETY: même raison.
    unsafe { SetCursorPos(p.x, p.y) }.unwrap();
    // Un déplacement nul : la fenêtre sous la souris l'apprend à coup sûr.
    souris(MOUSEEVENTF_MOVE);
}

fn attend(quoi: &str, f: impl Fn() -> bool) {
    let limite = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < limite, "attendu : {quoi}");
        sleep(Duration::from_millis(50));
    }
}

#[test]
fn d_un_programme_a_l_autre() {
    let Some(base) = std::env::var_os("OUTREVERRE_JETABLE").map(PathBuf::from) else {
        eprintln!("OUTREVERRE_JETABLE absente : rien à faire ici");
        return;
    };
    // SAFETY: réglage du processus, avant toute fenêtre.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let b = base.join(format!("outreverre-glisser-{}", std::process::id()));
    let (de, vers) = (b.join("de"), b.join("vers"));
    for d in [&de, &vers, &b.join("donnees")] {
        fs::create_dir_all(d).unwrap();
    }
    fs::write(de.join("é.txt"), "contenu").unwrap();
    let haute = ouvre(&de, &b.join("donnees"), 0);
    let milieu = haute.point(0, 345).y;
    let basse = ouvre(&vers, &b.join("donnees"), milieu);
    sleep(Duration::from_secs(3));

    // En-tête, titre et colonnes : la première ligne commence à 132.
    let prise = haute.point(300, 148);
    let mut lache = basse.point(300, 230);
    lache.y += milieu;
    for (f, p) in [(&haute, prise), (&basse, lache)] {
        // SAFETY: lectures.
        let la = unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) };
        assert_eq!(la, f.1, "une autre fenêtre couvre la nôtre");
    }
    va(prise);
    souris(MOUSEEVENTF_LEFTDOWN);
    for i in 1..=20 {
        va(POINT {
            x: prise.x + (lache.x - prise.x) * i / 20,
            y: prise.y + (lache.y - prise.y) * i / 20,
        });
    }
    // Windows mène maintenant le geste, depuis son propre fil.
    sleep(Duration::from_millis(500));
    va(lache);
    souris(MOUSEEVENTF_LEFTUP);

    let arrive = vers.join("é.txt");
    attend("le fichier arrive", || {
        fs::read(&arrive).is_ok_and(|t| t == b"contenu")
    });
    assert!(de.join("é.txt").exists(), "l'original reste");

    drop((haute, basse));
    sleep(Duration::from_millis(300));
    fs::remove_dir_all(&b).unwrap();
}
