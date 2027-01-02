//! Lancer un programme à nous avec les droits d'administrateur, et lui parler.
//!
//! Windows ne laisse pas passer de tuyaux à travers sa demande d'accord. Le programme lancé rejoint
//! donc deux tuyaux nommés, un par sens : sur un seul, lire bloquerait l'écriture. Chaque bout
//! vérifie le processus d'en face, pour qu'un autre programme ne prenne pas la place.

use std::{
    fs::{File, OpenOptions},
    hash::{BuildHasher as _, Hasher as _, RandomState},
    io,
    os::windows::{
        ffi::OsStrExt as _,
        fs::OpenOptionsExt as _,
        io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle},
    },
    path::Path,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{
            ERROR_CANCELLED, ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING, HANDLE, HWND, WAIT_TIMEOUT,
        },
        Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
        },
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId,
                GetNamedPipeServerProcessId, PIPE_NOWAIT, PIPE_READMODE_BYTE,
                PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT, SetNamedPipeHandleState,
            },
            Threading::{GetProcessId, WaitForSingleObject},
        },
        UI::{
            Shell::{
                SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
            },
            WindowsAndMessaging::SW_HIDE,
        },
    },
    core::{PCWSTR, w},
};

use crate::lecture::Poignee;

/// Premier argument du programme lancé ainsi.
pub const RELIE: &str = "--relie";
/// Le programme est lancé : il n'a plus qu'à ouvrir ses tuyaux.
const PATIENCE: Duration = Duration::from_secs(30);

/// Le programme lancé, et ses deux tuyaux.
pub(crate) struct Relie {
    pub(crate) de: File,
    pub(crate) vers: File,
    processus: Poignee,
}

impl Relie {
    pub(crate) fn attend_la_fin(&self) {
        // SAFETY: descripteur vivant.
        unsafe {
            WaitForSingleObject(self.processus.0, u32::MAX);
        }
    }
}

/// L'utilisateur a-t-il refusé son accord à Windows ?
#[must_use]
pub fn renonce(e: &io::Error) -> bool {
    e.raw_os_error() == Some(ERROR_CANCELLED.0.cast_signed())
}

fn large(t: &std::ffi::OsStr) -> Vec<u16> {
    t.encode_wide().chain([0]).collect()
}

fn autre() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Un autre programme a pris la place",
    )
}

fn tuyau(nom: &str) -> io::Result<File> {
    let nom = large(nom.as_ref());
    // SAFETY: nom terminé par zéro, vivant pendant l'appel. Le descripteur n'appartient qu'à nous.
    unsafe {
        let h = CreateNamedPipeW(
            PCWSTR(nom.as_ptr()),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            1 << 16,
            1 << 16,
            0,
            None,
        );
        if h.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedHandle::from_raw_handle(h.0).into())
    }
}

/// Attend que `processus`, et lui seul, ouvre ce tuyau.
fn accueille(t: &File, processus: &Poignee) -> io::Result<()> {
    let h = HANDLE(t.as_raw_handle());
    let limite = Instant::now() + PATIENCE;
    // SAFETY: descripteurs vivants, résultats locaux.
    unsafe {
        loop {
            match ConnectNamedPipe(h, None) {
                Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => break,
                Ok(()) => {}
                Err(e) if e.code() == ERROR_PIPE_LISTENING.to_hresult() => {}
                Err(e) => return Err(e.into()),
            }
            if WaitForSingleObject(processus.0, 10) != WAIT_TIMEOUT || Instant::now() > limite {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
        }
        let mut qui = 0;
        GetNamedPipeClientProcessId(h, &mut qui)?;
        if qui != GetProcessId(processus.0) {
            return Err(autre());
        }
        SetNamedPipeHandleState(h, Some(&(PIPE_READMODE_BYTE | PIPE_WAIT)), None, None)?;
    }
    Ok(())
}

/// Lance `programme`, et attend qu'il rejoigne ses tuyaux. Avec `eleve`, Windows demande d'abord
/// l'accord de l'utilisateur, devant `fenetre` : l'appel dure tant qu'il n'a pas répondu.
///
/// Sans `eleve`, tout se passe de même, mais avec les droits ordinaires. Pour les essais.
///
/// # Errors
/// L'utilisateur refuse : voir [`renonce`]. Sinon, le programme ne démarre pas.
pub(crate) fn lance(programme: &Path, eleve: bool, fenetre: Option<isize>) -> io::Result<Relie> {
    let moi = std::process::id();
    let nom = format!(
        r"\\.\pipe\outreverre-{moi}-{:x}",
        RandomState::new().build_hasher().finish()
    );
    let (de, vers) = (
        tuyau(&format!("{nom}-retour"))?,
        tuyau(&format!("{nom}-aller"))?,
    );
    let fichier = large(programme.as_os_str());
    // Ni espace ni guillemet dans ce nom.
    let arguments = large(format!("{RELIE} {nom} {moi}").as_ref());
    let mut i = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
        hwnd: HWND(fenetre.unwrap_or_default() as *mut _),
        lpVerb: if eleve { w!("runas") } else { w!("open") },
        lpFile: PCWSTR(fichier.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: structure à sa taille, textes terminés par zéro et vivants pendant l'appel. COM est
    // rendu sur ce même fil s'il a été ouvert ici.
    let processus = unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let r = ShellExecuteExW(&mut i);
        if com {
            CoUninitialize();
        }
        r?;
        if i.hProcess.is_invalid() {
            return Err(io::ErrorKind::NotFound.into());
        }
        Poignee(i.hProcess)
    };
    accueille(&de, &processus)?;
    accueille(&vers, &processus)?;
    Ok(Relie {
        de,
        vers,
        processus,
    })
}

/// De l'autre côté : rejoint les tuyaux de celui qui nous a lancés. Rend de quoi lire, puis écrire.
///
/// # Errors
/// Ces tuyaux n'existent pas, ou n'appartiennent pas au processus `lanceur`.
pub fn rejoint(nom: &str, lanceur: u32) -> io::Result<(File, File)> {
    if !nom.starts_with(r"\\.\pipe\outreverre-") {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let ouvre = |sens: &str, lit: bool| {
        let f = OpenOptions::new()
            .read(lit)
            .write(!lit)
            // Celui d'en face apprend qui nous sommes, mais ne peut pas agir avec nos droits.
            .security_qos_flags(SECURITY_IDENTIFICATION.0)
            .open(format!("{nom}-{sens}"))?;
        let mut qui = 0;
        // SAFETY: descripteur vivant, résultat local.
        unsafe { GetNamedPipeServerProcessId(HANDLE(f.as_raw_handle()), &mut qui)? };
        if qui == lanceur { Ok(f) } else { Err(autre()) }
    };
    // Dans l'ordre où l'autre les attend.
    let vers = ouvre("retour", false)?;
    Ok((ouvre("aller", true)?, vers))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn pas_n_importe_quel_tuyau() {
        let moi = std::process::id();
        let nom = format!(r"\\.\pipe\outreverre-essai-{moi}");
        assert!(rejoint(r"C:\Windows\win.ini", moi).is_err());
        assert!(rejoint(&nom, moi).is_err());
        let _a = tuyau(&format!("{nom}-retour")).unwrap();
        let _b = tuyau(&format!("{nom}-aller")).unwrap();
        // La place est prise : personne ne peut s'y glisser après nous.
        assert!(tuyau(&format!("{nom}-aller")).is_err());
        assert_eq!(
            rejoint(&nom, moi + 1).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }

    /// Un programme qui ne rejoint rien ne fait pas attendre.
    #[test]
    fn un_muet_ne_bloque_pas() {
        let p = Path::new(r"C:\Windows\System32\whoami.exe");
        let depart = Instant::now();
        assert!(lance(p, false, None).is_err());
        assert!(depart.elapsed() < PATIENCE);
    }
}
