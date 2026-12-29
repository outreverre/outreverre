//! Les onglets ouverts, retenus dans un fichier texte pour la prochaine fois.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{Sender, channel},
};

use outreverre_core::{Cle, Propriete, Sens, Tri};
use outreverre_shell::Lieu;

use crate::onglet::{Affichage, Souvenir};

/// Au-delà, le fichier est sans doute abîmé.
const PLUS: usize = 200;

const PROPRIETES: [(char, Propriete); 9] = [
    ('p', Propriete::PriseLe),
    ('d', Propriete::Dimensions),
    ('a', Propriete::Artiste),
    ('b', Propriete::Album),
    ('u', Propriete::Duree),
    ('h', Propriete::Hauteur),
    ('i', Propriete::Titre),
    ('e', Propriete::Auteur),
    ('g', Propriete::Pages),
];

/// `%LOCALAPPDATA%\Outreverre\onglets.txt`
pub(crate) fn fichier() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(Path::new(&base).join("Outreverre").join("onglets.txt"))
}

fn ecrit(onglets: &[Souvenir], courant: usize) -> String {
    let ligne = |(i, s): (usize, &Souvenir)| {
        let chemin = chemin(&s.lieu);
        let cle = match s.tri.cle {
            Cle::Nom => 'n',
            Cle::Modifie => 'm',
            Cle::Type => 't',
            Cle::Taille => 'o',
            Cle::Propriete(p) => PROPRIETES.iter().find(|x| x.1 == p).map_or('n', |x| x.0),
        };
        let sens = if s.tri.sens == Sens::Croissant {
            '+'
        } else {
            '-'
        };
        let vue = match s.affichage {
            Affichage::Details => 'd',
            Affichage::Liste => 'l',
            Affichage::Icones => 'i',
            Affichage::Vignettes => 'v',
        };
        let ici = if i == courant { '*' } else { ' ' };
        // Une tabulation est interdite dans un nom Windows.
        let groupe = if s.groupe { "g" } else { "" };
        format!("{ici}{cle}{sens}{vue}{groupe}\t{chemin}\n")
    };
    onglets.iter().enumerate().map(ligne).collect()
}

/// Le chemin de départ, puis le nom et l'adresse de chaque lieu du Shell traversé.
fn chemin(l: &Lieu) -> String {
    match l {
        Lieu::Virtuel(v) => format!("{}\t{}\t{}", chemin(&v.parent), v.nom, v.adresse),
        _ => l.adresse(),
    }
}

fn lieu(chemin: &str) -> Lieu {
    let mut m = chemin.split('\t');
    let mut l = match m.next() {
        None | Some("") => Lieu::CePc,
        Some(p) => Lieu::Dossier(p.into()),
    };
    while let (Some(nom), Some(adresse)) = (m.next(), m.next()) {
        l = Lieu::virtuel(l, nom, adresse);
    }
    l
}

/// Lit ce qui est lisible. Une ligne fausse est sautée, jamais devinée.
fn comprend(texte: &str) -> (Vec<Souvenir>, usize) {
    let mut courant = 0;
    let mut v = Vec::new();
    for ligne in texte.lines().take(PLUS) {
        let Some((marques, chemin)) = ligne.split_once('\t') else {
            continue;
        };
        let m: Vec<char> = marques.chars().collect();
        let &[ici, cle, sens, vue, ref reste @ ..] = m.as_slice() else {
            continue;
        };
        if ici == '*' {
            courant = v.len();
        }
        v.push(Souvenir {
            lieu: lieu(chemin),
            tri: Tri {
                cle: match cle {
                    'm' => Cle::Modifie,
                    't' => Cle::Type,
                    'o' => Cle::Taille,
                    c => PROPRIETES
                        .iter()
                        .find(|x| x.0 == c)
                        .map_or(Cle::Nom, |x| Cle::Propriete(x.1)),
                },
                sens: if sens == '-' {
                    Sens::Decroissant
                } else {
                    Sens::Croissant
                },
            },
            affichage: match vue {
                'l' => Affichage::Liste,
                'i' => Affichage::Icones,
                'v' => Affichage::Vignettes,
                _ => Affichage::Details,
            },
            groupe: reste.contains(&'g'),
        });
    }
    (v, courant)
}

pub(crate) fn lit(fichier: &Path) -> (Vec<Souvenir>, usize) {
    fs::read_to_string(fichier)
        .map(|t| comprend(&t))
        .unwrap_or_default()
}

/// Écrit sur un fil à part, dans l'ordre, en sautant les états déjà dépassés.
#[derive(Debug, Clone)]
pub(crate) struct Memoire(Sender<(Vec<Souvenir>, usize)>);

impl Memoire {
    pub(crate) fn new(fichier: PathBuf) -> Self {
        let (envoi, reception) = channel::<(Vec<Souvenir>, usize)>();
        std::thread::spawn(move || {
            if let Some(d) = fichier.parent() {
                let _ = fs::create_dir_all(d);
            }
            let voisin = fichier.with_extension("tmp");
            while let Ok(mut dernier) = reception.recv() {
                while let Ok(plus_recent) = reception.try_recv() {
                    dernier = plus_recent;
                }
                // Voisin puis renommage : une coupure laisse l'ancien fichier entier.
                if fs::write(&voisin, ecrit(&dernier.0, dernier.1)).is_ok() {
                    let _ = fs::rename(&voisin, &fichier);
                }
            }
        });
        Self(envoi)
    }

    pub(crate) fn note(&self, onglets: Vec<Souvenir>, courant: usize) {
        let _ = self.0.send((onglets, courant));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cinquante_onglets_aller_et_retour() {
        let onglets: Vec<_> = (0..50)
            .map(|i| Souvenir {
                lieu: if i == 7 {
                    Lieu::CePc
                } else if i == 8 {
                    let zip = Lieu::virtuel(Lieu::Dossier("C:\\a".into()), "b.zip", "C:\\a\\b.zip");
                    Lieu::virtuel(zip, "été", "C:\\a\\b.zip\\été")
                } else if i == 9 {
                    Lieu::reseau()
                } else {
                    Lieu::Dossier(format!("C:\\été {i}").into())
                },
                tri: Tri {
                    cle: match PROPRIETES.get(i) {
                        Some(p) => Cle::Propriete(p.1),
                        None if i % 2 == 0 => Cle::Taille,
                        None => Cle::Type,
                    },
                    sens: if i % 3 == 0 {
                        Sens::Decroissant
                    } else {
                        Sens::Croissant
                    },
                },
                affichage: if i % 5 == 0 {
                    Affichage::Icones
                } else if i % 7 == 0 {
                    Affichage::Vignettes
                } else {
                    Affichage::Liste
                },
                groupe: i % 4 == 0,
            })
            .collect();
        assert_eq!(comprend(&ecrit(&onglets, 31)), (onglets, 31));
    }

    #[test]
    fn un_fichier_abime_ne_bloque_rien() {
        let (v, courant) = comprend("n'importe quoi\n*n+d\tC:\\a\n\t\n*\n n+\tC:\\b\n");
        assert_eq!(v, [Souvenir::simple(Lieu::Dossier("C:\\a".into()))]);
        assert_eq!(courant, 0);
    }
}
