//! Le matériau : bord convexe d'une vitre, qui réfracte ce qui se trouve derrière.
//!
//! Même optique que `vitre.hlsl` d'`outreverre-vitre`, calculée sur le processeur : seul le bord
//! dévie la lumière, le centre est plan.

/// Largeur du bord, en pixels à 100 %.
const BORD: f32 = 26.0;
/// Distance entre la vitre et l'image, sans compter l'épaisseur du bord.
const RECUL: f32 = 44.0;
/// Indices du rouge, du vert et du bleu.
const INDICES: [f32; 3] = [1.465, 1.5, 1.545];
/// Rayon des coins d'une fenêtre de Windows 11, pour le liseré.
const COIN: f32 = 8.0;
/// Fils au plus : au-delà, les lancer coûte plus que le calcul.
const FILS: usize = 4;
/// Lumière perdue au ras du bord : sans elle, une vitre sur un fond blanc ne se verrait pas.
const OMBRE: f32 = 0.16;
/// Entrées du profil par pixel d'écran.
const FINESSE: f32 = 4.0;

/// Une image BGRA de l'écran entier.
#[derive(Debug, Clone, Copy)]
pub struct Image<'a> {
    pub largeur: usize,
    pub hauteur: usize,
    pub pixels: &'a [[u8; 4]],
}

/// Une fenêtre sur son écran, en pixels d'écran.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vitre {
    pub x: i32,
    pub y: i32,
    pub largeur: usize,
    pub hauteur: usize,
    /// 1,25 à 125 %.
    pub echelle: f32,
    /// Largeur de l'écran.
    pub ecran: usize,
}

/// Un morceau du bord, à poser à cet endroit de la fenêtre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bande {
    pub x: usize,
    pub y: usize,
    pub largeur: usize,
    pub hauteur: usize,
    pub pixels: Vec<u8>,
}

/// Ce que devient la lumière à une distance du bord.
#[derive(Debug, Clone, Copy, Default)]
struct Rayon {
    /// Déviation vers l'intérieur, par canal : rouge, vert, bleu.
    devie: [f32; 3],
    /// Part de l'image floue.
    flou: f32,
    lueur: f32,
}

fn lisse(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Le profil du bord ne dépend que de la distance : il se calcule une fois.
fn profil(bord: f32, echelle: f32) -> Vec<Rayon> {
    (0..=(bord * FINESSE).ceil() as usize)
        .map(|i| {
            let t = (i as f32 / FINESSE / bord).min(1.0);
            let u = 1.0 - t;
            let q = (1.0 - u.powi(3)).max(0.01);
            let pente = (u.powi(2) / q.powf(2.0 / 3.0)).min(3.0);
            let chemin = q.cbrt() * bord + RECUL * echelle;
            let incident = pente.atan();
            Rayon {
                devie: INDICES.map(|n| {
                    let refracte = (incident.sin() / n).asin();
                    (incident - refracte).tan() * chemin
                }),
                flou: lisse(0.2, 1.0, t),
                lueur: u * u,
            }
        })
        .collect()
}

/// Distance au bord d'un rectangle arrondi, négative dedans, et direction qui en sort.
fn bord(p: [f32; 2], taille: [f32; 2], rayon: f32) -> (f32, [f32; 2]) {
    let [(qx, sx), (qy, sy)] = [(p[0], taille[0]), (p[1], taille[1])].map(|(p, t)| {
        let c = p - t / 2.0;
        (c.abs() - t / 2.0 + rayon, c.signum())
    });
    if qx > 0.0 && qy > 0.0 {
        let l = qx.hypot(qy).max(1e-4);
        (l - rayon, [sx * qx / l, sy * qy / l])
    } else if qx > qy {
        (qx - rayon, [sx, 0.0])
    } else {
        (qy - rayon, [0.0, sy])
    }
}

/// Une coordonnée dans l'image : le point avant elle, et la part du suivant sur 256.
#[derive(Debug, Clone, Copy, Default)]
struct Axe {
    rang: usize,
    part: u32,
}

impl Axe {
    /// Le bord de l'écran se prolonge.
    fn new(c: f32, n: usize) -> Self {
        let c = ((c - 0.5) * 256.0).max(0.0) as usize;
        let c = c.min(n.saturating_sub(1) * 256);
        Self {
            rang: c >> 8,
            part: (c & 255) as u32,
        }
    }
}

impl Image<'_> {
    /// Couleur entre quatre points, deux canaux à la fois : c'est le calcul qui domine.
    fn point(&self, x: Axe, y: Axe) -> [u8; 4] {
        let ici = y.rang * self.largeur + x.rang;
        // Un poids nul ne lit jamais hors de l'image : le dernier point se répète.
        let droite = usize::from(x.part > 0);
        let bas = if y.part > 0 { self.largeur } else { 0 };
        let d = (x.part * y.part) >> 8;
        let poids = [256 + d - x.part - y.part, x.part - d, y.part - d, d];
        let (mut rb, mut va) = (0x80_0080, 0x80_0080);
        for (n, p) in [ici, ici + droite, ici + bas, ici + bas + droite]
            .into_iter()
            .zip(poids)
        {
            let c = u32::from_le_bytes(self.pixels.get(n).copied().unwrap_or_default());
            rb += (c & 0xff_00ff) * p;
            va += ((c >> 8) & 0xff_00ff) * p;
        }
        (((rb >> 8) & 0xff_00ff) | (va & 0xff00_ff00)).to_le_bytes()
    }
}

/// Ce qu'il faut pour un point : son rayon, et la lumière qui s'y ajoute.
#[derive(Debug, Clone, Copy)]
struct Trait {
    rayon: Rayon,
    /// Sort de la vitre.
    sens: [f32; 2],
    /// Halo ajouté, sur 255, et part du trait net, sur 256. Les deux prennent la couleur du fond.
    halo: i32,
    lisere: i32,
    /// Clarté gardée, sur 256.
    garde: i32,
}

struct Scene<'a> {
    net: &'a Image<'a>,
    flou: &'a Image<'a>,
    v: Vitre,
    bord: f32,
    profil: Vec<Rayon>,
    /// Points d'image par pixel d'écran.
    reduction: f32,
}

impl Scene<'_> {
    fn trait_en(&self, i: usize, j: usize) -> Trait {
        let p = [i as f32 + 0.5, j as f32 + 0.5];
        let taille = [self.v.largeur as f32, self.v.hauteur as f32];
        let (d, sens) = bord(p, taille, self.bord);
        let rang = ((-d).max(0.0) * FINESSE) as usize;
        let rayon = self.profil.get(rang).copied().unwrap_or(Rayon {
            flou: 1.0,
            ..Rayon::default()
        });
        // Lumière fixe en haut à gauche, et son rappel en bas à droite : un trait net, puis un halo.
        let (d, n) = bord(p, taille, COIN * self.v.echelle);
        let face = (n[0] * -0.55 - n[1]) / 1.141;
        let d = -d / self.v.echelle;
        let eclaire = 0.3 + 0.7 * face * face;
        let halo = 0.2 * (-d.max(0.0) / 2.5).exp() * eclaire
            + rayon.lueur
                * if face > 0.0 {
                    0.06 * face
                } else {
                    -0.04 * face
                };
        Trait {
            rayon,
            sens,
            halo: (halo * 255.0) as i32,
            lisere: (lisse(1.6, 0.2, d) * eclaire * 0.85 * 256.0) as i32,
            garde: 256 - (rayon.lueur * OMBRE * 256.0) as i32,
        }
    }

    /// Où viser, par canal, sur un axe : 0 pour l'horizontale.
    fn vise(&self, t: &Trait, axe: usize, c: usize) -> [Axe; 3] {
        let (debut, n) = if axe == 0 {
            (self.v.x, self.net.largeur)
        } else {
            (self.v.y, self.net.hauteur)
        };
        let sens = t.sens.get(axe).copied().unwrap_or_default();
        t.rayon.devie.map(|d| {
            Axe::new(
                (debut as f32 + c as f32 + 0.5 - sens * d) * self.reduction,
                n,
            )
        })
    }

    fn couleur(&self, t: &Trait, x: &[Axe; 3], y: &[Axe; 3]) -> [u8; 4] {
        let ([x0, x1, x2], [y0, y1, y2]) = (*x, *y);
        let flou = (t.rayon.flou * 256.0) as i32;
        let mut c = [0; 4];
        if flou < 256 {
            c = self.net.point(x1, y1);
            // Plus loin, les trois couleurs tombent au même point.
            if flou == 0 {
                c[2] = self.net.point(x0, y0)[2];
                c[0] = self.net.point(x2, y2)[0];
            }
        }
        let f = if flou > 0 { self.flou.point(x1, y1) } else { c };
        let melange = |c: u8, f: u8| {
            let (c, f) = (i32::from(c), i32::from(f));
            c + (((f - c) * flou) >> 8)
        };
        let c = [
            melange(c[0], f[0]),
            melange(c[1], f[1]),
            melange(c[2], f[2]),
        ];
        // La couleur qui arrive au bord, à pleine clarté, et un tiers de blanc.
        let haut = c[0].max(c[1]).max(c[2]).max(64);
        let [b, v, r] = c.map(|c| {
            let vif = if t.halo > 0 || t.lisere > 0 {
                c * 166 / haut + 89
            } else {
                0
            };
            let c = ((c * t.garde) >> 8) + ((vif * t.halo) >> 8);
            (c + (((vif - c) * t.lisere) >> 8)).clamp(0, 255) as u8
        });
        [b, v, r, 255]
    }

    /// Peint une ligne. Hors des coins, le rayon ne change que dans un sens : `colonnes` sert aux
    /// côtés, `commun` au haut et au bas.
    fn ligne(&self, b: (usize, usize), colonnes: &[(Trait, [Axe; 3])], sortie: &mut [[u8; 4]]) {
        let (x, j) = b;
        let cote = self.bord.ceil() as usize;
        let droit = cote..self.v.largeur - cote;
        let milieu = (cote..self.v.hauteur - cote).contains(&j);
        let commun = self.trait_en(self.v.largeur / 2, j);
        let y_commun = self.vise(&commun, 1, j);
        for ((i, p), (t, vx)) in (x..).zip(sortie).zip(colonnes) {
            *p = if milieu || droit.contains(&i) {
                let t = if milieu { t } else { &commun };
                self.couleur(t, vx, &y_commun)
            } else {
                let t = self.trait_en(i, j);
                self.couleur(&t, &self.vise(&t, 0, i), &self.vise(&t, 1, j))
            };
        }
    }
}

/// Les quatre bords d'une fenêtre : haut, bas, gauche, droite. `net` et `flou` couvrent l'écran, à
/// la même taille. Rien si la fenêtre est trop petite.
#[must_use]
pub fn bords(net: &Image<'_>, flou: &Image<'_>, v: &Vitre) -> Vec<Bande> {
    let bord = (BORD * v.echelle).min(0.42 * v.largeur.min(v.hauteur) as f32);
    let b = bord.ceil() as usize;
    let (l, h) = (v.largeur, v.hauteur);
    if b == 0 || v.ecran == 0 || net.largeur == 0 || 2 * b >= l.min(h) {
        return Vec::new();
    }
    let scene = Scene {
        net,
        flou,
        v: *v,
        bord,
        profil: profil(bord, v.echelle),
        reduction: net.largeur as f32 / v.ecran as f32,
    };
    // Au milieu de la hauteur, le rayon de chaque colonne est celui des côtés. Entre les côtés il
    // est droit, donc bon aussi pour le haut et le bas.
    let colonnes: Vec<_> = (0..l)
        .map(|i| {
            let t = scene.trait_en(i, h / 2);
            (t, scene.vise(&t, 0, i))
        })
        .collect();
    let mut bandes: Vec<_> = [
        (0, 0, l, b),
        (0, h - b, l, b),
        (0, b, b, h - 2 * b),
        (l - b, b, b, h - 2 * b),
    ]
    .into_iter()
    .map(|(x, y, largeur, hauteur)| Bande {
        x,
        y,
        largeur,
        hauteur,
        pixels: vec![0; largeur * hauteur * 4],
    })
    .collect();
    // Des lots d'aire proche : les quatre bandes n'ont pas la même.
    let coeurs = std::thread::available_parallelism().map_or(1, |n| n.get().min(FILS));
    let aire: usize = bandes.iter().map(|b| b.largeur * b.hauteur).sum();
    std::thread::scope(|s| {
        for b in &mut bandes {
            let (x, y, largeur) = (b.x, b.y, b.largeur);
            let lignes = aire.div_ceil(coeurs).div_ceil(largeur);
            let colonnes = colonnes.get(x..).unwrap_or_default();
            for (n, lot) in b.pixels.chunks_mut(lignes * largeur * 4).enumerate() {
                let scene = &scene;
                s.spawn(move || {
                    let lignes_du_lot = lot.as_chunks_mut::<4>().0.chunks_mut(largeur);
                    for (j, sortie) in (y + n * lignes..).zip(lignes_du_lot) {
                        scene.ligne((x, j), colonnes, sortie);
                    }
                });
            }
        }
    });
    bandes
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_1_SQRT_2;

    const L: usize = 400;
    const H: usize = 300;

    fn vitre() -> Vitre {
        Vitre {
            x: 100,
            y: 80,
            largeur: 500,
            hauteur: 400,
            echelle: 1.0,
            ecran: L * 2,
        }
    }

    fn rend(f: impl Fn(usize, usize) -> [u8; 4]) -> Vec<Bande> {
        let p: Vec<_> = (0..L * H).map(|i| f(i % L, i / L)).collect();
        let i = Image {
            largeur: L,
            hauteur: H,
            pixels: &p,
        };
        bords(&i, &i, &vitre())
    }

    #[test]
    fn les_bandes_font_le_tour() {
        let v = rend(|_, _| [90, 90, 90, 255]);
        let aire: usize = v.iter().map(|b| b.largeur * b.hauteur).sum();
        assert_eq!(aire, 500 * 400 - (500 - 52) * (400 - 52));
        assert!(
            v.iter()
                .all(|b| b.pixels.len() == b.largeur * b.hauteur * 4)
        );
        // Une image unie le reste, liseré mis à part.
        let haut = v.first().unwrap();
        assert!(
            haut.pixels
                .as_chunks::<4>()
                .0
                .iter()
                .skip(500 * 4)
                .take(400)
                .all(|p| p[1] >= 90)
        );
    }

    /// Le bord dévie, l'intérieur se raccorde au centre sans marche.
    #[test]
    fn devie_au_bord_et_se_raccorde() {
        let v = rend(|x, _| [0, (x / 2) as u8, 0, 255]);
        let gauche = v.get(2).unwrap();
        let ligne = gauche.largeur * 150;
        let vert = |x: usize| i32::from(gauche.pixels[(ligne + x) * 4 + 1]);
        // Sans déviation : (100 + x) / 4.
        assert!(vert(4) > 26 + 4, "{}", vert(4));
        assert!((vert(25) - 31).abs() <= 1, "{}", vert(25));
    }

    #[test]
    fn profil_decroissant() {
        let p = profil(26.0, 1.0);
        assert!(p.first().unwrap().devie[1] > 20.0);
        assert!(p.last().unwrap().devie[1] < 0.01);
        assert!((FRAC_1_SQRT_2 - bord([1.0, 1.0], [100.0, 100.0], 20.0).1[0].abs()).abs() < 1e-3);
    }

    #[test]
    #[ignore = "mesure, à lancer en version optimisée"]
    fn duree() {
        let p = vec![[90, 90, 90, 255]; 1280 * 720];
        let i = Image {
            largeur: 1280,
            hauteur: 720,
            pixels: &p,
        };
        let v = Vitre {
            largeur: 1600,
            hauteur: 1000,
            echelle: 1.25,
            ecran: 2560,
            ..vitre()
        };
        let mut t: Vec<_> = (0..200)
            .map(|_| {
                let d = std::time::Instant::now();
                std::hint::black_box(bords(&i, &i, &v));
                d.elapsed()
            })
            .collect();
        t.sort();
        println!("médiane {:?}, pire {:?}", t[100], t[199]);
    }
}
