//! the look shared by every Atlas program (one small text file and no dependencies)
//!
//! the control center writes it and each program applies it with its own settings code
//! when it sees a new revision so what the person changes later in one program stays

use std::io;
use std::path::PathBuf;

const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    System,
    Light,
    Dark,
    Black,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Black => "black",
        }
    }
    fn from_name(name: &str) -> Self {
        match name {
            "light" => Self::Light,
            "dark" => Self::Dark,
            "black" => Self::Black,
            _ => Self::System,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Material {
    #[default]
    Mica,
    Acrylic,
    Solid,
    Glass,
}

impl Material {
    pub fn name(self) -> &'static str {
        match self {
            Self::Mica => "mica",
            Self::Acrylic => "acrylic",
            Self::Solid => "solid",
            Self::Glass => "glass",
        }
    }
    fn from_name(name: &str) -> Self {
        match name {
            "acrylic" => Self::Acrylic,
            "solid" => Self::Solid,
            "glass" => Self::Glass,
            _ => Self::Mica,
        }
    }
}

/// what the widgets and (when asked) the pills of the Dock are made of
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Surface {
    #[default]
    Glass,
    Solid,
    Gradient,
}

impl Surface {
    pub fn name(self) -> &'static str {
        match self {
            Self::Glass => "glass",
            Self::Solid => "solid",
            Self::Gradient => "gradient",
        }
    }
    fn from_name(name: &str) -> Self {
        match name {
            "solid" => Self::Solid,
            "gradient" => Self::Gradient,
            _ => Self::Glass,
        }
    }
}

/// the color of a solid or gradient surface before one is chosen (and no accent either)
pub const SURFACE_COLOR: u32 = 0x243B55;

/// colors of a painted surface and of what is written on it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paint {
    pub top: u32,
    pub bottom: u32,
    /// black or white (the one that reads best over `top`)
    pub ink: u32,
}

/// colors are `0xRRGGBB` and `None` means the Windows accent (or no tint)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    /// grows with every save and tells a program there is something new to apply
    pub revision: u64,
    pub mode: Mode,
    pub accent: Option<u32>,
    pub material: Material,
    pub dock_tint: Option<u32>,
    /// how much of the tint covers the Dock glass (0 to 100)
    pub dock_tint_strength: u8,
    pub surface: Surface,
    pub surface_color: Option<u32>,
    /// how far the lower end of a gradient goes from its color (0 to 100)
    pub surface_depth: u8,
    /// the surface also covers the pills of the Dock
    pub surface_dock: bool,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            revision: 0,
            mode: Mode::System,
            accent: None,
            material: Material::Mica,
            dock_tint: None,
            dock_tint_strength: 35,
            surface: Surface::Glass,
            surface_color: None,
            surface_depth: 45,
            surface_dock: false,
        }
    }
}

pub fn hex(color: u32) -> String {
    format!("#{:06X}", color & 0x00FF_FFFF)
}

pub fn parse_hex(text: &str) -> Option<u32> {
    let digits = text.trim().strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

impl Theme {
    /// `None` for a file this version cannot trust (no version line or a newer one)
    pub fn parse(text: &str) -> Option<Self> {
        let mut theme = Self::default();
        let mut version = None;
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let (key, value) = (key.trim().trim_start_matches('\u{feff}'), value.trim());
            match key {
                "version" => version = value.parse::<u32>().ok(),
                "revision" => theme.revision = value.parse().unwrap_or(0),
                "mode" => theme.mode = Mode::from_name(value),
                "accent" => theme.accent = parse_hex(value),
                "material" => theme.material = Material::from_name(value),
                "dock_tint" => theme.dock_tint = parse_hex(value),
                "dock_tint_strength" => theme.dock_tint_strength = value.parse::<u8>().unwrap_or(35).min(100),
                "surface" => theme.surface = Surface::from_name(value),
                "surface_color" => theme.surface_color = parse_hex(value),
                "surface_depth" => theme.surface_depth = value.parse::<u8>().unwrap_or(45).min(100),
                "surface_dock" => theme.surface_dock = value == "true",
                _ => {}
            }
        }
        version.filter(|v| (1..=VERSION).contains(v)).map(|_| theme)
    }

    pub fn to_text(&self) -> String {
        format!(
            "version={VERSION}\nrevision={}\nmode={}\naccent={}\nmaterial={}\ndock_tint={}\ndock_tint_strength={}\nsurface={}\nsurface_color={}\nsurface_depth={}\nsurface_dock={}\n",
            self.revision,
            self.mode.name(),
            self.accent.map(hex).unwrap_or_default(),
            self.material.name(),
            self.dock_tint.map(hex).unwrap_or_default(),
            self.dock_tint_strength.min(100),
            self.surface.name(),
            self.surface_color.map(hex).unwrap_or_default(),
            self.surface_depth.min(100),
            self.surface_dock,
        )
    }

    /// the colors of a painted surface (`None` while it is glass)
    pub fn paint(&self) -> Option<Paint> {
        if self.surface == Surface::Glass {
            return None;
        }
        let top = self.surface_color.or(self.accent).unwrap_or(SURFACE_COLOR) & 0x00FF_FFFF;
        let ink = if contrast(0xFF_FFFF, top) >= contrast(0x00_0000, top) { 0xFF_FFFF } else { 0x00_0000 };
        // the lower end only moves away from the ink so it never reads worse than the top
        let away = if ink == 0xFF_FFFF { 0x00_0000 } else { 0xFF_FFFF };
        let depth = if self.surface == Surface::Gradient { f32::from(self.surface_depth.min(100)) / 100.0 } else { 0.0 };
        Some(Paint { top, bottom: mix(top, away, depth * 0.8), ink })
    }
}

/// `%APPDATA%\Atlas\theme.txt` (`ATLAS_THEME_FILE` points the tests elsewhere)
pub fn path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("ATLAS_THEME_FILE") {
        return Some(path.into());
    }
    std::env::var_os("APPDATA").map(|root| PathBuf::from(root).join("Atlas").join("theme.txt"))
}

pub fn load() -> Option<Theme> {
    let path = path()?;
    if std::fs::metadata(&path).ok()?.len() > 4096 {
        return None;
    }
    Theme::parse(&std::fs::read_to_string(path).ok()?)
}

/// saves with a new revision and returns what was written
pub fn save(theme: Theme) -> io::Result<Theme> {
    let path = path().ok_or_else(|| io::Error::other("Windows profile unavailable"))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64);
    let previous = load().map_or(0, |old| old.revision);
    let theme = Theme { revision: now.max(previous + 1), ..theme };
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // written aside and renamed so a reader never sees half a file
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, theme.to_text())?;
    std::fs::rename(&temporary, &path)?;
    Ok(theme)
}

fn channel(value: u32) -> f32 {
    let c = value as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn luminance(color: u32) -> f32 {
    0.2126 * channel((color >> 16) & 255) + 0.7152 * channel((color >> 8) & 255) + 0.0722 * channel(color & 255)
}

/// WCAG contrast ratio of two colors (1 to 21)
pub fn contrast(a: u32, b: u32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `color` moved `amount` of the way to `toward` (0 to 1)
pub fn mix(color: u32, toward: u32, amount: f32) -> u32 {
    let amount = amount.clamp(0.0, 1.0);
    let blend = |shift: u32| {
        let (from, to) = (((color >> shift) & 255) as f32, ((toward >> shift) & 255) as f32);
        ((from + (to - from) * amount).round() as u32) << shift
    };
    blend(16) | blend(8) | blend(0)
}

/// `color` adjusted until it reads over `background` as normal text (AA)
pub fn readable(color: u32, background: u32) -> u32 {
    let toward = if luminance(background) < 0.18 { 0xFF_FFFF } else { 0x00_0000 };
    (0..=20)
        .map(|step| mix(color, toward, step as f32 / 20.0))
        .find(|candidate| contrast(*candidate, background) >= 4.5)
        .unwrap_or(toward)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_theme_survives_a_round_trip() {
        let theme = Theme {
            revision: 7,
            mode: Mode::Black,
            accent: Some(0x12ABEF),
            material: Material::Glass,
            dock_tint: Some(0xFF66AA),
            dock_tint_strength: 60,
            surface: Surface::Gradient,
            surface_color: Some(0x8844CC),
            surface_depth: 70,
            surface_dock: true,
        };
        assert_eq!(Theme::parse(&theme.to_text()), Some(theme));
        assert_eq!(Theme::parse(&Theme::default().to_text()), Some(Theme::default()));
    }

    #[test]
    fn atlas_theme_ignores_what_it_cannot_trust() {
        assert_eq!(Theme::parse(""), None);
        assert_eq!(Theme::parse("mode=dark\n"), None);
        assert_eq!(Theme::parse("version=99\nmode=dark\n"), None);
        let theme = Theme::parse("version=1\nmode=neon\naccent=red\nfuture=1\ndock_tint_strength=250\n").unwrap();
        assert_eq!((theme.mode, theme.accent, theme.dock_tint_strength), (Mode::System, None, 100));
    }

    #[test]
    fn atlas_theme_painted_surfaces_keep_their_text_readable() {
        assert_eq!(Theme::default().paint(), None);
        for color in [0x000000, 0xFFFFFF, 0x777777, 0xFFEE00, 0x0A0A40, 0x9EC4FF, 0xFF66AA, 0x008000] {
            for surface in [Surface::Solid, Surface::Gradient] {
                let theme = Theme { surface, surface_color: Some(color), surface_depth: 100, ..Theme::default() };
                let paint = theme.paint().unwrap();
                for end in [paint.top, paint.bottom] {
                    assert!(contrast(paint.ink, end) >= 4.5, "{} on {}", hex(paint.ink), hex(end));
                }
            }
        }
        let solid = Theme { surface: Surface::Solid, accent: Some(0x123456), ..Theme::default() }.paint().unwrap();
        assert_eq!((solid.top, solid.bottom), (0x123456, 0x123456));
    }

    #[test]
    fn atlas_theme_colors_stay_readable() {
        for color in [0x000000, 0xFFFFFF, 0xFFEE00, 0x0A0A40, 0x9EC4FF, 0xFF66AA] {
            for background in [0xFFFFFF, 0xF3F3F3, 0x101215, 0x000000] {
                let adjusted = readable(color, background);
                assert!(contrast(adjusted, background) >= 4.5, "{} on {}", hex(color), hex(background));
            }
        }
        assert_eq!(parse_hex("#9ec4ff"), Some(0x9EC4FF));
        assert_eq!(parse_hex("9ec4ff"), None);
    }
}
