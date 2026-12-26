//! the shared look of Atlas (colors of the control center and its Apariencia page)

use std::borrow::Cow;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use atlas_runtime::theme::{self, Material, Mode, Surface, Theme};
use gpui::*;
use rf_ui::FluentBuilder;
use rf_ui::input::{Input, InputState};

use super::AtlasHome;

/// the Heroicons the center draws plus everything rustyfiles already embeds
pub(super) struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        macro_rules! heroicon {
            ($($name:literal),+) => {
                match path {
                    $(concat!("heroicons/", $name, ".svg") => return Ok(Some(Cow::Borrowed(
                        include_bytes!(concat!("../../../../../../branding/heroicons/", $name, ".svg")).as_slice(),
                    )))),+,
                    _ => {}
                }
            };
        }
        heroicon!("home", "folder", "cpu-chip", "squares-2x2", "link", "shield-check", "arrow-path", "wrench-screwdriver", "sparkles", "swatch", "face-smile", "trash", "window", "pencil-square", "wrench");
        rf_ui::IconAssets.load(path)
    }
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        rf_ui::IconAssets.list(path)
    }
}

pub(super) fn icon(name: &'static str, size: f32, color: u32) -> Svg {
    svg().path(name).size(px(size)).flex_shrink_0().text_color(rgb(color))
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Colors {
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

pub(super) fn colors(look: &Theme, system_dark: bool, system_accent: u32) -> Colors {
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
pub(super) fn widgets(c: &Colors, cx: &mut App) {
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

const ACCENTS: [(&str, u32); 12] = [
    ("Azul", 0x3B82F6), ("Índigo", 0x6366F1), ("Violeta", 0x8B5CF6), ("Lila", 0xC084FC), ("Rosa", 0xEC4899), ("Coral", 0xF43F5E),
    ("Naranja", 0xF97316), ("Ámbar", 0xF59E0B), ("Lima", 0x84CC16), ("Verde", 0x22C55E), ("Turquesa", 0x14B8A6), ("Cian", 0x06B6D4),
];

const DOCK_TINTS: [(&str, u32); 8] = [
    ("Rosa pastel", 0xF9A8D4), ("Lavanda", 0xC4B5FD), ("Cielo", 0x93C5FD), ("Menta", 0x86EFAC),
    ("Durazno", 0xFDBA74), ("Crema", 0xFDE68A), ("Noche", 0x1E1B4B), ("Cereza", 0x9F1239),
];

const fn preset(mode: Mode, accent: Option<u32>, material: Material, dock_tint: Option<u32>, dock_tint_strength: u8) -> Theme {
    Theme { revision: 0, mode, accent, material, dock_tint, dock_tint_strength, surface: Surface::Glass, surface_color: None, surface_depth: 45, surface_dock: false }
}

/// colors to paint widgets and pills with
const SURFACES: [(&str, u32); 10] = [
    ("Tinta", 0x243B55), ("Grafito", 0x2B2D33), ("Uva", 0x4C2A85), ("Cereza", 0x9F1239), ("Bosque", 0x14532D),
    ("Océano", 0x075985), ("Rosa pastel", 0xF9A8D4), ("Lavanda", 0xC4B5FD), ("Menta", 0xA7F3D0), ("Crema", 0xFDF0C4),
];

/// a preset changes the colors of the system and leaves the style of widgets as it is
fn keeping_surface(preset: Theme, now: &Theme) -> Theme {
    Theme { surface: now.surface, surface_color: now.surface_color, surface_depth: now.surface_depth, surface_dock: now.surface_dock, ..preset }
}

const PRESETS: [(&str, Theme); 7] = [
    ("Original", preset(Mode::System, None, Material::Mica, None, 35)),
    ("Medianoche", preset(Mode::Dark, Some(0x6366F1), Material::Acrylic, Some(0x1E1B4B), 45)),
    ("Algodón", preset(Mode::Light, Some(0xEC4899), Material::Glass, Some(0xF9A8D4), 45)),
    ("Lavanda", preset(Mode::Dark, Some(0xC084FC), Material::Glass, Some(0xC4B5FD), 25)),
    ("Menta", preset(Mode::Light, Some(0x14B8A6), Material::Mica, Some(0x86EFAC), 25)),
    ("Atardecer", preset(Mode::Dark, Some(0xF97316), Material::Acrylic, Some(0xFDBA74), 25)),
    ("Negro puro", preset(Mode::Black, Some(0x06B6D4), Material::Solid, None, 35)),
];

/// a preset is the one in use when everything but the revision and the widget style matches
fn same_look(a: &Theme, b: &Theme) -> bool {
    Theme { revision: 0, ..keeping_surface(*a, b) } == Theme { revision: 0, ..*b }
}

/// a small picture of the desktop painted with the look (window and Dock)
pub(super) fn preview(look: &Theme, c: &Colors) -> Div {
    let glass = match look.material {
        Material::Solid => 1.0,
        Material::Mica => 0.94,
        Material::Acrylic => 0.82,
        Material::Glass => 0.62,
    };
    let fill = Hsla::from(rgb(c.surface)).opacity(glass);
    let island_fill = match look.dock_tint {
        Some(tint) => Hsla::from(rgb(c.surface))
            .blend(Hsla::from(rgb(tint)).opacity(f32::from(look.dock_tint_strength) / 100.0 * 0.65))
            .opacity(glass),
        None => fill,
    };
    let island = || div().flex().items_center().gap(px(6.)).px(px(9.)).h(px(32.)).rounded(px(11.)).bg(island_fill).border_1().border_color(rgb(c.line));
    let bar = |width: f32, color: u32| div().w(px(width)).h(px(6.)).rounded_full().bg(rgb(color));
    let start = island().child(div().size(px(13.)).rounded(px(3.)).bg(rgb(c.text))).child(bar(54., c.line));
    let mut apps = island();
    for (index, amount) in [0.0_f32, 0.25, 0.5, 0.15, 0.4].into_iter().enumerate() {
        let color = theme::mix(c.raw, 0xFF_FFFF, amount);
        apps = apps.child(div().flex().flex_col().items_center().gap(px(2.))
            .child(div().size(px(19.)).rounded(px(5.)).bg(rgb(color)))
            .child(div().size(px(3.)).rounded_full().bg(rgb(if index < 3 { c.text } else { c.surface }))));
    }
    let clock = island().child(bar(10., c.muted)).child(bar(10., c.muted)).child(bar(30., c.text));
    let window = div().absolute().top(px(18.)).left(px(34.)).w(px(280.)).h(px(112.)).rounded(px(10.)).bg(fill)
        .border_1().border_color(rgb(c.line)).p(px(12.)).flex().flex_col().gap(px(9.))
        .child(div().flex().gap(px(5.)).child(bar(8., c.raw)).child(bar(8., c.line)).child(bar(8., c.line)))
        .child(bar(150., c.text))
        .child(bar(210., c.line))
        .child(div().flex().gap(px(8.)).child(div().w(px(62.)).h(px(18.)).rounded(px(5.)).bg(rgb(c.raw)))
            .child(div().w(px(62.)).h(px(18.)).rounded(px(5.)).border_1().border_color(rgb(c.line))));
    div().relative().w_full().h(px(196.)).flex_shrink_0().overflow_hidden().rounded(px(16.))
        .bg(linear_gradient(
            135.,
            linear_color_stop(rgb(theme::mix(c.bg, c.raw, 0.55)), 0.),
            linear_color_stop(rgb(theme::mix(c.bg, c.raw, 0.08)), 1.),
        ))
        .child(window)
        .child(div().absolute().bottom(px(10.)).left(px(12.)).right(px(12.)).flex().items_center().justify_between()
            .child(start).child(apps).child(clock))
}

fn no_menu(_: &Entity<InputState>, _: Point<Pixels>, _: &mut Window, _: &mut App) {}

/// the Atlas theme (or what Atlas Files looks like while there is none)
pub(super) fn current() -> Theme {
    theme::load().unwrap_or_else(|| {
        rf_settings::Settings::load_followed()
            .map_or_else(Theme::default, |(settings, _)| rf_app::atlas_theme::from_settings(&settings))
    })
}

/// saves the theme and writes it into the settings of Atlas Files (the newest choice wins)
fn write(look: Theme, generation: u64, latest: &AtomicU64) -> std::io::Result<bool> {
    static ORDER: Mutex<()> = Mutex::new(());
    let _one = ORDER.lock().unwrap_or_else(PoisonError::into_inner);
    if latest.load(Ordering::Acquire) != generation {
        return Ok(false);
    }
    rf_app::atlas_theme::save_everywhere(look)?;
    Ok(true)
}

/// the most present vivid color of a set of pixels (`None` for a picture without one)
fn dominant(pixels: impl Iterator<Item = [u8; 3]>) -> Option<u32> {
    let mut bins = [(0.0_f32, [0.0_f32; 3]); 24];
    let mut total = 0_u32;
    for [r, g, b] in pixels {
        total += 1;
        let (r, g, b) = (f32::from(r), f32::from(g), f32::from(b));
        let (high, low) = (r.max(g).max(b), r.min(g).min(b));
        let (value, saturation) = (high / 255.0, if high > 0.0 { (high - low) / high } else { 0.0 });
        if saturation < 0.3 || value < 0.25 {
            continue;
        }
        let spread = high - low;
        let hue = 60.0 * if high == r {
            ((g - b) / spread).rem_euclid(6.0)
        } else if high == g {
            (b - r) / spread + 2.0
        } else {
            (r - g) / spread + 4.0
        };
        let weight = saturation * value;
        let bin = &mut bins[(hue / 15.0) as usize % 24];
        bin.0 += weight;
        for (sum, channel) in bin.1.iter_mut().zip([r, g, b]) {
            *sum += channel * weight;
        }
    }
    let (weight, sums) = bins.into_iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
    // a few stray pixels are not the color of the picture
    (weight > total as f32 * 0.01).then(|| {
        sums.into_iter().fold(0, |color, sum| (color << 8) | (sum / weight).round().min(255.0) as u32)
    })
}

/// reads the copy Windows keeps of the current wallpaper
fn wallpaper_accent() -> std::result::Result<u32, &'static str> {
    let path = std::env::var_os("APPDATA")
        .map(|root| std::path::PathBuf::from(root).join("Microsoft/Windows/Themes/TranscodedWallpaper"))
        .ok_or("No se encontró el fondo de pantalla.")?;
    let image = image::ImageReader::open(path)
        .and_then(|reader| reader.with_guessed_format())
        .map_err(|_| "No se pudo leer el fondo de pantalla.")?
        .decode()
        .map_err(|_| "No se pudo leer el fondo de pantalla.")?;
    dominant(image.thumbnail(128, 128).to_rgb8().pixels().map(|pixel| pixel.0))
        .ok_or("El fondo de pantalla no tiene un color que destaque.")
}

#[derive(Clone, Copy)]
pub(super) enum ThemeFile {
    Export,
    Import,
}

impl AtlasHome {
    /// shows the choice at once and applies it in the background
    pub(super) fn choose(&mut self, look: Theme, cx: &mut Context<Self>) {
        self.choose_after(look, std::time::Duration::ZERO, cx);
    }

    /// the same but written only if nothing else is chosen for a moment (for a bar being dragged)
    fn choose_after(&mut self, look: Theme, pause: std::time::Duration, cx: &mut Context<Self>) {
        self.look = look;
        cx.notify();
        let latest: Arc<AtomicU64> = self.look_generation.clone();
        let generation = latest.fetch_add(1, Ordering::AcqRel) + 1;
        cx.spawn(async move |this, cx| {
            if !pause.is_zero() {
                cx.background_executor().timer(pause).await;
            }
            let result = cx.background_executor().spawn(async move { write(look, generation, &latest) }).await;
            let _ = this.update(cx, |view, cx| {
                view.status = match result {
                    Ok(true) => "Tema aplicado".into(),
                    Ok(false) => return,
                    Err(error) => format!("No se pudo guardar el tema. {error}"),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn accent_from_wallpaper(&mut self, cx: &mut Context<Self>) {
        self.status = "Buscando el color del fondo…".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async { wallpaper_accent() }).await;
            let _ = this.update(cx, |view, cx| match found {
                Ok(color) => view.choose(Theme { accent: Some(color), ..view.look }, cx),
                Err(message) => {
                    view.status = message.into();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn use_typed_surface(&mut self, cx: &mut Context<Self>) {
        let typed = self.hex_input.read(cx).value();
        let typed = typed.trim();
        let with_hash = if typed.starts_with('#') { typed.to_string() } else { format!("#{typed}") };
        match theme::parse_hex(&with_hash) {
            Some(color) => {
                // glass has no color of its own so a typed one turns it solid
                let surface = if self.look.surface == Surface::Glass { Surface::Solid } else { self.look.surface };
                self.choose(Theme { surface, surface_color: Some(color), ..self.look }, cx);
            }
            None => {
                self.status = "Escribe un color de seis cifras, por ejemplo #FF66AA.".into();
                cx.notify();
            }
        }
    }

    fn use_typed_color(&mut self, dock: bool, cx: &mut Context<Self>) {
        let typed = self.hex_input.read(cx).value();
        let typed = typed.trim();
        let with_hash = if typed.starts_with('#') { typed.to_string() } else { format!("#{typed}") };
        match theme::parse_hex(&with_hash) {
            Some(color) if dock => self.choose(Theme { dock_tint: Some(color), ..self.look }, cx),
            Some(color) => self.choose(Theme { accent: Some(color), ..self.look }, cx),
            None => {
                self.status = "Escribe un color de seis cifras, por ejemplo #FF66AA.".into();
                cx.notify();
            }
        }
    }

    fn theme_file(&mut self, action: ThemeFile, cx: &mut Context<Self>) {
        if self.transferring_config {
            return;
        }
        self.transferring_config = true;
        cx.notify();
        let current = self.look;
        let (tx, rx) = futures::channel::oneshot::channel();
        rf_win::sta::run(move |owner| {
            use rf_win::dialogs::{Pick, pick};
            let filters = [("Tema de Atlas", "*.atlas-theme")];
            let result: std::result::Result<Option<Theme>, String> = match action {
                ThemeFile::Export => match pick(owner, "Guardar tema de Atlas", Pick::Save { filters: &filters, default_name: "Mi tema.atlas-theme" }) {
                    Some(path) => std::fs::write(path, current.to_text()).map(|()| None).map_err(|error| error.to_string()),
                    None => Err("Operación cancelada.".into()),
                },
                ThemeFile::Import => match pick(owner, "Abrir tema de Atlas", Pick::File { filters: &filters }) {
                    Some(path) => std::fs::metadata(&path)
                        .ok()
                        .filter(|meta| meta.len() <= 4096)
                        .and_then(|_| std::fs::read_to_string(&path).ok())
                        .and_then(|text| Theme::parse(&text))
                        .map(Some)
                        .ok_or_else(|| "Ese archivo no es un tema de Atlas.".into()),
                    None => Err("Operación cancelada.".into()),
                },
            };
            let _ = tx.send(result);
        });
        cx.spawn(async move |this, cx| {
            let result = rx.await.unwrap_or_else(|_| Err("No se pudo abrir el diálogo.".into()));
            let _ = this.update(cx, |view, cx| {
                view.transferring_config = false;
                match result {
                    Ok(Some(look)) => view.choose(look, cx),
                    Ok(None) => view.status = "Tema guardado.".into(),
                    Err(message) => view.status = message,
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn appearance_page(&self, c: Colors, cx: &mut Context<Self>) -> Div {
        let look = self.look;
        let card = |title: &'static str| div().flex().flex_col().gap_3().p_4().rounded(px(12.)).bg(rgb(c.surface))
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(title));
        let chip = |id: (&'static str, usize), label: &'static str, selected: bool| {
            div().id(id).role(Role::Button).aria_label(label).tab_index(0).cursor_pointer()
                .px_3().py(px(6.)).rounded(px(8.)).border_1().text_sm()
                .border_color(rgb(if selected { c.raw } else { c.line }))
                .when(selected, |d| d.bg(rgb(c.selected)).text_color(rgb(c.selected_text)))
                .focus_visible(|s| s.border_color(rgb(c.text)))
                .child(label)
        };
        let swatch = |id: (&'static str, usize), label: &'static str, color: u32, selected: bool| {
            div().id(id).role(Role::Button).aria_label(label).tab_index(0).cursor_pointer()
                .size(px(30.)).rounded_full().border_2().p(px(3.))
                .border_color(rgb(if selected { c.text } else { c.surface }))
                .focus_visible(|s| s.border_color(rgb(c.muted)))
                .child(div().size_full().rounded_full().bg(rgb(color)).border_1().border_color(rgb(c.line)))
        };
        let row = || div().flex().flex_wrap().items_center().gap_2();

        let mut presets = row();
        for (index, (name, preset)) in PRESETS.into_iter().enumerate() {
            let dot = |color: u32| div().size(px(9.)).rounded_full().bg(rgb(color));
            presets = presets.child(
                chip(("preset", index), name, same_look(&preset, &look))
                    .flex().items_center().gap_2()
                    .child(div().flex().gap(px(2.)).child(dot(preset.accent.unwrap_or(c.raw))).when_some(preset.dock_tint, |d, tint| d.child(dot(tint))))
                    .on_click(cx.listener(move |view, _, _, cx| view.choose(keeping_surface(preset, &view.look), cx))),
            );
        }

        let mut modes = row();
        for (index, (label, mode)) in [("Como Windows", Mode::System), ("Claro", Mode::Light), ("Oscuro", Mode::Dark), ("Negro", Mode::Black)].into_iter().enumerate() {
            modes = modes.child(chip(("mode", index), label, look.mode == mode)
                .on_click(cx.listener(move |view, _, _, cx| view.choose(Theme { mode, ..view.look }, cx))));
        }
        let mut materials = row();
        for (index, (label, material)) in [("Mica", Material::Mica), ("Acrílico", Material::Acrylic), ("Sólido", Material::Solid), ("HyperGlass", Material::Glass)].into_iter().enumerate() {
            materials = materials.child(chip(("material", index), label, look.material == material)
                .on_click(cx.listener(move |view, _, _, cx| view.choose(Theme { material, ..view.look }, cx))));
        }

        let mut accents = row().child(chip(("accent-system", 0), "El de Windows", look.accent.is_none())
            .on_click(cx.listener(|view, _, _, cx| view.choose(Theme { accent: None, ..view.look }, cx))));
        for (index, (name, color)) in ACCENTS.into_iter().enumerate() {
            accents = accents.child(swatch(("accent", index), name, color, look.accent == Some(color))
                .on_click(cx.listener(move |view, _, _, cx| view.choose(Theme { accent: Some(color), ..view.look }, cx))));
        }
        if let Some(own) = look.accent.filter(|own| ACCENTS.iter().all(|(_, color)| color != own)) {
            accents = accents.child(swatch(("accent-own", 0), "Tu color", own, true));
        }
        accents = accents.child(chip(("accent-wallpaper", 0), "Sacarlo del fondo", false)
            .on_click(cx.listener(|view, _, _, cx| view.accent_from_wallpaper(cx))));

        let mut tints = row().child(chip(("tint-none", 0), "Sin tinte", look.dock_tint.is_none())
            .on_click(cx.listener(|view, _, _, cx| view.choose(Theme { dock_tint: None, ..view.look }, cx))));
        for (index, (name, color)) in DOCK_TINTS.into_iter().enumerate() {
            tints = tints.child(swatch(("tint", index), name, color, look.dock_tint == Some(color))
                .on_click(cx.listener(move |view, _, _, cx| view.choose(Theme { dock_tint: Some(color), ..view.look }, cx))));
        }
        if let Some(own) = look.dock_tint.filter(|own| DOCK_TINTS.iter().all(|(_, color)| color != own)) {
            tints = tints.child(swatch(("tint-own", 0), "Tu color", own, true));
        }
        let mut strengths = row();
        for (index, (label, strength)) in [("Suave", 25_u8), ("Medio", 45), ("Fuerte", 75)].into_iter().enumerate() {
            strengths = strengths.child(chip(("strength", index), label, look.dock_tint.is_some() && look.dock_tint_strength == strength)
                .on_click(cx.listener(move |view, _, _, cx| view.choose(Theme { dock_tint_strength: strength, ..view.look }, cx))));
        }

        let mut styles = row();
        for (index, (label, surface)) in [("Cristal", Surface::Glass), ("Sólido", Surface::Solid), ("Degradado", Surface::Gradient)].into_iter().enumerate() {
            styles = styles.child(chip(("surface", index), label, look.surface == surface)
                .on_click(cx.listener(move |view, _, _, cx| view.choose(Theme { surface, ..view.look }, cx))));
        }
        let mut widget_style = card("Widgets y pastillas del Dock").child(styles);
        if let Some(paint) = look.paint() {
            let mut colors = row();
            for (index, (name, color)) in SURFACES.into_iter().enumerate() {
                colors = colors.child(swatch(("surface-color", index), name, color, paint.top == color)
                    .on_click(cx.listener(move |view, _, _, cx| view.choose(Theme { surface_color: Some(color), ..view.look }, cx))));
            }
            if SURFACES.iter().all(|(_, color)| *color != paint.top) {
                colors = colors.child(swatch(("surface-own", 0), "Tu color", paint.top, true));
            }
            widget_style = widget_style.child(colors);
            if look.surface == Surface::Gradient {
                widget_style = widget_style.child(self.slider("Profundidad", 23, i32::from(look.surface_depth), (0, 100), format!("{} %", look.surface_depth), c, cx, |view, value, cx| {
                    let surface_depth = value.clamp(0, 100) as u8;
                    view.choose_after(Theme { surface_depth, ..view.look }, std::time::Duration::from_millis(250), cx);
                }));
            }
            widget_style = widget_style.child(row()
                .child(div().w(px(180.)).h(px(44.)).rounded(px(14.)).flex().items_center().justify_center().text_sm().text_color(rgb(paint.ink))
                    .bg(linear_gradient(180., linear_color_stop(rgb(paint.top), 0.), linear_color_stop(rgb(paint.bottom), 1.)))
                    .child("Así se ve"))
                .child(chip(("surface-dock", 0), "También en las pastillas del Dock", look.surface_dock)
                    .on_click(cx.listener(|view, _, _, cx| view.choose(Theme { surface_dock: !view.look.surface_dock, ..view.look }, cx)))));
        }

        let own = row()
            .child(div().w(px(150.)).child(Input::new(&self.hex_input, no_menu)))
            .child(chip(("own", 0), "Usar de acento", false).on_click(cx.listener(|view, _, _, cx| view.use_typed_color(false, cx))))
            .child(chip(("own", 1), "Usar en el Dock", false).on_click(cx.listener(|view, _, _, cx| view.use_typed_color(true, cx))))
            .child(chip(("own", 2), "Usar en widgets", false).on_click(cx.listener(|view, _, _, cx| view.use_typed_surface(cx))));

        div().flex().flex_col().gap_4()
            .child(preview(&look, &c))
            .child(card("Temas listos").child(presets))
            .child(card("Modo y material").child(modes).child(materials))
            .child(card("Color de acento").child(accents))
            .child(card("Cristal del Dock").child(tints).child(strengths))
            .child(widget_style)
            .child(card("Un color tuyo").child(own))
            .child(row()
                .child(chip(("theme-export", 0), "Guardar tema en un archivo", false)
                    .on_click(cx.listener(|view, _, _, cx| view.theme_file(ThemeFile::Export, cx))))
                .child(chip(("theme-import", 0), "Abrir un tema", false)
                    .on_click(cx.listener(|view, _, _, cx| view.theme_file(ThemeFile::Import, cx)))))
            .child(div().text_xs().text_color(rgb(c.muted)).child(
                "Atlas Files y el Dock cambian al momento y Task Manager en unos segundos si está abierto. Un tema propio de Atlas Files se deja de usar al elegir aquí. Lo que cambies después dentro de un programa se respeta hasta que elijas otra vez.",
            ))
    }
}

#[cfg(test)]
mod tests {
    // sin el comodin (gpui trae su propio atributo test)
    use super::{Assets, PRESETS, colors, dominant};
    use atlas_runtime::theme;
    use gpui::{AppContext as _, AssetSource as _};

    #[test]
    fn atlas_theme_text_is_readable_in_every_preset() {
        for (name, look) in PRESETS {
            for system_dark in [false, true] {
                let c = colors(&look, system_dark, 0x0078D4);
                assert!(theme::contrast(c.text, c.surface) >= 4.5, "{name}");
                assert!(theme::contrast(c.muted, c.surface) >= 4.5, "{name}");
                assert!(theme::contrast(c.muted, c.nav) >= 4.5, "{name}");
                assert!(theme::contrast(c.accent, c.surface) >= 4.5, "{name}");
                assert!(theme::contrast(c.selected_text, c.selected) >= 4.5, "{name}");
            }
        }
    }

    #[test]
    fn atlas_theme_finds_the_color_of_a_picture() {
        let grey = std::iter::repeat_n([90_u8, 90, 90], 400);
        assert_eq!(dominant(grey.clone()), None);
        assert_eq!(dominant(grey.chain(std::iter::repeat_n([220, 30, 120], 100))), Some(0xDC1E78));
    }

    #[gpui::test]
    fn atlas_theme_every_page_draws(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| rf_ui::init(cx, rf_ui::Interface::Workspace));
        let window = cx.add_window(super::super::AtlasHome::new);
        for (section, title, _) in super::super::Section::ALL {
            // the name is printed first so a page that cannot draw is known
            eprintln!("dibujando {title}");
            window
                .update(cx, |view, window, cx| {
                    view.open_section(section, window, cx);
                    // with one item so the editor is drawn too
                    view.decor.items = vec![rf_app::atlas_decor::Item { id: 1, file: "0123456789abcdef.png".into(), ..Default::default() }];
                    view.selected_item = Some(1);
                    let launch = rf_app::atlas_uninstall::Launch { program: r"C:\x\un.exe".into(), arguments: String::new() };
                    view.programs = Some(vec![rf_app::atlas_uninstall::Program {
                        view: 0, key: "a".into(), name: "Programa".into(), version: "1.0".into(), publisher: "Autor".into(), size_kb: 2048, location: None, launch, package: None,
                    }]);
                    view.leftover = Some(("Programa".into(), r"C:\x".into()));
                    // a note and a photo so their widgets are really drawn
                    view.note_list = vec![(1, "nota".into())];
                    view.note = Some(1);
                    view.photo = Some(super::super::tools_page::Photo::sample());
                    view.decor.particles.kind = rf_app::atlas_decor::art::Kind::Snow;
                    view.decor.widgets.clock = true;
                    view.decor.music.enabled = true;
                    // the longest version of the widget style card
                    view.look.surface = atlas_runtime::theme::Surface::Gradient;
                })
                .unwrap();
            cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx)).unwrap();
            window
                .update(cx, |view, _, _| {
                    // the welcome screen as well
                    view.welcome = !view.welcome;
                })
                .unwrap();
            cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx)).unwrap();
        }
    }

    #[test]
    fn atlas_theme_icons_are_embedded() {
        for name in ["heroicons/home.svg", "heroicons/swatch.svg", "heroicons/sparkles.svg", "icons/folder.svg"] {
            assert!(Assets.load(name).ok().flatten().is_some_and(|data| !data.is_empty()), "{name}");
        }
    }
}
