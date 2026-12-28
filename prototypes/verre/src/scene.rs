//! Formes, matières et ambiances, relevées sur les captures de `docs/reference/`.

/// Rectangle en pixels logiques : x, y, largeur, hauteur.
pub(crate) type Rect = [f32; 4];

/// Doit rester identique au `cbuffer Forme` de `verre.hlsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Forme {
    pub(crate) rect: Rect,
    /// Rayon, flou, teinte, 1 si un flou est préparé.
    pub(crate) matiere: [f32; 4],
    pub(crate) zone: Rect,
    /// Rayon et densité de la zone de contenu.
    pub(crate) zone_matiere: [f32; 4],
}

impl Forme {
    pub(crate) fn simple(rect: Rect, rayon: f32, flou: f32, teinte: f32) -> Self {
        Self {
            rect,
            matiere: [rayon, flou, teinte, 0.0],
            zone: [0.0; 4],
            zone_matiere: [0.0; 4],
        }
    }
}

/// Les trois îlots du bas : Démarrer, applications, heure et réglages.
pub(crate) fn ilots(l: f32, h: f32) -> [Forme; 3] {
    let y = h - 84.0;
    [
        Forme::simple([16.0, y, 68.0, 68.0], 22.0, 2.5, 0.10),
        Forme::simple([l / 2.0 - 178.0, y, 356.0, 68.0], 22.0, 2.5, 0.10),
        Forme::simple([l - 152.0, y, 136.0, 68.0], 22.0, 2.5, 0.10),
    ]
}

pub(crate) fn fenetre(l: f32, h: f32) -> Forme {
    let (x, y, lf, hf) = (190.0, 72.0, l - 380.0, h - 240.0);
    Forme {
        zone: [x + 204.0, y + 60.0, lf - 212.0, hf - 68.0],
        zone_matiere: [16.0, 0.34, 0.0, 0.0],
        ..Forme::simple([x, y, lf, hf], 24.0, 7.0, 0.20)
    }
}

pub(crate) fn demarrer(h: f32) -> Forme {
    Forme::simple([16.0, h - 520.0, 600.0, 424.0], 28.0, 12.0, 0.34)
}

pub(crate) fn reglages(l: f32, h: f32) -> Forme {
    Forme::simple([l - 376.0, h - 412.0, 360.0, 316.0], 28.0, 12.0, 0.34)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Ambiance {
    pub(crate) nom: &'static str,
    pub(crate) claire: bool,
    pub(crate) graine: f32,
    /// Profond, corps, lumière, éclat.
    pub(crate) couleurs: [u32; 4],
    pub(crate) texte: u32,
}

// Couleurs relevées dans les captures ; graines ajustées pour retrouver leurs plis
// (écart moyen par canal : 0,9 %, 0,5 % et 1,8 %).
pub(crate) const NUIT: Ambiance = Ambiance {
    nom: "nuit",
    claire: false,
    graine: 1.3,
    couleurs: [0x0005_0816, 0x0014_307e, 0x005b_95ff, 0x00ff_7d5c],
    texte: 0x00ff_ffff,
};
pub(crate) const SOUFRIERE: Ambiance = Ambiance {
    nom: "soufriere",
    claire: false,
    graine: 2.7,
    couleurs: [0x0010_0406, 0x0064_1616, 0x00ff_5f33, 0x00ff_d48f],
    texte: 0x00ff_ffff,
};
pub(crate) const AUBE: Ambiance = Ambiance {
    nom: "aube",
    claire: true,
    graine: 9.2,
    couleurs: [0x00c7_8ea3, 0x00e3_bcb2, 0x00ff_fdf2, 0x00ff_c395],
    texte: 0x002a_1420,
};

pub(crate) fn rvb(c: u32) -> [f32; 3] {
    [16, 8, 0].map(|d| ((c >> d) & 0xff) as f32 / 255.0)
}

fn luminance(c: [f32; 3]) -> f32 {
    let [r, v, b] = c.map(|x| {
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * v + 0.0722 * b
}

/// Rapport de contraste WCAG 2 entre deux couleurs sRGB.
pub(crate) fn contraste(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contraste_noir_sur_blanc() {
        assert!((contraste([0.0; 3], [1.0; 3]) - 21.0).abs() < 0.01);
    }

    #[test]
    fn les_ilots_ne_se_touchent_pas() {
        let [a, b, c] = ilots(1440.0, 900.0).map(|f| f.rect);
        assert!(a[0] + a[2] < b[0] && b[0] + b[2] < c[0]);
    }
}
