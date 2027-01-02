//! Champ de texte d'une ligne, pour l'adresse, le filtre et le nom d'un élément.
//!
//! GPUI n'en fournit pas. La forme suit son exemple `input.rs` (Apache-2.0).

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, EventEmitter, FocusHandle, GlobalElementId, InspectorElementId,
    KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, ShapedLine,
    SharedString, Style, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, div, fill,
    point, prelude::*, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Geste {
    Change,
    Valide,
    Annule,
}

pub(crate) struct Saisie {
    pub(crate) focus: FocusHandle,
    texte: String,
    /// Départ et bout mobile de la sélection, en octets sur des frontières de caractères.
    ancre: usize,
    curseur: usize,
    /// Texte en cours de composition par une méthode de saisie.
    compose: Option<Range<usize>>,
    ligne: Option<ShapedLine>,
    place: Option<Bounds<Pixels>>,
    glisse: bool,
}

impl EventEmitter<Geste> for Saisie {}

impl Saisie {
    pub(crate) fn new(cx: &mut Context<'_, Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            texte: String::new(),
            ancre: 0,
            curseur: 0,
            compose: None,
            ligne: None,
            place: None,
            glisse: false,
        }
    }

    pub(crate) fn texte(&self) -> &str {
        &self.texte
    }

    /// Remplace le texte et en sélectionne les `choisis` premiers octets, sur une frontière de
    /// caractère.
    pub(crate) fn remplit(&mut self, texte: String, choisis: usize, cx: &mut Context<'_, Self>) {
        self.ancre = 0;
        self.curseur = choisis;
        self.texte = texte;
        self.compose = None;
        cx.notify();
    }

    fn choisi(&self) -> Range<usize> {
        self.ancre.min(self.curseur)..self.ancre.max(self.curseur)
    }

    fn va(&mut self, ou: usize, etend: bool, cx: &mut Context<'_, Self>) {
        self.curseur = ou;
        if !etend {
            self.ancre = ou;
        }
        cx.notify();
    }

    fn avant(&self, i: usize) -> usize {
        self.texte
            .grapheme_indices(true)
            .rev()
            .find_map(|(j, _)| (j < i).then_some(j))
            .unwrap_or(0)
    }

    fn apres(&self, i: usize) -> usize {
        self.texte
            .grapheme_indices(true)
            .find_map(|(j, _)| (j > i).then_some(j))
            .unwrap_or(self.texte.len())
    }

    fn remplace(&mut self, ou: Range<usize>, par: &str, cx: &mut Context<'_, Self>) {
        // Un champ d'une ligne : un retour collé devient une espace.
        let par = par.replace(['\r', '\n'], " ");
        if self.texte.get(ou.clone()).is_none() {
            return;
        }
        self.texte.replace_range(ou.clone(), &par);
        self.va(ou.start + par.len(), false, cx);
        cx.emit(Geste::Change);
    }

    fn copie(&self, cx: &mut Context<'_, Self>) {
        if let Some(t) = self.texte.get(self.choisi()).filter(|t| !t.is_empty()) {
            cx.write_to_clipboard(ClipboardItem::new_string(t.to_owned()));
        }
    }

    fn touche(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let m = e.keystroke.modifiers;
        if m.alt || self.compose.is_some() {
            return;
        }
        let r = self.choisi();
        match (e.keystroke.key.as_str(), m.control) {
            ("enter", false) => cx.emit(Geste::Valide),
            ("escape", false) => cx.emit(Geste::Annule),
            ("left", _) if !m.shift && !r.is_empty() => self.va(r.start, false, cx),
            ("right", _) if !m.shift && !r.is_empty() => self.va(r.end, false, cx),
            ("left", _) => self.va(self.avant(self.curseur), m.shift, cx),
            ("right", _) => self.va(self.apres(self.curseur), m.shift, cx),
            ("home", _) => self.va(0, m.shift, cx),
            ("end", _) => self.va(self.texte.len(), m.shift, cx),
            ("backspace", _) if r.is_empty() => {
                self.remplace(self.avant(r.start)..r.start, "", cx);
            }
            ("delete", _) if r.is_empty() => self.remplace(r.start..self.apres(r.start), "", cx),
            ("backspace" | "delete", _) => self.remplace(r, "", cx),
            ("a", true) => {
                self.va(0, false, cx);
                self.va(self.texte.len(), true, cx);
            }
            ("c", true) => self.copie(cx),
            ("x", true) => {
                self.copie(cx);
                self.remplace(r, "", cx);
            }
            ("v", true) => {
                if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    self.remplace(r, &t, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn sous(&self, p: Point<Pixels>) -> usize {
        match (&self.place, &self.ligne) {
            (Some(b), Some(l)) => l.closest_index_for_x(p.x - b.left()).min(self.texte.len()),
            _ => 0,
        }
    }

    fn octet(&self, utf16: usize) -> usize {
        let mut n = 0;
        for (i, c) in self.texte.char_indices() {
            if n >= utf16 {
                return i;
            }
            n += c.len_utf16();
        }
        self.texte.len()
    }

    fn unite(&self, octet: usize) -> usize {
        self.texte
            .char_indices()
            .take_while(|(i, _)| *i < octet)
            .map(|(_, c)| c.len_utf16())
            .sum()
    }

    fn octets(&self, r: &Range<usize>) -> Range<usize> {
        self.octet(r.start)..self.octet(r.end)
    }

    fn unites(&self, r: &Range<usize>) -> Range<usize> {
        self.unite(r.start)..self.unite(r.end)
    }
}

impl EntityInputHandler for Saisie {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        exact: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<'_, Self>,
    ) -> Option<String> {
        let r = self.octets(&r);
        *exact = Some(self.unites(&r));
        self.texte.get(r).map(str::to_owned)
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<'_, Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.unites(&self.choisi()),
            reversed: self.curseur < self.ancre,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<'_, Self>) -> Option<Range<usize>> {
        self.compose.as_ref().map(|r| self.unites(r))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.compose = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        texte: &str,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let r = r
            .map(|r| self.octets(&r))
            .or_else(|| self.compose.take())
            .unwrap_or_else(|| self.choisi());
        self.compose = None;
        self.remplace(r, texte, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        texte: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let r = r
            .map(|r| self.octets(&r))
            .or_else(|| self.compose.take())
            .unwrap_or_else(|| self.choisi());
        let debut = r.start;
        self.remplace(r, texte, cx);
        self.compose = (!texte.is_empty()).then_some(debut..self.curseur);
    }

    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        b: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<'_, Self>,
    ) -> Option<Bounds<Pixels>> {
        let l = self.ligne.as_ref()?;
        let r = self.octets(&r);
        Some(Bounds::from_corners(
            point(b.left() + l.x_for_index(r.start), b.top()),
            point(b.left() + l.x_for_index(r.end), b.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<'_, Self>,
    ) -> Option<usize> {
        Some(self.unite(self.sous(p)))
    }
}

impl Render for Saisie {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .w_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::touche))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, window, cx| {
                    window.focus(&s.focus, cx);
                    s.glisse = true;
                    s.va(s.sous(e.position), e.modifiers.shift, cx);
                    cx.stop_propagation();
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button != Some(MouseButton::Left) {
                    s.glisse = false;
                } else if s.glisse {
                    s.va(s.sous(e.position), true, cx);
                }
            }))
            .child(Ligne(cx.entity()))
    }
}

/// Dessine le texte, le curseur et la sélection.
struct Ligne(Entity<Saisie>);

impl Element for Ligne {
    type RequestLayoutState = ();
    type PrepaintState = Option<ShapedLine>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let s = self.0.read(cx);
        let style = window.text_style();
        let trait_ = |r: Range<usize>, compose: bool| TextRun {
            len: r.len(),
            font: style.font(),
            color: style.color,
            background_color: None,
            underline: compose.then(|| UnderlineStyle {
                color: Some(style.color),
                thickness: px(1.0),
                wavy: false,
            }),
            strikethrough: None,
        };
        let n = s.texte.len();
        let c = s.compose.clone().unwrap_or(n..n);
        let morceaux: Vec<_> = [(0..c.start, false), (c.clone(), true), (c.end..n, false)]
            .into_iter()
            .filter(|(r, _)| !r.is_empty())
            .map(|(r, souligne)| trait_(r, souligne))
            .collect();
        let taille = style.font_size.to_pixels(window.rem_size());
        let texte = SharedString::from(s.texte.clone());
        Some(
            window
                .text_system()
                .shape_line(texte, taille, &morceaux, None),
        )
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        b: Bounds<Pixels>,
        (): &mut (),
        ligne: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let s = self.0.read(cx);
        let (focus, choisi, curseur) = (s.focus.clone(), s.choisi(), s.curseur);
        window.handle_input(&focus, ElementInputHandler::new(b, self.0.clone()), cx);
        let Some(ligne) = ligne.take() else { return };
        let x = |i| b.left() + ligne.x_for_index(i);
        if !choisi.is_empty() {
            window.paint_quad(fill(
                Bounds::from_corners(
                    point(x(choisi.start), b.top()),
                    point(x(choisi.end), b.bottom()),
                ),
                theme::choisi(),
            ));
        }
        let _ = ligne.paint(
            b.origin,
            window.line_height(),
            TextAlign::Left,
            None,
            window,
            cx,
        );
        if focus.is_focused(window) {
            window.paint_quad(fill(
                Bounds::new(point(x(curseur), b.top()), size(px(1.5), b.size.height)),
                theme::lumiere(),
            ));
        }
        self.0.update(cx, |s, _| {
            s.ligne = Some(ligne);
            s.place = Some(b);
        });
    }
}
