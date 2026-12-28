//! the colors of the windows of Atlas (the control center and the clips library)

use atlas_runtime::theme::{self, Mode, Theme};
use gpui::{App, Hsla, rgb};

#[derive(Clone, Copy, Debug)]
pub struct Colors {
    pub dark: bool,
    pub bg: u32,
    pub nav: u32,
    pub surface: u32,
    pub line: u32,
    pub text: u32,
    pub muted: u32,
    /// the accent adjusted so it reads as text on a card
    pub accent: u32,
    /// the accent as chosen (for fills and the preview)
    pub raw: u32,
    pub selected: u32,
    pub selected_text: u32,
}

pub fn colors(look: &Theme, system_dark: bool, system_accent: u32) -> Colors {
    let dark = match look.mode {
        Mode::System => system_dark,
        Mode::Light => false,
        Mode::Dark | Mode::Black => true,
    };
    let (bg, nav, surface, line, text, muted) = match (look.mode, dark) {
        (Mode::Black, _) => (0x000000, 0x000000, 0x0f1012, 0x2a2c31, 0xf4f5f6, 0xb2b7c1),
        (_, true) => (0x14161a, 0x101215, 0x1d2026, 0x343944, 0xf4f5f6, 0xb2b7c1),
        (_, false) => (0xf3f4f7, 0xe8ebf0, 0xffffff, 0xd5d9e2, 0x171a20, 0x505866),
    };
    let raw = look.accent.unwrap_or(system_accent);
    let selected = theme::mix(nav, raw, 0.18);
    Colors {
        dark,
        bg,
        nav,
        surface,
        line,
        text,
        muted,
        accent: theme::readable(raw, surface),
        raw,
        selected,
        selected_text: theme::readable(raw, selected),
    }
}

/// the controls of rf_ui (the text field) read their colors from a global and abort without it
pub fn widgets(c: &Colors, cx: &mut App) {
    let color = |value: u32| Hsla::from(rgb(value));
    let next = rf_ui::Theme {
        dark: c.dark,
        material: rf_ui::look::Material::Solid,
        card: color(c.surface),
        text: color(c.text),
        text_secondary: color(c.muted),
        border: color(c.line),
        accent: color(c.accent),
        font_family: rf_ui::theme::system_font(cx),
        animations: || true,
    };
    if !cx.try_global::<rf_ui::Theme>().is_some_and(|old| old.same_appearance(&next)) {
        cx.set_global(next);
    }
}
