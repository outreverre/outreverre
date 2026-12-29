//! Noms des types de fichiers, demandés à Windows une fois par extension.

use std::{cell::RefCell, collections::HashMap};

use async_channel::Sender;
use outreverre_core::Groupe;
use outreverre_shell::lieux::nom_du_type;

use crate::onglet::{Nouvelle, ailleurs};

/// Au-delà, on oublie tout : un dossier peut avoir une extension par fichier.
const PLUS: usize = 4096;

/// Rien tant que Windows n'a pas répondu, ou s'il n'a pas de vrai nom.
#[derive(Default)]
pub(crate) struct Types {
    connus: HashMap<String, Option<String>>,
    /// À demander à la fin du dessin.
    manquants: RefCell<Vec<String>>,
}

impl Types {
    pub(crate) fn nom(&self, extension: &str) -> String {
        if extension.is_empty() {
            return "Fichier".to_owned();
        }
        let e = extension.to_lowercase();
        match self.connus.get(&e) {
            Some(Some(nom)) => return nom.clone(),
            Some(None) => {}
            None => self.manquants.borrow_mut().push(e),
        }
        format!("Fichier {}", extension.to_uppercase())
    }

    pub(crate) fn demande(&mut self, envoi: &Sender<Nouvelle>) {
        let mut v = self.manquants.take();
        v.sort();
        v.dedup();
        if v.is_empty() {
            return;
        }
        if self.connus.len() > PLUS {
            self.connus.clear();
        }
        self.connus.extend(v.iter().map(|e| (e.clone(), None)));
        ailleurs(envoi, move || {
            let nomme = |e: String| {
                let nom = nom_du_type(&e);
                (e, nom)
            };
            Some(Nouvelle::Types(v.into_iter().map(nomme).collect()))
        });
    }

    pub(crate) fn recoit(&mut self, v: Vec<(String, Option<String>)>) {
        self.connus.extend(v);
    }

    pub(crate) fn titre(&self, g: &Groupe) -> String {
        match g {
            Groupe::Dossiers => "Dossiers",
            Groupe::Lettre(c) => return c.to_string(),
            Groupe::Chiffres => "0 à 9",
            Groupe::AutresNoms => "Autres noms",
            Groupe::Aujourdhui => "Aujourd'hui",
            Groupe::Hier => "Hier",
            Groupe::Semaine => "Ces 7 derniers jours",
            Groupe::Mois => "Ces 30 derniers jours",
            Groupe::Annee => "Cette dernière année",
            Groupe::PlusAncien => "Plus ancien",
            Groupe::DateInconnue => "Date inconnue ou future",
            Groupe::Type(e) => return self.nom(e),
            Groupe::Texte(t) => return t.to_string(),
            Groupe::SansValeur => "Non renseigné",
            Groupe::TresCourt => "Moins d'une minute",
            Groupe::Court => "De 1 à 5 minutes",
            Groupe::Long => "De 5 à 30 minutes",
            Groupe::TresLong => "De 30 minutes à 1 heure",
            Groupe::UneHeure => "1 heure et plus",
            Groupe::Vide => "Vides",
            Groupe::Petit => "Moins de 1 Mo",
            Groupe::Moyen => "De 1 à 100 Mo",
            Groupe::Grand => "De 100 Mo à 1 Go",
            Groupe::Enorme => "1 Go et plus",
        }
        .to_owned()
    }
}
