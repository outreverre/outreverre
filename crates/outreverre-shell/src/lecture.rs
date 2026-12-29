//! Lire un dossier et ses changements au plus près du système de fichiers.

use std::{collections::VecDeque, path::Path};

use outreverre_core::{Changement, Entree};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_IO_INCOMPLETE, ERROR_NO_MORE_FILES, ERROR_NOTIFY_ENUM_DIR, HANDLE,
        },
        Storage::FileSystem::{
            CreateFileW, FILE_ACTION_ADDED, FILE_ACTION_MODIFIED, FILE_ACTION_REMOVED,
            FILE_ACTION_RENAMED_NEW_NAME, FILE_ACTION_RENAMED_OLD_NAME, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES, FILE_LIST_DIRECTORY,
            FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME,
            FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
            FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileFullDirectoryInfo,
            GetFileInformationByHandleEx, OPEN_EXISTING, ReadDirectoryChangesExW,
            ReadDirectoryChangesW, ReadDirectoryNotifyExtendedInformation, SYNCHRONIZE,
        },
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            Threading::{CreateEventW, SetEvent},
        },
    },
    core::{Error, PCWSTR, Result},
};

use crate::texte::{chemin_large, cle_de_tri};

/// Un descripteur fermé à sa destruction.
#[derive(Debug)]
pub(crate) struct Poignee(pub(crate) HANDLE);

// SAFETY: un descripteur du noyau s'utilise et se ferme depuis n'importe quel fil.
unsafe impl Send for Poignee {}
// SAFETY: idem, le noyau synchronise les appels.
unsafe impl Sync for Poignee {}

impl Drop for Poignee {
    fn drop(&mut self) {
        // SAFETY: descripteur valide, possédé, fermé une seule fois.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

impl Poignee {
    /// Événement à remise à zéro automatique, ou manuelle.
    pub(crate) fn evenement(manuel: bool) -> Result<Self> {
        // SAFETY: paramètres sans pointeur.
        unsafe { CreateEventW(None, manuel, false, PCWSTR::null()).map(Self) }
    }

    pub(crate) fn signale(&self) {
        // SAFETY: événement vivant.
        unsafe {
            let _ = SetEvent(self.0);
        }
    }
}

fn ouvre(chemin: &Path, options: FILE_FLAGS_AND_ATTRIBUTES) -> Result<Poignee> {
    let nom = chemin_large(chemin);
    // SAFETY: nom terminé par zéro, vivant pendant l'appel. Le partage complet laisse les autres
    // programmes renommer ou supprimer le dossier.
    unsafe {
        CreateFileW(
            PCWSTR(nom.as_ptr()),
            (FILE_LIST_DIRECTORY | SYNCHRONIZE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | options,
            None,
        )
        .map(Poignee)
    }
}

/// Lecture bornée d'un entier petit-boutiste.
fn u32_a(t: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(t.get(i..i + 4)?.try_into().ok()?))
}

fn i64_a(t: &[u8], i: usize) -> Option<i64> {
    Some(i64::from_le_bytes(t.get(i..i + 8)?.try_into().ok()?))
}

fn unites(t: &[u8], i: usize, octets: u32) -> Option<Vec<u16>> {
    Some(
        t.get(i..i.checked_add(octets as usize)?)?
            .as_chunks()
            .0
            .iter()
            .map(|p| u16::from_le_bytes(*p))
            .collect(),
    )
}

fn entree(nom: Vec<u16>, taille: i64, modifie: i64, attributs: u32) -> Entree {
    let (texte, brut) = match String::from_utf16(&nom) {
        Ok(t) => (t, None),
        Err(_) => (lisible(&nom), Some(nom.clone().into_boxed_slice())),
    };
    Entree {
        nom: texte.into(),
        brut,
        cle: cle_de_tri(&nom),
        taille: u64::try_from(taille).unwrap_or(0),
        modifie,
        attributs,
        adresse: None,
    }
}

/// Nom mal formé, rendu sans ambiguïté : deux noms différents restent différents.
fn lisible(nom: &[u16]) -> String {
    char::decode_utf16(nom.iter().copied())
        .map(|c| match c {
            Ok(c) => c.to_string(),
            Err(e) => format!("\u{fffd}{:04X}", e.unpaired_surrogate()),
        })
        .collect()
}

/// Lecture d'un dossier, tampon par tampon.
#[derive(Debug)]
pub(crate) struct Lecteur {
    dossier: Poignee,
    /// En mots de 64 bits : Windows exige cet alignement.
    tampon: Vec<u64>,
}

impl Lecteur {
    pub(crate) fn new(chemin: &Path) -> Result<Self> {
        Ok(Self {
            dossier: ouvre(chemin, FILE_FLAGS_AND_ATTRIBUTES(0))?,
            tampon: vec![0; 8 * 1024],
        })
    }

    /// Le lot suivant, ou rien quand tout est lu.
    pub(crate) fn suite(&mut self) -> Result<Option<Vec<Entree>>> {
        let octets = size_of_val(self.tampon.as_slice());
        // SAFETY: tampon aligné et possédé, longueur exacte.
        let lu = unsafe {
            GetFileInformationByHandleEx(
                self.dossier.0,
                FileFullDirectoryInfo,
                self.tampon.as_mut_ptr().cast(),
                u32::try_from(octets).unwrap_or(0),
            )
        };
        match lu {
            Err(e) if e.code() == ERROR_NO_MORE_FILES.to_hresult() => return Ok(None),
            autre => autre?,
        }
        Ok(Some(lit_lot(octets_de(&self.tampon))))
    }
}

fn octets_de(mots: &[u64]) -> &[u8] {
    // SAFETY: mêmes octets, alignement moins strict, durée de vie de l'emprunt.
    unsafe { std::slice::from_raw_parts(mots.as_ptr().cast(), size_of_val(mots)) }
}

/// Décode des `FILE_FULL_DIR_INFO`. Un enregistrement incohérent arrête la lecture du lot.
fn lit_lot(t: &[u8]) -> Vec<Entree> {
    let mut lot = Vec::with_capacity(512);
    let mut base = 0_usize;
    while let Some(e) = t.get(base..) {
        let un = || {
            let nom = unites(e, 68, u32_a(e, 60)?)?;
            Some((nom, i64_a(e, 40)?, i64_a(e, 24)?, u32_a(e, 56)?))
        };
        let Some((nom, taille, modifie, attributs)) = un() else {
            break;
        };
        const POINT: u16 = b'.' as u16;
        if !nom.is_empty() && nom != [POINT] && nom != [POINT, POINT] {
            lot.push(entree(nom, taille, modifie, attributs));
        }
        match u32_a(e, 0) {
            Some(n) if n > 0 => base += n as usize,
            _ => break,
        }
    }
    lot
}

/// Ce que le suivi rapporte.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Nouvelles {
    /// Une fausse alerte, rien à lire.
    Rien,
    Changements(Vec<Changement>),
    /// Des changements ont été perdus, ou le volume ne les détaille pas.
    ARelire,
}

/// Suivi des changements d'un dossier.
#[allow(missing_debug_implementations)]
pub(crate) struct Suivi {
    dossier: Poignee,
    pub(crate) evenement: Poignee,
    // Le noyau écrit dans ces deux-là : leur adresse ne doit pas changer.
    attente: Box<OVERLAPPED>,
    tampon: Vec<u64>,
    detaille: bool,
    arme: bool,
    /// Ancien nom d'un renommage dont le nouveau n'est pas encore arrivé.
    ancien: Option<Box<str>>,
}

// SAFETY: les pointeurs de l'OVERLAPPED ne visent que des objets possédés par la structure.
unsafe impl Send for Suivi {}

impl Suivi {
    /// Commence à suivre. À appeler avant la lecture, sinon un changement peut passer entre les deux.
    pub(crate) fn new(chemin: &Path) -> Result<Self> {
        let evenement = Poignee::evenement(true)?;
        let mut s = Self {
            dossier: ouvre(chemin, FILE_FLAG_OVERLAPPED)?,
            attente: Box::new(OVERLAPPED {
                hEvent: evenement.0,
                ..Default::default()
            }),
            evenement,
            // 64 Ko : au-delà, les partages réseau refusent.
            tampon: vec![0; 8 * 1024],
            detaille: true,
            arme: false,
            ancien: None,
        };
        s.arme()?;
        Ok(s)
    }

    fn arme(&mut self) -> Result<()> {
        let filtre = FILE_NOTIFY_CHANGE_FILE_NAME
            | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_ATTRIBUTES
            | FILE_NOTIFY_CHANGE_SIZE
            | FILE_NOTIFY_CHANGE_LAST_WRITE;
        let octets = size_of_val(self.tampon.as_slice()) as u32;
        let tampon = self.tampon.as_mut_ptr().cast();
        let attente = std::ptr::from_mut(&mut *self.attente);
        // SAFETY: le tampon et l'OVERLAPPED vivent jusqu'à la fin de l'opération, que `drop` attend.
        unsafe {
            if self.detaille {
                let r = ReadDirectoryChangesExW(
                    self.dossier.0,
                    tampon,
                    octets,
                    false,
                    filtre,
                    None,
                    Some(attente),
                    None,
                    ReadDirectoryNotifyExtendedInformation,
                );
                if r.is_ok() {
                    self.arme = true;
                    return Ok(());
                }
                // Le système de fichiers ne sait pas détailler : on relira à chaque alerte.
                self.detaille = false;
            }
            ReadDirectoryChangesW(
                self.dossier.0,
                tampon,
                octets,
                false,
                filtre,
                None,
                Some(attente),
                None,
            )?;
        }
        self.arme = true;
        Ok(())
    }

    /// À appeler quand l'événement est signalé. Réarme aussitôt.
    pub(crate) fn recolte(&mut self) -> Result<Nouvelles> {
        let mut lus = 0;
        // SAFETY: opération lancée par `arme` sur ce même descripteur.
        let r = unsafe { GetOverlappedResult(self.dossier.0, &*self.attente, &mut lus, false) };
        let perdu = match r {
            Ok(()) => lus == 0,
            Err(e) if e.code() == ERROR_IO_INCOMPLETE.to_hresult() => return Ok(Nouvelles::Rien),
            Err(e) if e.code() == ERROR_NOTIFY_ENUM_DIR.to_hresult() => true,
            Err(e) => {
                self.arme = false;
                return Err(e);
            }
        };
        self.arme = false;
        let nouvelles = if perdu || !self.detaille {
            self.ancien = None;
            Nouvelles::ARelire
        } else {
            let t = octets_de(&self.tampon).get(..lus as usize);
            Nouvelles::Changements(lit_changements(t.unwrap_or_default(), &mut self.ancien))
        };
        self.arme()?;
        Ok(nouvelles)
    }
}

impl Drop for Suivi {
    fn drop(&mut self) {
        if self.arme {
            let mut lus = 0;
            // SAFETY: annule notre opération puis attend que le noyau ait lâché le tampon.
            unsafe {
                let _ = CancelIoEx(self.dossier.0, Some(&*self.attente));
                let _ = GetOverlappedResult(self.dossier.0, &*self.attente, &mut lus, true);
            }
        }
    }
}

/// Décode des `FILE_NOTIFY_EXTENDED_INFORMATION`.
fn lit_changements(t: &[u8], ancien: &mut Option<Box<str>>) -> Vec<Changement> {
    let mut v = VecDeque::new();
    let mut base = 0_usize;
    while let Some(e) = t.get(base..) {
        let un = || {
            let nom = unites(e, 84, u32_a(e, 80)?)?;
            Some((
                u32_a(e, 4)?,
                entree(nom, i64_a(e, 48)?, i64_a(e, 16)?, u32_a(e, 56)?),
            ))
        };
        let Some((action, entree)) = un() else { break };
        if action == FILE_ACTION_RENAMED_NEW_NAME.0 {
            v.push_back(match ancien.take() {
                Some(a) => Changement::Renomme(a, entree),
                None => Changement::Present(entree),
            });
        } else if action == FILE_ACTION_RENAMED_OLD_NAME.0 {
            if let Some(a) = ancien.replace(entree.nom) {
                v.push_back(Changement::Absent(a));
            }
        } else if action == FILE_ACTION_REMOVED.0 {
            v.push_back(Changement::Absent(entree.nom));
        } else if action == FILE_ACTION_ADDED.0 || action == FILE_ACTION_MODIFIED.0 {
            v.push_back(Changement::Present(entree));
        }
        match u32_a(e, 0) {
            Some(n) if n > 0 => base += n as usize,
            _ => break,
        }
    }
    v.into()
}

/// Message de Windows pour une erreur, sans son point ni son retour à la ligne.
pub(crate) fn explique(e: &Error) -> String {
    let m = e.message();
    let m = m.trim().trim_end_matches('.');
    if m.is_empty() {
        format!("Erreur {:#010x}", e.code().0)
    } else {
        m.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn avis(suivant: u32, action: u32, nom: &str) -> Vec<u8> {
        let nom: Vec<u8> = nom.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut v = vec![0; 84];
        let mut pose = |i: usize, x: u32| v.splice(i..i + 4, x.to_le_bytes()).count();
        pose(0, suivant);
        pose(4, action);
        pose(48, 7);
        pose(80, nom.len() as u32);
        v.extend(nom);
        v
    }

    #[test]
    fn un_renommage_coupe_entre_deux_tampons() {
        let mut ancien = None;
        assert!(lit_changements(&avis(0, 4, "a"), &mut ancien).is_empty());
        let v = lit_changements(&avis(0, 5, "b"), &mut ancien);
        assert!(
            matches!(v.as_slice(), [Changement::Renomme(a, e)] if &**a == "a" && &*e.nom == "b" && e.taille == 7)
        );
    }

    #[test]
    fn les_messages_faux_ne_font_pas_paniquer() {
        let bon = avis(0, 1, "fichier");
        for n in 0..bon.len() {
            let coupe = bon.get(..n).unwrap_or_default();
            assert!(lit_changements(coupe, &mut None).is_empty());
            lit_lot(coupe);
        }
        for i in 0..bon.len() {
            let mut faux = bon.clone();
            faux.splice(i..=i, [0xff]);
            lit_changements(&faux, &mut None);
            lit_lot(&faux);
        }
    }

    #[test]
    fn les_noms_mal_formes_restent_distincts() {
        let a = entree(vec![0xd800, 0x61], 0, 0, 0);
        let b = entree(vec![0xd801, 0x61], 0, 0, 0);
        assert_ne!(a.nom, b.nom);
        assert_eq!(a.brut.as_deref(), Some([0xd800, 0x61].as_slice()));
    }
}
