//! Couleurs de l'ambiance « Nuit caraïbe » et petites formes communes.

use gpui::{
    Background, Div, FontWeight, Rgba, div, linear_color_stop, linear_gradient, prelude::*, px,
    rgb, rgba,
};

pub(crate) const TEXTE: &str = "Segoe UI Variable Text";
pub(crate) const TITRE: &str = "Segoe UI Variable Display";
const GLYPHES: &str = "Segoe Fluent Icons";

pub(crate) fn fond() -> Background {
    linear_gradient(
        155.0,
        linear_color_stop(rgb(0x0f_1d_52), 0.0),
        linear_color_stop(rgb(0x05_07_14), 0.75),
    )
}

/// Voile sous la liste. Celui du verre suit la direction artistique : 34 %.
pub(crate) fn contenu(verre: bool) -> Rgba {
    if verre {
        rgba(0x00_00_00_57)
    } else {
        rgba(0x04_06_12_8c)
    }
}

pub(crate) fn clair() -> Rgba {
    rgb(0xf2_f5_fb)
}

pub(crate) fn doux() -> Rgba {
    rgb(0xa9_b4_d0)
}

pub(crate) fn lumiere() -> Rgba {
    rgb(0x7a_a5_ff)
}

pub(crate) fn alerte() -> Rgba {
    rgb(0xff_9b_80)
}

pub(crate) fn survol() -> Rgba {
    rgba(0xff_ff_ff_12)
}

pub(crate) fn choisi() -> Rgba {
    rgba(0x5b_8c_ff_40)
}

pub(crate) fn glyphe(code: &'static str) -> Div {
    div().font_family(GLYPHES).text_size(px(12.0)).child(code)
}

/// Dossier ambre, avec une feuille qui dépasse.
pub(crate) fn dossier(k: f32) -> Div {
    div()
        .relative()
        .flex_none()
        .w(px(20.0 * k))
        .h(px(17.0 * k))
        .child(
            div()
                .absolute()
                .w(px(10.0 * k))
                .h(px(8.0 * k))
                .rounded(px(2.5 * k))
                .bg(rgb(0xe0_8a_1e)),
        )
        .child(
            div()
                .absolute()
                .top(px(2.0 * k))
                .left(px(2.0 * k))
                .w(px(16.0 * k))
                .h(px(6.0 * k))
                .rounded(px(1.5 * k))
                .bg(rgb(0xff_f4_de)),
        )
        .child(
            div()
                .absolute()
                .top(px(4.0 * k))
                .size_full()
                .h(px(13.0 * k))
                .rounded(px(3.0 * k))
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgb(0xff_d5_84), 0.0),
                    linear_color_stop(rgb(0xf5_a3_36), 1.0),
                )),
        )
}

/// Feuille teintée selon la famille du fichier.
pub(crate) fn feuille(extension: &str, k: f32) -> Div {
    let e = extension.to_ascii_lowercase();
    let teinte = match e.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "bmp" | "svg" | "ico" => 0xf0_6a_8b,
        "mp3" | "flac" | "wav" | "m4a" | "ogg" => 0xb0_7c_ff,
        "mp4" | "mkv" | "mov" | "avi" | "webm" => 0x8a_6b_ff,
        "pdf" => 0xf2_5c_4a,
        "doc" | "docx" | "odt" | "rtf" => 0x4a_80_f5,
        "xls" | "xlsx" | "ods" | "csv" => 0x2f_b3_7a,
        "ppt" | "pptx" | "odp" => 0xf0_7f_3c,
        "zip" | "7z" | "rar" | "gz" | "tar" | "cab" => 0xe8_b0_3e,
        "exe" | "msi" | "dll" | "bat" | "cmd" | "ps1" => 0x5a_67_85,
        _ => 0x9f_b0_d4,
    };
    div()
        .flex_none()
        .w(px(20.0 * k))
        .flex()
        .justify_center()
        .child(
            div()
                .w(px(14.0 * k))
                .h(px(18.0 * k))
                .rounded(px(3.0 * k))
                .bg(rgb(0xee_f2_fb))
                .flex()
                .items_end()
                .child(
                    div()
                        .w_full()
                        .h(px(7.0 * k))
                        .rounded_b(px(3.0 * k))
                        .bg(rgb(teinte)),
                ),
        )
}

pub(crate) fn gras(d: Div) -> Div {
    d.font_weight(FontWeight::SEMIBOLD)
}
