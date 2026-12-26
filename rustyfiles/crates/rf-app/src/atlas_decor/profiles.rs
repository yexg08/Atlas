//! three saved setups to switch between (theme and decorations and zones and game mode)

use atlas_runtime::theme::Theme;
use serde::{Deserialize, Serialize};

use super::Decor;

pub const NAMES: [&str; 3] = ["Trabajo", "Juego", "Noche"];

#[derive(Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    theme: String,
    decor: String,
}

pub struct Profile {
    pub theme: Option<Theme>,
    pub decor: Decor,
}

fn path(slot: usize) -> Option<std::path::PathBuf> {
    (slot < NAMES.len()).then(|| super::folder().map(|folder| folder.join("Profiles").join(format!("{}.toml", slot + 1))))?
}

fn parse(text: &str) -> Option<Profile> {
    let stored: Stored = toml::from_str(text).ok()?;
    Some(Profile { theme: Theme::parse(&stored.theme), decor: Decor::parse(&stored.decor)? })
}

fn written(theme: Option<&Theme>, decor: &Decor) -> Result<String, String> {
    let stored = Stored {
        theme: theme.map(Theme::to_text).unwrap_or_default(),
        decor: toml::to_string(decor).map_err(|error| error.to_string())?,
    };
    toml::to_string(&stored).map_err(|error| error.to_string())
}

pub fn exists(slot: usize) -> bool {
    path(slot).is_some_and(|path| path.is_file())
}

pub fn any() -> bool {
    (0..NAMES.len()).any(exists)
}

pub fn save(slot: usize, theme: Option<&Theme>, decor: &Decor) -> Result<(), String> {
    let path = path(slot).ok_or("Ese perfil no existe.")?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(path, written(theme, decor)?).map_err(|error| error.to_string())
}

pub fn load(slot: usize) -> Option<Profile> {
    let path = path(slot)?;
    if std::fs::metadata(&path).ok()?.len() > 512 * 1024 {
        return None;
    }
    parse(&std::fs::read_to_string(path).ok()?)
}

/// some saved profile draws this picture
pub fn uses(file: &str) -> bool {
    (0..NAMES.len()).filter_map(load).any(|profile| profile.decor.items.iter().any(|item| item.file == file))
}

pub fn remove(slot: usize) -> Result<(), String> {
    match path(slot).map(std::fs::remove_file) {
        Some(Ok(())) => Ok(()),
        Some(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Some(Err(error)) => Err(error.to_string()),
        None => Err("Ese perfil no existe.".into()),
    }
}

/// puts a profile in place (the theme reaches every program and the helper reads the rest)
pub fn apply(slot: usize) -> Result<(), String> {
    let profile = load(slot).ok_or("Ese perfil aún no está guardado.")?;
    super::save(&profile.decor)?;
    if let Some(theme) = profile.theme {
        crate::atlas_theme::save_everywhere(theme).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_decor_profiles_keep_theme_and_setup() {
        let theme = Theme { accent: Some(0x445566), ..Theme::default() };
        let decor = Decor { game: true, ..Decor::default() };
        let profile = parse(&written(Some(&theme), &decor).unwrap()).unwrap();
        assert_eq!(profile.theme.and_then(|theme| theme.accent), Some(0x445566));
        assert_eq!(profile.decor, decor);
        assert!(parse("decor = 'not = = toml'").is_none());
        assert!(path(9).is_none());
    }
}
