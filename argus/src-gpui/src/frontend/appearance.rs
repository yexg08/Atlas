//! Interface scale, base font size and font families.
//!
//! Scaling grows the window's scale factor and shrinks its content viewport.
//! Layout, painting, pointer coordinates and caption hit testing stay aligned.
//! Font size scales text from a 13 px baseline; spacing and controls keep their pixels.
//! The families the user chose take the place of the theme's (`theme::choose_font`).
use super::{prefs::Prefs, theme};
use argus_view_logic::fonts::{self, FontRole};
use gpui_kit::{App, Window};
use serde_json::Value;
use std::ops::RangeInclusive;

/// `fontFamily`: the interface's family, absent or null for the theme's.
pub const FONT_FAMILY: &str = FontRole::Interface.key();
/// `monoFontFamily`: the family of paths, commands and addresses.
pub const MONO_FAMILY: &str = FontRole::Mono.key();

/// `uiScale`: percent of the display scale.
pub static SCALE: Setting = Setting {
    key: "uiScale",
    range: 80..=150,
    default: 100,
};
/// `fontSize`: the base font size in pixels.
pub static FONT_SIZE: Setting = Setting {
    key: "fontSize",
    range: 11..=20,
    default: 13,
};

pub struct Setting {
    pub key: &'static str,
    pub range: RangeInclusive<u32>,
    pub default: u32,
}

impl Setting {
    /// The stored value when it is an integer in range, else the default.
    pub fn load(&self, prefs: &Prefs) -> u32 {
        self.valid(&prefs.get(self.key, Value::Null))
            .unwrap_or(self.default)
    }

    fn valid(&self, value: &Value) -> Option<u32> {
        let value = value.as_f64()?;
        (value.fract() == 0.
            && value >= f64::from(*self.range.start())
            && value <= f64::from(*self.range.end()))
        .then_some(value as u32)
    }

    /// What typed text commits as: a number is rounded into the range,
    /// anything else gives the default (the interface's `onChange`).
    pub fn parse(&self, text: &str) -> u32 {
        match crate::regional::parse_decimal(text) {
            Some(value) => value
                .clamp(f64::from(*self.range.start()), f64::from(*self.range.end()))
                .round() as u32,
            _ => self.default,
        }
    }

    /// One step of the box's text up or down, as Chromium steps a number
    /// input (`step="1"`) from its spin button or arrow keys: text that is not
    /// a number starts at the minimum, a value past the end it moves away
    /// from comes back to that end, a fraction goes to the next whole number
    /// that way, and a value at (or past) the end it moves toward stays
    /// (`None`).
    pub fn spin(&self, text: &str, up: bool) -> Option<u32> {
        let (min, max) = (*self.range.start(), *self.range.end());
        let Some(value) = crate::regional::parse_decimal(text) else {
            return Some(min);
        };
        let (low, high) = (f64::from(min), f64::from(max));
        let next = if up {
            if value < low {
                return Some(min);
            }
            if value >= high {
                return None;
            }
            if value.fract() == 0. {
                value + 1.
            } else {
                value.ceil()
            }
        } else {
            if value > high {
                return Some(max);
            }
            if value <= low {
                return None;
            }
            if value.fract() == 0. {
                value - 1.
            } else {
                value.floor()
            }
        };
        Some(next.clamp(low, high) as u32)
    }
}

/// Zooms the window's content to `scale` percent of the display scale.
pub fn apply_scale(scale: u32, window: &mut Window, cx: &mut App) {
    window.set_content_zoom(scale as f32 / 100., cx);
}

/// Sets the base font size text sizes follow. The caller applies the theme
/// again and redraws the window.
pub fn apply_font_size(size: u32) {
    theme::set_font_size(size as f32);
}

/// The family saved for `role`; a value that names no family (written by
/// hand or by another version) is the theme's.
pub fn saved_family(prefs: &Prefs, role: FontRole) -> Option<String> {
    fonts::saved(&prefs.get(role.key(), Value::Null))
}

/// Takes up the saved families. The caller applies the theme, which finds
/// them, or falls back to the theme's where one is missing.
pub fn apply_font_families(prefs: &Prefs) {
    for role in FontRole::ALL {
        theme::choose_font(role, saved_family(prefs, role));
    }
}

/// The font dialog's search box (`overlay.forms`).
pub const FONT_SEARCH: &str = "fontSearch";

/// The family in use for `role` in words: the theme's as the default, the
/// one chosen, or why the one chosen is not in use.
pub fn described_family(role: FontRole) -> String {
    use argus_core::tr;
    match theme::chosen_font(role) {
        theme::Chosen::Default => {
            tr!(
                "settings.appearance.fontDefault",
                name = theme::theme_font(role)
            )
        }
        theme::Chosen::Applied(name) => name.to_string(),
        theme::Chosen::Missing(name) => tr!("settings.appearance.fontMissing", name = name),
        theme::Chosen::Unsuitable(name) => {
            tr!("settings.appearance.fontUnsuitable", name = name)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stored_values_are_integers_in_range() {
        assert_eq!(SCALE.valid(&json!(125)), Some(125));
        assert_eq!(SCALE.valid(&json!(125.0)), Some(125));
        assert_eq!(SCALE.valid(&json!(125.5)), None);
        assert_eq!(SCALE.valid(&json!(999)), None);
        assert_eq!(SCALE.valid(&json!("125")), None);
        assert_eq!(FONT_SIZE.valid(&json!(11)), Some(11));
        assert_eq!(FONT_SIZE.valid(&json!(21)), None);
    }

    #[test]
    fn typed_values_round_into_range() {
        assert_eq!(SCALE.parse("125"), 125);
        assert_eq!(SCALE.parse(" 124.6 "), 125);
        assert_eq!(SCALE.parse("10"), 80);
        assert_eq!(SCALE.parse("1e3"), 150);
        assert_eq!(SCALE.parse(""), 100);
        assert_eq!(SCALE.parse("abc"), 100);
        assert_eq!(FONT_SIZE.parse("19.5"), 20);
        assert_eq!(FONT_SIZE.parse("-4"), 11);
    }

    /// The cases measured on the interface's font size box (11–20).
    #[test]
    fn spinning_steps_text_like_chromium() {
        let spin = |text, up| FONT_SIZE.spin(text, up);
        assert_eq!(spin("15", true), Some(16));
        assert_eq!(spin("15", false), Some(14));
        assert_eq!(spin("20", true), None);
        assert_eq!(spin("11", false), None);
        assert_eq!(spin("", true), Some(11));
        assert_eq!(spin("", false), Some(11));
        assert_eq!(spin("25", false), Some(20));
        assert_eq!(spin("25", true), None);
        assert_eq!(spin("5", true), Some(11));
        assert_eq!(spin("5", false), None);
        assert_eq!(spin("-3", true), Some(11));
        assert_eq!(spin("1e1", true), Some(11));
        assert_eq!(spin("12.5", true), Some(13));
        assert_eq!(spin("12.2", true), Some(13));
        assert_eq!(spin("12.5", false), Some(12));
        assert_eq!(spin("12.2", false), Some(12));
        assert_eq!(SCALE.spin("150", true), None);
        assert_eq!(SCALE.spin("abc", false), Some(80));
    }
}

pub const ACCENT: &str = "atlasAppearance.accent";
pub const MATERIAL: &str = "atlasAppearance.material";
pub const WALLPAPER: &str = "atlasAppearance.wallpaper";
pub static BACKGROUND_OPACITY: Setting = Setting {
    key: "atlasAppearance.backgroundOpacity",
    range: 0..=100,
    default: 35,
};
pub static SURFACE_OPACITY: Setting = Setting {
    key: "atlasAppearance.surfaceOpacity",
    range: 0..=100,
    default: 0,
};

pub static GLASS_FROST: Setting = Setting { key: "atlasAppearance.glassFrost", range: 0..=100, default: 52 };
pub static GLASS_TINT: Setting = Setting { key: "atlasAppearance.glassTint", range: 0..=100, default: 50 };
pub static GLASS_REFRACTION: Setting = Setting { key: "atlasAppearance.glassRefraction", range: 0..=100, default: 67 };
pub static GLASS_SATURATION: Setting = Setting { key: "atlasAppearance.glassSaturation", range: 0..=100, default: 62 };

pub fn material(prefs: &Prefs) -> gpui_kit::WindowBackgroundAppearance {
    use gpui_kit::WindowBackgroundAppearance::*;
    let selected = prefs.get::<String>(MATERIAL, "system".into());
    if !crate::platform::supports_backdrop() { return Opaque; }
    match selected.as_str() {
        "solid" | "black" => Opaque,
        "mica-alt" => MicaAltBackdrop,
        "acrylic" => Blurred,
        _ => MicaBackdrop,
    }
}

#[cfg(windows)]
thread_local! { static LAST_GLASS: std::cell::Cell<Option<(isize, gpui_kit::WindowBackgroundAppearance, bool)>> = const { std::cell::Cell::new(None) }; }

pub fn apply_material(prefs: &Prefs, window: &mut Window) {
    #[cfg(windows)]
    LAST_GLASS.with(|last| last.set(None));
    window.set_background_appearance(material(prefs));
}

#[cfg(windows)]
pub fn glass_material(prefs: &Prefs, window: &mut Window, dark: bool) -> gpui_kit::WindowBackgroundAppearance {
    use gpui_kit::WindowBackgroundAppearance::*;
    let hwnd = crate::shell::hwnd_of(window).0 as isize;
    let selected = prefs.get::<String>(MATERIAL, "system".into()) == "hyperglass";
    if hwnd == 0 { return material(prefs); }
    let state = rf_glass::state(hwnd);
    if !selected || !crate::platform::supports_backdrop() {
        LAST_GLASS.with(|last| last.set(None));
        if state != rf_glass::GlassState::Off {
            rf_glass::detach(hwnd);
            window.set_background_appearance(material(prefs));
        }
        return material(prefs);
    }
    rf_glass::require_session_capture();
    if !rf_glass::freeze_when_behind() { rf_glass::set_freeze_when_behind(true); }
    let look = rf_glass::LookParams {
        frost: GLASS_FROST.load(prefs) as f32,
        tint: GLASS_TINT.load(prefs) as f32,
        refraction: GLASS_REFRACTION.load(prefs) as f32,
        saturation: GLASS_SATURATION.load(prefs) as f32,
    };
    if rf_glass::look() != look { rf_glass::set_look(look); }
    if state == rf_glass::GlassState::Off {
        let _ = rf_glass::attach(hwnd, dark);
        rf_glass::set_freezable(hwnd, true);
    }
    let backdrop = if rf_glass::state(hwnd) == rf_glass::GlassState::Running { Transparent } else { material(prefs) };
    LAST_GLASS.with(|last| {
        let current = (hwnd, backdrop, dark);
        if last.get() != Some(current) {
            if state == rf_glass::GlassState::Running {
                rf_glass::set_options(hwnd, rf_glass::GlassOptions::window(dark));
            }
            window.set_background_appearance(backdrop);
            last.set(Some(current));
        }
    });
    backdrop
}

#[cfg(not(windows))]
pub fn glass_material(prefs: &Prefs, _window: &mut Window, _dark: bool) -> gpui_kit::WindowBackgroundAppearance { material(prefs) }

pub fn accent(prefs: &Prefs, dark: bool) -> Option<gpui_kit::Hsla> {
    let selected = prefs.get::<String>(ACCENT, "system".into());
    let (light, dark_color) = match selected.as_str() {
        "cyan" => (0x00657a, 0x64d8ec),
        "blue" => (0x1556af, 0x85b9ff),
        "violet" => (0x6541b0, 0xc5a7ff),
        "coral" => (0xa4384d, 0xff9aa7),
        "green" => (0x286c44, 0x8bd7a3),
        // un color libre del tema de atlas (ajustado para que se lea)
        other => {
            let color = atlas_runtime::theme::parse_hex(other)?;
            (
                atlas_runtime::theme::readable(color, 0xf3f3f3),
                atlas_runtime::theme::readable(color, 0x202020),
            )
        }
    };
    Some(gpui_kit::rgb(if dark { dark_color } else { light }).into())
}

pub(super) fn decode_wallpaper(path: &std::path::Path) -> anyhow::Result<std::sync::Arc<gpui_kit::RenderImage>> {
    use image::{AnimationDecoder, ImageDecoder, ImageFormat};
    use std::{io::{Cursor, Read}, sync::Arc};
    const MAX_FILE: u64 = 32 * 1024 * 1024;
    const MAX_FRAMES: usize = 240;
    const MAX_FRAME_BYTES: usize = 96 * 1024 * 1024;
    anyhow::ensure!(path.is_absolute(), "background path must be absolute");
    #[cfg(windows)]
    anyhow::ensure!(matches!(path.components().next(), Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_))), "background must be on a local drive");
    let file = std::fs::File::open(path)?;
    anyhow::ensure!(file.metadata()?.is_file(), "background is not a file");
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
    anyhow::ensure!((bytes.len() as u64) <= MAX_FILE, "background file is too large");
    let format = image::guess_format(&bytes)?;
    let mut frames = Vec::new();
    fn converted(mut buffer: image::RgbaImage, side: u32) -> image::RgbaImage {
        let (w, h) = buffer.dimensions();
        if w.max(h) > side {
            let ratio = side as f32 / w.max(h) as f32;
            buffer = image::imageops::resize(&buffer, (w as f32 * ratio).round().max(1.) as u32,
                (h as f32 * ratio).round().max(1.) as u32, image::imageops::FilterType::Triangle);
        }
        for pixel in buffer.chunks_exact_mut(4) { pixel.swap(0, 2); }
        buffer
    }
    if format == ImageFormat::Gif {
        let mut decoder = image::codecs::gif::GifDecoder::new(Cursor::new(&bytes))?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(128 * 1024 * 1024);
        decoder.set_limits(limits)?;
        let mut retained_bytes = 0usize;
        for frame in decoder.into_frames() {
            anyhow::ensure!(frames.len() < MAX_FRAMES, "background has too many frames");
            let frame = frame?;
            let (n, d) = frame.delay().numer_denom_ms();
            let delay = image::Delay::from_numer_denom_ms(if d == 0 || n == 0 { 80 } else { (n / d).max(33) }, 1);
            let buffer = converted(frame.into_buffer(), 1024);
            retained_bytes = retained_bytes.saturating_add(buffer.as_raw().len());
            anyhow::ensure!(retained_bytes <= MAX_FRAME_BYTES, "background exceeds the animation memory limit");
            frames.push(image::Frame::from_parts(buffer, 0, 0, delay));
        }
    } else {
        anyhow::ensure!(matches!(format, ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Bmp), "unsupported background format");
        let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(256 * 1024 * 1024);
        reader.limits(limits);
        frames.push(image::Frame::new(converted(reader.decode()?.into_rgba8(), 2560)));
    }
    anyhow::ensure!(!frames.is_empty(), "background image contains no frames");
    Ok(Arc::new(gpui_kit::RenderImage::new(frames)))
}

#[cfg(test)]
mod atlas_wallpaper_tests {
    use super::*;

    #[test]
    fn atlas_wallpaper_decodes_static_and_animated_files() {
        let root = std::env::temp_dir();
        let png = root.join(format!("atlas-bg-{}.png", std::process::id()));
        let gif = root.join(format!("atlas-bg-{}.gif", std::process::id()));
        let frame = image::RgbaImage::from_pixel(8, 8, image::Rgba([10, 20, 30, 255]));
        frame.save(&png).unwrap();
        let file = std::fs::File::create(&gif).unwrap();
        let mut encoder = image::codecs::gif::GifEncoder::new(file);
        encoder.encode_frame(image::Frame::new(frame.clone())).unwrap();
        encoder.encode_frame(image::Frame::new(frame)).unwrap();
        drop(encoder);
        let static_image = decode_wallpaper(&png).unwrap();
        let animated = decode_wallpaper(&gif).unwrap();
        assert_eq!(static_image.frame_count(), 1);
        assert_eq!(animated.frame_count(), 2);
        let _ = std::fs::remove_file(png);
        let _ = std::fs::remove_file(gif);
    }
}
