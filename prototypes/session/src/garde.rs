//! Prototype (e) : surveille la barre et rend la main à l'Explorateur.

use std::{
    collections::VecDeque,
    process::Command,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, LPARAM, WPARAM},
        System::Registry::{
            HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
            RegSetKeyValueW,
        },
        System::Threading::{INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
        UI::WindowsAndMessaging::{FindWindowW, IsWindowVisible, PostMessageW, WM_CLOSE},
    },
    core::{PCWSTR, w},
};

use crate::journal::note;

const WINLOGON: PCWSTR = w!("Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon");
const VALEUR: PCWSTR = w!("Shell");
/// Réglage d'origine, rangé par le script qui pose le nôtre. Absent : il n'y en avait pas.
const AVANT: PCWSTR = w!("OutreverreShellAvant");

/// Trois plantages en une minute, et on arrête d'insister.
#[derive(Debug, Default)]
struct Suivi(VecDeque<Instant>);

impl Suivi {
    fn plantage(&mut self, maintenant: Instant) -> bool {
        self.0.push_back(maintenant);
        self.0
            .retain(|t| maintenant.duration_since(*t) < Duration::from_secs(60));
        self.0.len() >= 3
    }
}

fn barre_visible() -> bool {
    // SAFETY: classe constante terminée par un zéro, aucun pointeur conservé.
    unsafe {
        FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).is_ok_and(|f| IsWindowVisible(f).as_bool())
    }
}

/// Remet le réglage d'origine. À faire avant de lancer l'Explorateur : sinon il se croit simple
/// fenêtre de fichiers et n'affiche ni barre ni bureau.
fn remet_le_reglage() -> windows::core::Result<&'static str> {
    let mut avant = [0_u16; 1024];
    let mut taille = u32::try_from(size_of_val(&avant)).unwrap_or(0);
    // SAFETY: `taille` donne la place réelle de `avant`, en octets ; les noms sont constants.
    let lu = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            WINLOGON,
            AVANT,
            RRF_RT_REG_SZ,
            None,
            Some(avant.as_mut_ptr().cast()),
            Some(&raw mut taille),
        )
    };
    if lu.is_ok() {
        // SAFETY: `taille` octets de `avant` viennent d'être écrits par l'appel précédent.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                WINLOGON,
                VALEUR,
                REG_SZ.0,
                Some(avant.as_ptr().cast()),
                taille,
            )
        }
        .ok()?;
        return Ok("valeur d'origine rétablie");
    }
    // SAFETY: noms constants terminés par un zéro.
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, WINLOGON, VALEUR) }.ok()?;
    Ok("valeur retirée, il n'y en avait pas à l'origine")
}

fn rend_la_main(raison: &str) {
    let debut = Instant::now();
    note(&format!("GARDE rend la main : {raison}"));
    match remet_le_reglage() {
        Ok(fait) => note(&format!("GARDE registre : {fait}")),
        Err(e) => note(&format!("GARDE registre : ÉCHEC {e}")),
    }
    match Command::new("explorer.exe").spawn() {
        Ok(p) => note(&format!("GARDE explorer.exe lancé, processus {}", p.id())),
        Err(e) => note(&format!("GARDE explorer.exe : ÉCHEC {e}")),
    }
    while debut.elapsed() < Duration::from_secs(60) {
        if barre_visible() {
            note(&format!(
                "GARDE barre de l'Explorateur visible après {} ms",
                debut.elapsed().as_millis()
            ));
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    note("GARDE barre de l'Explorateur : TOUJOURS ABSENTE après 60 s");
}

/// Dans la barre : si le surveillant meurt, Winlogon ne le relance pas. La barre rend alors la main.
pub(crate) fn surveille_le_surveillant(processus: u32) {
    std::thread::spawn(move || {
        // SAFETY: descripteur ouvert ici, attendu puis refermé une seule fois.
        unsafe {
            let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, processus) else {
                note("BARRE surveillant introuvable");
                return;
            };
            WaitForSingleObject(p, INFINITE);
            let _ = CloseHandle(p);
            // L'Explorateur ne prend la barre que si la nôtre n'existe plus.
            if let Ok(f) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) {
                let _ = PostMessageW(Some(f), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        std::thread::sleep(Duration::from_millis(200));
        rend_la_main("le surveillant est mort");
        std::process::exit(1);
    });
}

/// Lance la barre avec `arguments` et la relance tant qu'elle ne plante pas trop.
pub(crate) fn surveille(arguments: &[String]) {
    let Ok(exe) = std::env::current_exe() else {
        rend_la_main("chemin de l'exécutable inconnu");
        return;
    };
    let mut suivi = Suivi::default();
    loop {
        let debut = Instant::now();
        let mut barre = match Command::new(&exe)
            .args(arguments)
            .args(["--parent", &std::process::id().to_string()])
            .spawn()
        {
            Ok(p) => p,
            Err(e) => {
                rend_la_main(&format!("la barre ne se lance pas : {e}"));
                return;
            }
        };
        note(&format!("GARDE barre lancée, processus {}", barre.id()));
        let mut vue = false;
        let fin = loop {
            match barre.try_wait() {
                Ok(Some(etat)) => break format!("{etat}"),
                Err(e) => break format!("{e}"),
                Ok(None) => {}
            }
            if !vue && barre_visible() {
                vue = true;
                note(&format!(
                    "GARDE barre visible après {} ms",
                    debut.elapsed().as_millis()
                ));
            }
            if !vue && debut.elapsed() > Duration::from_secs(10) {
                let _ = barre.kill();
                let _ = barre.wait();
                rend_la_main("aucune barre visible en dix secondes");
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        note(&format!("GARDE barre arrêtée : {fin}"));
        if suivi.plantage(Instant::now()) {
            rend_la_main("trois plantages en une minute");
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Suivi;
    use std::time::{Duration, Instant};

    #[test]
    fn trois_plantages_en_une_minute() {
        let t = Instant::now();
        let mut s = Suivi::default();
        assert!(!s.plantage(t));
        assert!(!s.plantage(t + Duration::from_secs(20)));
        assert!(s.plantage(t + Duration::from_secs(59)));
    }

    #[test]
    fn les_plantages_espaces_sont_oublies() {
        let t = Instant::now();
        let mut s = Suivi::default();
        for i in 0..10 {
            assert!(!s.plantage(t + Duration::from_secs(i * 31)));
        }
    }
}
