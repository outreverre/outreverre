//! Copie, déplace, renomme et supprime pour une fenêtre, dans un processus à part.
//!
//! La fenêtre peut se fermer ou planter : le travail va au bout. Il ne remplace alors rien et
//! laisse de côté ce qui demanderait une réponse.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod travail;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    let Some(journaux) = std::env::args_os().nth(1) else {
        eprintln!("Usage : outreverre-travail <dossier des journaux>");
        return std::process::ExitCode::FAILURE;
    };
    travail::sert(journaux.into());
    std::process::ExitCode::SUCCESS
}

#[cfg(not(windows))]
fn main() {}
