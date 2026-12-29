//! Dit quand un lieu du Shell change.

use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    time::SystemTime,
};

use outreverre_ipc::Lecture;
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM},
        System::{
            Com::CoTaskMemFree,
            SystemServices::{SFGAO_FILESYSTEM, SFGAO_FOLDER, SFGAO_STREAM},
        },
        UI::{
            Shell::{
                Common::ITEMIDLIST, IShellItem, SHCNE_CREATE, SHCNE_DELETE, SHCNE_DRIVEADD,
                SHCNE_DRIVEREMOVED, SHCNE_MEDIAINSERTED, SHCNE_MEDIAREMOVED, SHCNE_MKDIR,
                SHCNE_NETSHARE, SHCNE_NETUNSHARE, SHCNE_RENAMEFOLDER, SHCNE_RENAMEITEM,
                SHCNE_RMDIR, SHCNE_SERVERDISCONNECT, SHCNE_UPDATEDIR, SHCNE_UPDATEITEM,
                SHCNRF_InterruptLevel, SHCNRF_NewDelivery, SHCNRF_ShellLevel,
                SHChangeNotification_Lock, SHChangeNotification_Unlock, SHChangeNotifyEntry,
                SHChangeNotifyRegister, SHGetIDListFromObject, SIGDN_FILESYSPATH,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, DBT_DEVNODES_CHANGED,
                DefWindowProcW, DispatchMessageW, GetMessageW, KillTimer, MSG, PostMessageW,
                RegisterClassW, SetTimer, WINDOW_EX_STYLE, WM_APP, WM_DEVICECHANGE, WM_TIMER,
                WNDCLASSW, WS_POPUP,
            },
        },
    },
    core::{PCWSTR, Result, w},
};

use crate::lieux::{PROFONDEUR, prends, trouve};

const AVIS: u32 = WM_APP;
const CHANGE: u32 = WM_APP + 1;
/// Une rafale ne donne qu'un signal, après ce silence.
const SILENCE: u32 = 400;
/// Une rafale sans fin en donne quand même un, après tant d'avis.
const RAFALE: u32 = 200;
const CE_PC: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";

/// Un appareil branché ou retiré compte : vrai pour Ce PC et ce qu'il contient.
static APPAREILS: AtomicBool = AtomicBool::new(false);
static AVIS_RECUS: AtomicU32 = AtomicU32::new(0);
/// L'archive qui contient ce lieu, et son état connu. Windows n'annonce rien de son contenu.
static ARCHIVE: Mutex<Option<(PathBuf, Etat)>> = Mutex::new(None);

type Etat = Option<(SystemTime, u64)>;

fn etat(p: &Path) -> Etat {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// L'archive elle-même, ou celle qui contient l'élément.
fn archive(i: &IShellItem) -> Option<IShellItem> {
    let mut ici = i.clone();
    for _ in 0..PROFONDEUR {
        // SAFETY: appels COM sur un élément vivant.
        unsafe {
            let a = ici
                .GetAttributes(SFGAO_FOLDER | SFGAO_STREAM | SFGAO_FILESYSTEM)
                .ok()?;
            if a.contains(SFGAO_FILESYSTEM) {
                return (a.contains(SFGAO_FOLDER) && a.contains(SFGAO_STREAM)).then_some(ici);
            }
            ici = ici.GetParent().ok()?;
        }
    }
    None
}

/// S'abonne aux changements d'un lieu. À faire avant de le lire, pour ne rien manquer.
pub(crate) fn commence(adresse: &str) -> Result<()> {
    APPAREILS.store(
        adresse
            .get(..CE_PC.len())
            .is_some_and(|a| a.eq_ignore_ascii_case(CE_PC)),
        Relaxed,
    );
    let mut i = trouve(adresse)?;
    if let Some(a) = archive(&i) {
        // SAFETY: appels COM sur un élément vivant, texte libéré par `prends`.
        let chemin = PathBuf::from(unsafe { prends(a.GetDisplayName(SIGDN_FILESYSPATH)?) });
        let connu = etat(&chemin);
        *ARCHIVE.lock().unwrap_or_else(PoisonError::into_inner) = Some((chemin, connu));
        // SAFETY: idem.
        i = unsafe { a.GetParent()? };
    }
    let evenements = [
        SHCNE_CREATE,
        SHCNE_DELETE,
        SHCNE_MKDIR,
        SHCNE_RMDIR,
        SHCNE_RENAMEITEM,
        SHCNE_RENAMEFOLDER,
        SHCNE_UPDATEITEM,
        SHCNE_UPDATEDIR,
        SHCNE_DRIVEADD,
        SHCNE_DRIVEREMOVED,
        SHCNE_MEDIAINSERTED,
        SHCNE_MEDIAREMOVED,
        SHCNE_NETSHARE,
        SHCNE_NETUNSHARE,
        SHCNE_SERVERDISCONNECT,
    ];
    let masque = evenements.iter().fold(0, |m, e| m | e.0);
    // SAFETY: classe et textes statiques, liste d'identifiants copiée par Windows puis libérée une
    // fois. La fenêtre n'est jamais montrée ; ordinaire, elle reçoit les annonces d'appareils.
    unsafe {
        let nom = w!("OutreverreVeille");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(recoit),
            lpszClassName: nom,
            ..Default::default()
        });
        let f = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            nom,
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )?;
        let liste: *mut ITEMIDLIST = SHGetIDListFromObject(&i)?;
        let n = SHChangeNotifyRegister(
            f,
            SHCNRF_ShellLevel | SHCNRF_InterruptLevel | SHCNRF_NewDelivery,
            masque as i32,
            AVIS,
            1,
            &SHChangeNotifyEntry {
                pidl: liste,
                fRecursive: false.into(),
            },
        );
        CoTaskMemFree(Some(liste.cast()));
        if n == 0 {
            return Err(windows::core::Error::from_thread());
        }
    }
    Ok(())
}

/// Écrit un signal à chaque changement, jusqu'à ce que la fenêtre n'en veuille plus.
pub(crate) fn continue_(sortie: &mut impl Write) -> io::Result<()> {
    let mut m = MSG::default();
    // SAFETY: message local, fenêtre de ce fil.
    while unsafe { GetMessageW(&mut m, None, 0, 0) }.0 > 0 {
        if m.message == CHANGE {
            Lecture::Change.ecrit(sortie)?;
        } else {
            // SAFETY: message reçu à l'instant.
            unsafe { DispatchMessageW(&m) };
        }
    }
    Ok(())
}

extern "system" fn recoit(f: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: appelée par Windows avec une fenêtre vivante. L'avis est verrouillé puis rendu, sans
    // être lu : tout sera relu.
    unsafe {
        let avis = match message {
            AVIS => {
                let v = SHChangeNotification_Lock(HANDLE(w.0 as _), l.0 as u32, None, None);
                if !v.is_invalid() {
                    let _ = SHChangeNotification_Unlock(v);
                }
                true
            }
            WM_DEVICECHANGE => {
                APPAREILS.load(Relaxed)
                    && [
                        DBT_DEVICEARRIVAL,
                        DBT_DEVICEREMOVECOMPLETE,
                        DBT_DEVNODES_CHANGED,
                    ]
                    .contains(&(w.0 as u32))
            }
            WM_TIMER => {
                let _ = KillTimer(Some(f), 1);
                AVIS_RECUS.store(0, Relaxed);
                let mut a = ARCHIVE.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some((chemin, connu)) = a.as_mut() {
                    let neuf = etat(chemin);
                    if *connu == neuf {
                        // Un voisin de l'archive.
                        return LRESULT(0);
                    }
                    *connu = neuf;
                }
                let _ = PostMessageW(Some(f), CHANGE, WPARAM(0), LPARAM(0));
                return LRESULT(0);
            }
            _ => return DefWindowProcW(f, message, w, l),
        };
        if avis && AVIS_RECUS.fetch_add(1, Relaxed) < RAFALE {
            SetTimer(Some(f), 1, SILENCE, None);
        }
        LRESULT(1)
    }
}
