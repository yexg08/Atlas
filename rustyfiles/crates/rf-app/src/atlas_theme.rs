//! the Atlas look applied with the settings of rustyfiles (only inside an Atlas install)
//!
//! the control center writes the theme and these settings once so the Dock follows the file
//! an open file manager picks up later revisions here and applies them as its own change

use std::sync::atomic::{AtomicU64, Ordering};

use atlas_runtime::theme::{self, Material, Mode, Paint, Theme};

use crate::settings::{BackdropPref, Settings, ThemePref};

/// writes the shared look into the settings of rustyfiles
pub fn apply_to(settings: &mut Settings, shared: &Theme) {
    settings.theme = match shared.mode {
        Mode::System => ThemePref::System,
        Mode::Light => ThemePref::Light,
        Mode::Dark => ThemePref::Dark,
        Mode::Black => ThemePref::Black,
    };
    // empty is the accent of Windows
    settings.accent_color = shared.accent.map(theme::hex).unwrap_or_default();
    settings.backdrop = match shared.material {
        Material::Mica => BackdropPref::Mica,
        Material::Acrylic => BackdropPref::Acrylic,
        Material::Solid => BackdropPref::Solid,
        Material::Glass => BackdropPref::Glass,
    };
    // a theme folder paints over the accent (the folder itself stays where it is)
    settings.theme_folder = String::new();
}

/// the look rustyfiles has now (the starting point before the first Atlas theme so nothing changes unasked)
pub fn from_settings(settings: &Settings) -> Theme {
    Theme {
        mode: match settings.theme {
            ThemePref::System => Mode::System,
            ThemePref::Light => Mode::Light,
            ThemePref::Dark => Mode::Dark,
            ThemePref::Black => Mode::Black,
        },
        accent: theme::parse_hex(&settings.accent_color),
        material: match settings.backdrop {
            BackdropPref::Acrylic => Material::Acrylic,
            BackdropPref::Solid => Material::Solid,
            BackdropPref::Glass => Material::Glass,
            _ => Material::Mica,
        },
        ..Theme::default()
    }
}

/// light or dark as the shared look asks (`None` follows Windows)
pub(crate) fn dark_override() -> Option<bool> {
    if !atlas_runtime::bundled() {
        return None;
    }
    match theme::load()?.mode {
        Mode::System => None,
        Mode::Light => Some(false),
        Mode::Dark | Mode::Black => Some(true),
    }
}

/// the tint of the Dock glass packed in one number (0 means none)
static DOCK_TINT: AtomicU64 = AtomicU64::new(0);
const TINTED: u64 = 1 << 63;

fn packed(shared: Option<&Theme>) -> u64 {
    shared
        .filter(|theme| theme.dock_tint_strength > 0)
        .and_then(|theme| theme.dock_tint.map(|color| TINTED | (u64::from(color) << 8) | u64::from(theme.dock_tint_strength)))
        .unwrap_or(0)
}

fn unpacked(value: u64) -> Option<(u32, f32)> {
    // the glass stays visible even at full strength
    (value & TINTED != 0).then(|| ((value >> 8) as u32 & 0x00FF_FFFF, (value & 0xFF) as f32 / 100.0 * 0.65))
}

/// the colors of the pills packed in one number (0 while they are glass)
static DOCK_SURFACE: AtomicU64 = AtomicU64::new(0);

fn packed_surface(shared: Option<&Theme>) -> u64 {
    shared
        .filter(|theme| theme.surface_dock)
        .and_then(Theme::paint)
        .map_or(0, |paint| {
            let ink = u64::from(paint.ink == 0xFF_FFFF);
            TINTED | (ink << 48) | (u64::from(paint.top) << 24) | u64::from(paint.bottom)
        })
}

fn unpacked_surface(value: u64) -> Option<Paint> {
    (value & TINTED != 0).then(|| Paint {
        top: (value >> 24) as u32 & 0x00FF_FFFF,
        bottom: value as u32 & 0x00FF_FFFF,
        ink: if value & (1 << 48) != 0 { 0xFF_FFFF } else { 0x00_0000 },
    })
}

/// reads the look of the Dock again (it does this when it publishes its colors)
///
/// the number only says that something changed
pub(crate) fn refresh_dock_tint() -> u64 {
    let shared = if atlas_runtime::bundled() { theme::load() } else { None };
    let (tint, surface) = (packed(shared.as_ref()), packed_surface(shared.as_ref()));
    DOCK_TINT.store(tint, Ordering::Relaxed);
    DOCK_SURFACE.store(surface, Ordering::Relaxed);
    tint ^ surface.rotate_left(13)
}

/// color and opacity to paint over an island (a painted pill has its own color and takes none)
pub(crate) fn dock_tint() -> Option<(u32, f32)> {
    if dock_surface().is_some() {
        return None;
    }
    unpacked(DOCK_TINT.load(Ordering::Relaxed))
}

/// colors of the pills of the Dock when they are not glass
pub(crate) fn dock_surface() -> Option<Paint> {
    unpacked_surface(DOCK_SURFACE.load(Ordering::Relaxed))
}

/// saves a theme and writes it into the settings of rustyfiles so the Dock follows at once
pub fn save_everywhere(look: Theme) -> std::io::Result<Theme> {
    let saved = theme::save(look)?;
    if atlas_runtime::bundled() {
        let mut settings = match Settings::load_followed() {
            Some((settings, file)) => {
                Settings::follow_file(file);
                settings
            }
            None => Settings::default(),
        };
        apply_to(&mut settings, &saved);
        settings.save();
    }
    Ok(saved)
}

/// applies every new revision while the file manager runs
pub(crate) fn follow(cx: &mut gpui::App) {
    if !atlas_runtime::bundled() {
        return;
    }
    // what is on disk now was already written into the settings by the control center
    let mut applied = theme::load().map_or(0, |shared| shared.revision);
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
            let Some(shared) = cx.background_executor().spawn(async { theme::load() }).await else { continue };
            if shared.revision == applied {
                continue;
            }
            applied = shared.revision;
            cx.update(|cx| crate::settings::update(cx, |settings| apply_to(settings, &shared)));
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_theme_packs_the_dock_tint() {
        let shared = Theme { dock_tint: Some(0xFF66AA), dock_tint_strength: 100, ..Theme::default() };
        assert_eq!(unpacked(packed(Some(&shared))), Some((0xFF66AA, 0.65)));
        assert_eq!(packed(Some(&Theme::default())), 0);
        assert_eq!(unpacked(packed(None)), None);
    }

    #[test]
    fn atlas_theme_paints_the_pills_only_when_asked() {
        let solid = Theme { surface: theme::Surface::Solid, surface_color: Some(0x8844CC), ..Theme::default() };
        assert_eq!(packed_surface(Some(&solid)), 0);
        let both = Theme { surface_dock: true, ..solid };
        assert_eq!(unpacked_surface(packed_surface(Some(&both))), both.paint());
        let light = Theme { surface_color: Some(0xFFEEAA), ..both };
        assert_eq!(unpacked_surface(packed_surface(Some(&light))), light.paint());
        // glass is never painted
        assert_eq!(packed_surface(Some(&Theme { surface_dock: true, ..Theme::default() })), 0);
    }

    #[test]
    fn atlas_theme_changes_only_the_look() {
        let mut settings = Settings::default();
        let untouched = settings.run_in_background;
        let shared = Theme { mode: Mode::Black, accent: Some(0xFF66AA), material: Material::Glass, ..Theme::default() };
        apply_to(&mut settings, &shared);
        assert!(settings.theme == ThemePref::Black && settings.backdrop == BackdropPref::Glass);
        assert_eq!(settings.accent_color, "#FF66AA");
        assert_eq!(settings.run_in_background, untouched);
        assert_eq!(from_settings(&settings), Theme { dock_tint: None, ..shared });
        apply_to(&mut settings, &Theme::default());
        assert!(settings.accent_color.is_empty() && settings.theme == ThemePref::System);
    }
}
