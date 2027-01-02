//! Copie, déplace, renomme et supprime pour une fenêtre, dans un processus à part.
//!
//! La fenêtre peut se fermer ou planter : le travail va au bout. Il ne remplace alors rien et
//! laisse de côté ce qui demanderait une réponse.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod travail;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use std::{io, process::ExitCode};

    let mut args = std::env::args_os().skip(1);
    let Some(premier) = args.next() else {
        eprintln!("Usage : outreverre-travail <dossier des journaux>");
        return ExitCode::FAILURE;
    };
    if premier != outreverre_shell::eleve::RELIE {
        travail::sert(premier.into(), io::stdin(), io::stdout(), false);
        return ExitCode::SUCCESS;
    }
    // Avec les droits d'administrateur : une seule opération, pour celui qui nous a lancés.
    let relie = || {
        let nom = args.next()?.into_string().ok()?;
        let lanceur = args.next()?.to_str()?.parse().ok()?;
        let (mut de, vers) = outreverre_shell::eleve::rejoint(&nom, lanceur).ok()?;
        let journaux = outreverre_ipc::lit_texte(&mut de).ok()?;
        Some((journaux, de, vers))
    };
    let Some((journaux, de, vers)) = { relie }() else {
        return ExitCode::FAILURE;
    };
    travail::sert(journaux.into(), de, vers, true);
    ExitCode::SUCCESS
}

#[cfg(not(windows))]
fn main() {}
