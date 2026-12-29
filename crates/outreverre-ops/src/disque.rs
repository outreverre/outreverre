//! Les gestes élémentaires sur le disque. Tous les chemins reçus sont sous la forme `\\?\`.

#![allow(unsafe_code)]

use std::{
    ffi::{OsString, c_void},
    fs::{self, File, Metadata, OpenOptions},
    io::{self, Read},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
};

use windows::{
    Win32::{
        Foundation::{ERROR_HANDLE_EOF, HANDLE, HLOCAL, LocalFree, WIN32_ERROR},
        Security::{
            ACE_HEADER, ACL, ACL_REVISION, AddAce,
            Authorization::{GetSecurityInfo, SE_FILE_OBJECT, SetSecurityInfo},
            DACL_SECURITY_INFORMATION, GetAce, GetSecurityDescriptorControl, InitializeAcl,
            PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, SE_DACL_PROTECTED,
            UNPROTECTED_DACL_SECURITY_INFORMATION,
        },
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, COPY_FILE_FAIL_IF_EXISTS,
            COPYFILE2_CALLBACK_CHUNK_FINISHED, COPYFILE2_EXTENDED_PARAMETERS, COPYFILE2_MESSAGE,
            COPYFILE2_MESSAGE_ACTION, COPYFILE2_PROGRESS_CANCEL, COPYFILE2_PROGRESS_CONTINUE,
            CopyFile2, DELETE, FILE_ATTRIBUTE_NORMAL, FILE_BASIC_INFO,
            FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
            FILE_DISPOSITION_FLAG_POSIX_SEMANTICS, FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX,
            FILE_DISPOSITION_INFO_EX_FLAGS, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_NO_BUFFERING,
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
            FILE_READ_ATTRIBUTES, FILE_RENAME_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ,
            FILE_SHARE_WRITE, FILE_WRITE_ATTRIBUTES, FileBasicInfo, FileDispositionInfo,
            FileDispositionInfoEx, FileRenameInfo, FindClose, FindFirstStreamW, FindNextStreamW,
            FindStreamInfoStandard, GetFileInformationByHandle, READ_CONTROL,
            SetFileInformationByHandle, WIN32_FIND_STREAM_DATA, WRITE_DAC,
        },
        System::{
            IO::DeviceIoControl,
            Ioctl::{FSCTL_GET_REPARSE_POINT, FSCTL_SET_REPARSE_POINT},
        },
    },
    core::{Error, PCWSTR},
};

use crate::{journal::Habit, moteur::Controle};

/// Une erreur de Windows dont `kind` reconnaît la nature. La conversion d'origine garde un HRESULT,
/// que la bibliothèque standard ne sait pas lire.
fn dit(e: Error) -> io::Error {
    WIN32_ERROR::from_error(&e)
        .map_or_else(|| e.into(), |w| io::Error::from_raw_os_error(w.0 as i32))
}

const TOUT: u32 = FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0;
const LECTURE_SEULE: u32 = 1;
const BLOC: usize = 1 << 20;
const PAGE: usize = 4096;
/// Un point d'analyse tient dans 16 Kio.
const ANALYSE: usize = 16 << 10;

fn large(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}

fn poignee(f: &File) -> HANDLE {
    HANDLE(f.as_raw_handle())
}

/// Forme complète et sans limite de longueur.
pub(crate) fn long(p: &Path) -> io::Result<PathBuf> {
    let p = std::path::absolute(p)?;
    let Some(Component::Prefix(x)) = p.components().next() else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let ajout = match x.kind() {
        Prefix::Disk(_) => r"\\?\",
        Prefix::UNC(..) => r"\\?\UNC\",
        _ => return Ok(p),
    };
    let mut r = OsString::from(ajout);
    let brut: Vec<u16> = p.as_os_str().encode_wide().collect();
    let saute = if ajout.ends_with("UNC\\") { 2 } else { 0 };
    r.push(OsString::from_wide(brut.get(saute..).unwrap_or_default()));
    Ok(r.into())
}

/// La même place, sous la forme que le Shell comprend.
pub(crate) fn court(p: &Path) -> PathBuf {
    let brut: Vec<u16> = p.as_os_str().encode_wide().collect();
    let commence = |t: &str| brut.starts_with(&t.encode_utf16().collect::<Vec<_>>());
    let (tete, saute) = if commence(r"\\\\?\\UNC\\") {
        (r"\\\\", 8)
    } else if commence(r"\\\\?\\") {
        ("", 4)
    } else {
        return p.into();
    };
    let mut r = OsString::from(tete);
    r.push(OsString::from_wide(brut.get(saute..).unwrap_or_default()));
    r.into()
}

fn ouvre(p: &Path, acces: u32, partage: u32, options: u32) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(acces)
        .share_mode(partage)
        .custom_flags(options)
        .open(p)
}

/// Un élément lui-même, fichier, dossier ou lien, sans suivre ce dernier.
fn element(p: &Path, acces: u32) -> io::Result<File> {
    let options = FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0;
    ouvre(p, acces, TOUT, options)
}

/// Volume et numéro d'un élément.
pub(crate) fn identite(p: &Path) -> io::Result<(u32, u64)> {
    let f = element(p, FILE_READ_ATTRIBUTES.0)?;
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: poignée vivante, sortie locale.
    unsafe { GetFileInformationByHandle(poignee(&f), &mut i) }.map_err(dit)?;
    let numero = u64::from(i.nFileIndexHigh) << 32 | u64::from(i.nFileIndexLow);
    Ok((i.dwVolumeSerialNumber, numero))
}

/// Identité d'un dossier de destination, liens suivis.
pub(crate) fn identite_du_dossier(p: &Path) -> io::Result<(u32, u64)> {
    let f = ouvre(
        p,
        FILE_READ_ATTRIBUTES.0,
        TOUT,
        FILE_FLAG_BACKUP_SEMANTICS.0,
    )?;
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: poignée vivante, sortie locale.
    unsafe { GetFileInformationByHandle(poignee(&f), &mut i) }.map_err(dit)?;
    let numero = u64::from(i.nFileIndexHigh) << 32 | u64::from(i.nFileIndexLow);
    Ok((i.dwVolumeSerialNumber, numero))
}

/// Pose dates et attributs. Un champ nul reste tel quel.
fn marque(f: &File, info: FILE_BASIC_INFO) -> io::Result<()> {
    // SAFETY: poignée ouverte avec le droit d'écrire les attributs, structure complète.
    unsafe {
        SetFileInformationByHandle(
            poignee(f),
            FileBasicInfo,
            (&raw const info).cast(),
            size_of::<FILE_BASIC_INFO>() as u32,
        )
    }
    .map_err(dit)
}

fn dates(h: &Habit) -> FILE_BASIC_INFO {
    FILE_BASIC_INFO {
        CreationTime: h.creation as i64,
        LastAccessTime: h.acces as i64,
        LastWriteTime: h.modification as i64,
        ChangeTime: 0,
        // Zéro voudrait dire : ne change rien.
        FileAttributes: if h.attributs == 0 {
            FILE_ATTRIBUTE_NORMAL.0
        } else {
            h.attributs
        },
    }
}

/// Attributs qu'un programme peut poser. Les autres décrivent l'état du fichier.
const POSABLES: u32 = 0x1 | 0x2 | 0x4 | 0x20 | 0x2000;

pub(crate) fn habit(m: &Metadata) -> Habit {
    Habit {
        creation: m.creation_time(),
        acces: m.last_access_time(),
        modification: m.last_write_time(),
        attributs: m.file_attributes() & POSABLES,
    }
}

/// Donne à un dossier les dates et attributs de son original.
pub(crate) fn habille(finale: &Path, h: &Habit) -> io::Result<()> {
    let f = element(finale, FILE_WRITE_ATTRIBUTES.0)?;
    marque(&f, dates(h))
}

fn rend_modifiable(f: &File) -> io::Result<()> {
    let normal = FILE_BASIC_INFO {
        FileAttributes: FILE_ATTRIBUTE_NORMAL.0,
        ..Default::default()
    };
    marque(f, normal)
}

/// Donne à `f` les droits propres à la source. Ceux qu'elle héritait viennent du nouveau dossier.
fn droits(source: &File, f: &File) -> io::Result<()> {
    let mut acl: *mut ACL = std::ptr::null_mut();
    let mut description = PSECURITY_DESCRIPTOR::default();
    // SAFETY: poignées vivantes. `acl` pointe dans `description`, libérée une seule fois, après son
    // dernier usage. Chaque entrée est lue par Windows et recopiée avec la taille qu'elle annonce.
    unsafe {
        GetSecurityInfo(
            poignee(source),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(&mut acl),
            None,
            Some(&mut description),
        )
        .ok()
        .map_err(dit)?;
        let r = (|| {
            if acl.is_null() {
                return Ok(());
            }
            let (mut etat, mut revision) = (0_u16, 0);
            GetSecurityDescriptorControl(description, &mut etat, &mut revision).map_err(dit)?;
            let pose = |a: *const ACL, protection| {
                SetSecurityInfo(
                    poignee(f),
                    SE_FILE_OBJECT,
                    DACL_SECURITY_INFORMATION | protection,
                    None,
                    None,
                    Some(a),
                    None,
                )
                .ok()
                .map_err(dit)
            };
            if etat & SE_DACL_PROTECTED.0 != 0 {
                return pose(acl, PROTECTED_DACL_SECURITY_INFORMATION);
            }
            // Alignée comme une ACL : quatre octets.
            let mut neuve = vec![0_u32; usize::from((*acl).AclSize).div_ceil(4)];
            let n: *mut ACL = neuve.as_mut_ptr().cast();
            InitializeAcl(n, (neuve.len() * 4) as u32, ACL_REVISION).map_err(dit)?;
            let mut propres = 0;
            for i in 0..u32::from((*acl).AceCount) {
                let mut ace: *mut c_void = std::ptr::null_mut();
                GetAce(acl, i, &mut ace).map_err(dit)?;
                let tete = ace.cast::<ACE_HEADER>().read_unaligned();
                const HERITEE: u8 = 0x10;
                if tete.AceFlags & HERITEE == 0 {
                    AddAce(n, ACL_REVISION, u32::MAX, ace, u32::from(tete.AceSize)).map_err(dit)?;
                    propres += 1;
                }
            }
            if propres == 0 {
                return Ok(());
            }
            pose(n, UNPROTECTED_DACL_SECURITY_INFORMATION)
        })();
        LocalFree(Some(HLOCAL(description.0)));
        r
    }
}

/// Mêmes droits propres que la source, pour un dossier neuf.
pub(crate) fn droits_du_dossier(source: &Path, finale: &Path) -> io::Result<()> {
    let s = element(source, READ_CONTROL.0)?;
    let f = element(finale, READ_CONTROL.0 | WRITE_DAC.0)?;
    droits(&s, &f)
}

/// Ce que le dossier contient est inscrit sur le disque au retour.
pub(crate) fn fixe_le_dossier(p: &Path) -> io::Result<()> {
    ouvre(p, FILE_GENERIC_WRITE.0, TOUT, FILE_FLAG_BACKUP_SEMANTICS.0)?.sync_all()
}

/// Efface un élément ouvert, même en lecture seule.
fn efface(f: &File) -> io::Result<()> {
    let ex = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_INFO_EX_FLAGS(
            FILE_DISPOSITION_FLAG_DELETE.0
                | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS.0
                | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE.0,
        ),
    };
    // SAFETY: poignée ouverte avec le droit d'effacer, structures complètes.
    unsafe {
        SetFileInformationByHandle(
            poignee(f),
            FileDispositionInfoEx,
            (&raw const ex).cast(),
            size_of::<FILE_DISPOSITION_INFO_EX>() as u32,
        )
        .or_else(|_| {
            // FAT et certains partages ne connaissent que l'ancienne forme.
            let simple = FILE_DISPOSITION_INFO { DeleteFile: 1 };
            SetFileInformationByHandle(
                poignee(f),
                FileDispositionInfo,
                (&raw const simple).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        })
    }
    .map_err(dit)
}

/// Efface un de nos fichiers temporaires, s'il existe.
pub(crate) fn efface_temporaire(p: &Path) -> io::Result<()> {
    match element(p, DELETE.0 | FILE_WRITE_ATTRIBUTES.0) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(f) => {
            let _ = rend_modifiable(&f);
            efface(&f)
        }
    }
}

/// Efface un fichier ou un lien, même en lecture seule.
pub(crate) fn efface_element(p: &Path) -> io::Result<()> {
    efface(&element(p, DELETE.0)?).or_else(|_| {
        // Sans la forme moderne, la lecture seule doit tomber d'abord.
        let f = element(p, DELETE.0 | FILE_WRITE_ATTRIBUTES.0)?;
        rend_modifiable(&f)?;
        efface(&f)
    })
}

/// Efface un dossier vide. Rend `false` s'il ne l'est pas.
pub(crate) fn efface_dossier_vide(p: &Path) -> io::Result<bool> {
    let essai = |p| match fs::remove_dir(p) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::DirectoryNotEmpty => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e),
    };
    essai(p).or_else(|e| {
        // Un dossier personnalisé est souvent en lecture seule.
        let m = fs::symlink_metadata(p)?;
        if m.file_attributes() & LECTURE_SEULE == 0 {
            return Err(e);
        }
        rend_modifiable(&element(p, FILE_WRITE_ATTRIBUTES.0)?)?;
        essai(p)
    })
}

/// Donne son nom définitif à un élément ouvert. Le remplacement est tout ou rien.
fn nomme(f: &File, finale: &Path, remplace: bool) -> io::Result<()> {
    let nom: Vec<u16> = finale.as_os_str().encode_wide().collect();
    let debut = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let taille = size_of::<FILE_RENAME_INFO>() + nom.len() * 2;
    // Aligné comme la structure, qui contient une poignée.
    let mut t = vec![0_u64; taille.div_ceil(8)];
    // SAFETY: le tampon est aligné et assez grand pour la structure suivie du nom. Poignée ouverte
    // avec le droit d'effacer.
    unsafe {
        let i: *mut FILE_RENAME_INFO = t.as_mut_ptr().cast();
        (*i).Anonymous.ReplaceIfExists = u8::from(remplace);
        (*i).FileNameLength = (nom.len() * 2) as u32;
        let ou = t.as_mut_ptr().cast::<u8>().add(debut).cast::<u16>();
        std::ptr::copy_nonoverlapping(nom.as_ptr(), ou, nom.len());
        SetFileInformationByHandle(poignee(f), FileRenameInfo, t.as_ptr().cast(), taille as u32)
    }
    .map_err(dit)
}

/// Déplace un élément sur son volume, tout ou rien.
pub(crate) fn renomme(source: &Path, finale: &Path, remplace: bool) -> io::Result<()> {
    nomme(&element(source, DELETE.0)?, finale, remplace)
}

unsafe extern "system" fn suit(
    m: *const COPYFILE2_MESSAGE,
    contexte: *const c_void,
) -> COPYFILE2_MESSAGE_ACTION {
    // SAFETY: Windows passe un message vivant, et le contexte donné à `CopyFile2`, qui vit plus
    // longtemps que la copie. `Controle` se partage entre fils.
    let (m, c) = unsafe { (&*m, &*contexte.cast::<Controle>()) };
    if m.Type == COPYFILE2_CALLBACK_CHUNK_FINISHED {
        // SAFETY: ce type de message porte cette variante.
        c.ajoute(unsafe { m.Info.ChunkFinished.uliChunkSize });
    }
    if c.continue_() {
        COPYFILE2_PROGRESS_CONTINUE
    } else {
        COPYFILE2_PROGRESS_CANCEL
    }
}

/// Copie un fichier par un voisin temporaire. S'il faut déplacer, relit la copie, la range, puis
/// seulement efface la source.
pub(crate) fn fichier(
    source: &Path,
    temporaire: &Path,
    finale: &Path,
    remplace: bool,
    deplace: bool,
    controle: &Controle,
) -> io::Result<()> {
    let r = transporte(source, temporaire, finale, remplace, deplace, controle);
    if r.is_err() {
        // Déjà rangé, il ne porte plus ce nom.
        let _ = efface_temporaire(temporaire);
    }
    r
}

fn transporte(
    source: &Path,
    temporaire: &Path,
    finale: &Path,
    remplace: bool,
    deplace: bool,
    controle: &Controle,
) -> io::Result<()> {
    let avant = fs::metadata(source)?;
    let p = COPYFILE2_EXTENDED_PARAMETERS {
        dwSize: size_of::<COPYFILE2_EXTENDED_PARAMETERS>() as u32,
        dwCopyFlags: COPY_FILE_FAIL_IF_EXISTS,
        pfCancel: std::ptr::null_mut(),
        pProgressRoutine: Some(suit),
        pvCallbackContext: std::ptr::from_ref(controle).cast_mut().cast(),
    };
    let (s, t) = (large(source), large(temporaire));
    // SAFETY: chaînes terminées par zéro, paramètres et contexte vivants pendant l'appel.
    unsafe { CopyFile2(PCWSTR(s.as_ptr()), PCWSTR(t.as_ptr()), Some(&p)) }.map_err(dit)?;

    {
        // La lecture seule empêcherait d'ouvrir la copie pour l'inscrire sur le disque.
        let f = element(temporaire, FILE_WRITE_ATTRIBUTES.0)?;
        rend_modifiable(&f)?;
    }
    let acces = FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0 | DELETE.0 | WRITE_DAC.0;
    let copie = ouvre(temporaire, acces, TOUT, 0)?;
    {
        let s = element(source, READ_CONTROL.0)?;
        // FAT n'a pas de droits.
        let _ = droits(&s, &copie);
    }
    marque(&copie, dates(&habit(&avant)))?;
    copie.sync_all()?;

    // Pour déplacer : plus personne n'écrit dans la source, de la relecture à l'effacement.
    let tenue = if deplace {
        let partage = FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0;
        let f = ouvre(source, FILE_GENERIC_READ.0 | DELETE.0, partage, 0)?;
        if !pareils(source, &f, temporaire)? {
            return Err(io::Error::other("La copie diffère de l'original"));
        }
        Some(f)
    } else {
        let apres = fs::metadata(source)?;
        if (apres.last_write_time(), apres.file_size())
            != (avant.last_write_time(), avant.file_size())
        {
            return Err(io::Error::other("Le fichier a changé pendant la copie"));
        }
        None
    };
    nomme(&copie, finale, remplace)?;
    if let Some(f) = tenue {
        copie.sync_all()?;
        efface(&f)?;
    }
    Ok(())
}

/// Nom et taille de chaque flux d'un fichier.
fn flux(p: &Path) -> io::Result<Vec<(OsString, i64)>> {
    let mut v = Vec::new();
    let mut d = WIN32_FIND_STREAM_DATA::default();
    let l = large(p);
    // SAFETY: chaîne terminée par zéro, sortie locale de la taille attendue, recherche fermée.
    unsafe {
        let r = FindFirstStreamW(
            PCWSTR(l.as_ptr()),
            FindStreamInfoStandard,
            (&raw mut d).cast(),
            None,
        );
        let h = match r {
            Ok(h) => h,
            Err(e) if e.code() == ERROR_HANDLE_EOF.to_hresult() => return Ok(v),
            // Ce volume n'a pas de flux nommés.
            Err(_) => {
                return Ok(vec![("::$DATA".into(), fs::metadata(p)?.len() as i64)]);
            }
        };
        let fin = loop {
            let nom = d.cStreamName.split(|c| *c == 0).next().unwrap_or_default();
            v.push((OsString::from_wide(nom), d.StreamSize));
            if let Err(e) = FindNextStreamW(h, (&raw mut d).cast()) {
                break e;
            }
        };
        let _ = FindClose(h);
        if fin.code() != ERROR_HANDLE_EOF.to_hresult() {
            return Err(dit(fin));
        }
    }
    v.sort();
    Ok(v)
}

/// Lit jusqu'à remplir `t`, ou jusqu'à la fin.
fn remplit(f: &mut impl Read, t: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while let Some(reste) = t.get_mut(n..).filter(|r| !r.is_empty()) {
        match f.read(reste) {
            Ok(0) => break,
            Ok(k) => {
                n += k;
                // Sans le cache, une lecture ne peut pas reprendre au milieu d'un secteur.
                if n % PAGE != 0 {
                    break;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

/// Compare la copie à l'original, flux par flux, en relisant la copie sur le disque.
fn pareils(source: &Path, tenue: &File, copie: &Path) -> io::Result<bool> {
    let (a, b) = (flux(source)?, flux(copie)?);
    if a != b {
        return Ok(false);
    }
    let mut un = vec![0_u8; BLOC];
    let mut deux = vec![0_u8; BLOC + PAGE];
    let decalage = deux.as_ptr().align_offset(PAGE);
    let Some(deux) = deux.get_mut(decalage..decalage + BLOC) else {
        return Err(io::ErrorKind::OutOfMemory.into());
    };
    for (nom, _) in a {
        let avec = |p: &Path| {
            let mut n = p.as_os_str().to_owned();
            n.push(&nom);
            PathBuf::from(n)
        };
        let principal = nom == "::$DATA";
        let mut x = if principal {
            tenue.try_clone()?
        } else {
            File::open(avec(source))?
        };
        let direct = ouvre(
            &avec(copie),
            FILE_GENERIC_READ.0,
            TOUT,
            FILE_FLAG_NO_BUFFERING.0,
        );
        let mut y = match direct {
            Ok(f) => f,
            Err(_) => ouvre(&avec(copie), FILE_GENERIC_READ.0, TOUT, 0)?,
        };
        loop {
            let (n, m) = (remplit(&mut x, &mut un)?, remplit(&mut y, deux)?);
            if un.get(..n) != deux.get(..m) {
                return Ok(false);
            }
            if n < BLOC {
                break;
            }
        }
    }
    Ok(true)
}

/// Le fichier final est déjà la copie de cette source : même taille, même date.
pub(crate) fn deja_la(source: &Metadata, finale: &Path) -> bool {
    fs::symlink_metadata(finale).is_ok_and(|f| {
        f.is_file()
            && f.file_size() == source.file_size()
            // FAT arrondit à deux secondes.
            && f.last_write_time().abs_diff(source.last_write_time()) <= 20_000_000
    })
}

/// Fin d'un déplacement coupé entre le rangement et l'effacement. Ne fait rien si la copie diffère.
pub(crate) fn acheve(source: &Path, finale: &Path) -> io::Result<bool> {
    let partage = FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0;
    let f = ouvre(source, FILE_GENERIC_READ.0 | DELETE.0, partage, 0)?;
    if !pareils(source, &f, finale)? {
        return Ok(false);
    }
    match ouvre(finale, FILE_GENERIC_WRITE.0, TOUT, 0) {
        Ok(f) => f.sync_all()?,
        // En lecture seule : son contenu est déjà inscrit, reste son nom.
        Err(_) => fixe_le_dossier(finale.parent().unwrap_or(finale))?,
    }
    efface(&f)?;
    Ok(true)
}

fn analyse(f: &File) -> io::Result<Vec<u8>> {
    let mut t = vec![0_u8; ANALYSE];
    let mut n = 0;
    // SAFETY: poignée ouverte sur le lien lui-même, tampon de la taille annoncée.
    unsafe {
        DeviceIoControl(
            poignee(f),
            FSCTL_GET_REPARSE_POINT,
            None,
            0,
            Some(t.as_mut_ptr().cast()),
            ANALYSE as u32,
            Some(&mut n),
            None,
        )
    }
    .map_err(dit)?;
    t.truncate(n as usize);
    Ok(t)
}

/// Recopie un lien sans le suivre.
pub(crate) fn lien(
    source: &Path,
    temporaire: &Path,
    finale: &Path,
    remplace: bool,
    deplace: bool,
) -> io::Result<()> {
    let r = (|| {
        let s = element(
            source,
            FILE_READ_ATTRIBUTES.0 | if deplace { DELETE.0 } else { 0 },
        )?;
        let m = s.metadata()?;
        let points = analyse(&s)?;
        if m.file_attributes() & 0x10 != 0 {
            fs::create_dir(temporaire)?;
        } else {
            File::create_new(temporaire)?;
        }
        let f = element(temporaire, FILE_GENERIC_WRITE.0 | DELETE.0)?;
        // SAFETY: poignée ouverte en écriture, tampon lu tel quel sur le lien d'origine.
        unsafe {
            DeviceIoControl(
                poignee(&f),
                FSCTL_SET_REPARSE_POINT,
                Some(points.as_ptr().cast()),
                points.len() as u32,
                None,
                0,
                None,
                None,
            )
        }
        .map_err(dit)?;
        marque(&f, dates(&habit(&m)))?;
        f.sync_all()?;
        nomme(&f, finale, remplace)?;
        if deplace {
            f.sync_all()?;
            efface(&s)?;
        }
        Ok(())
    })();
    if r.is_err() {
        let _ = efface_temporaire(temporaire);
    }
    r
}
