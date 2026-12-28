//! los ajustes que comparten el centro la biblioteca y el grabador

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::hotkey::Hotkey;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// solo mientras hay un juego delante
    #[default]
    Game,
    Always,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Light,
    #[default]
    Normal,
    High,
}

impl Quality {
    pub const SHOWN: [(Quality, &'static str); 3] = [(Quality::Light, "Ligera"), (Quality::Normal, "Normal"), (Quality::High, "Alta")];

    /// lo mas alto que queda la imagen
    pub fn height(self) -> u32 {
        match self {
            Self::Light => 720,
            Self::Normal | Self::High => 1080,
        }
    }

    /// bits por segundo a sesenta fotogramas en H.264
    fn bits(self) -> u32 {
        match self {
            Self::Light => 8_000_000,
            Self::Normal => 20_000_000,
            Self::High => 35_000_000,
        }
    }
}

/// lo que se oye en los clips (el microfono se elige aparte)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sounds {
    /// todo lo que suena en el equipo
    #[default]
    All,
    /// el juego y las voces del chat
    Voices,
    /// el juego y nada mas
    Game,
}

/// un juego que la persona anadio o renombro
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnGame {
    /// nombre del programa (nunca una ruta)
    pub exe: String,
    pub name: String,
    /// no es un juego aunque lo parezca
    #[serde(default)]
    pub never: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    pub mode: Mode,
    pub seconds: u32,
    pub quality: Quality,
    pub fps: u32,
    pub hevc: bool,
    pub sounds: Sounds,
    pub microphone: bool,
    /// una pista para el juego otra para el chat y otra para el microfono
    pub separate: bool,
    /// programa del chat de voz
    pub chat: String,
    pub save_key: String,
    pub record_key: String,
    pub folder: Option<PathBuf>,
    pub limit_gb: u32,
    pub auto_delete: bool,
    pub on_battery: bool,
    pub sound: bool,
    pub notice: bool,
    /// ensenar en Discord el juego que se esta clipeando
    pub discord: bool,
    pub games: Vec<OwnGame>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: Mode::Game,
            seconds: 30,
            quality: Quality::Normal,
            fps: 60,
            hevc: false,
            sounds: Sounds::All,
            microphone: false,
            separate: true,
            chat: "Discord.exe".into(),
            save_key: "Alt+F8".into(),
            record_key: "Alt+F7".into(),
            folder: None,
            limit_gb: 10,
            auto_delete: false,
            on_battery: false,
            sound: true,
            notice: true,
            discord: false,
            games: Vec::new(),
        }
    }
}

pub const SECONDS: std::ops::RangeInclusive<u32> = 15..=180;
pub const LIMIT_GB: std::ops::RangeInclusive<u32> = 1..=500;
pub const FPS: [u32; 3] = [30, 60, 120];

/// un nombre de programa sin carpetas
fn program(name: &str) -> String {
    name.rsplit(['\\', '/']).next().unwrap_or_default().trim().chars().filter(|c| !c.is_control()).take(120).collect()
}

impl Settings {
    /// deja cada valor dentro de lo posible (el archivo se puede editar a mano)
    pub fn clamp(&mut self) {
        self.seconds = self.seconds.clamp(*SECONDS.start(), *SECONDS.end());
        self.limit_gb = self.limit_gb.clamp(*LIMIT_GB.start(), *LIMIT_GB.end());
        if !FPS.contains(&self.fps) {
            self.fps = 60;
        }
        let usual = Settings::default();
        self.save_key = Hotkey::parse(&self.save_key).map_or(usual.save_key, |key| key.text());
        self.record_key = Hotkey::parse(&self.record_key).map_or(usual.record_key, |key| key.text());
        self.chat = program(&self.chat);
        self.folder = self.folder.take().filter(|folder| folder.is_absolute());
        for game in &mut self.games {
            game.exe = program(&game.exe);
            game.name = crate::library::safe_name(&game.name);
        }
        self.games.retain(|game| !game.exe.is_empty() && (game.never || !game.name.is_empty()));
        self.games.truncate(500);
    }

    pub fn parse(text: &str) -> Option<Settings> {
        let mut settings: Settings = toml::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        settings.clamp();
        Some(settings)
    }

    /// bits por segundo del video
    pub fn bits(&self) -> u32 {
        let base = u64::from(self.quality.bits());
        let paced = match self.fps {
            30 => base * 7 / 10,
            120 => base * 3 / 2,
            _ => base,
        };
        // HEVC se ve igual con menos
        (if self.hevc { paced * 7 / 10 } else { paced }) as u32
    }

    /// lo que ocupa el bufer mas o menos
    pub fn memory(&self) -> u64 {
        let tracks = if self.separate { 4 } else { 1 };
        (u64::from(self.bits()) + tracks * 192_000) / 8 * u64::from(self.seconds + 1)
    }

    /// tamano de la imagen para una pantalla (nunca mas grande y siempre par)
    pub fn picture(&self, width: u32, height: u32) -> (u32, u32) {
        let (width, height) = (width.max(2), height.max(2));
        let tall = self.quality.height().min(height);
        let wide = (u64::from(width) * u64::from(tall) / u64::from(height)) as u32;
        // muy ancha se limita por el lado largo
        let (wide, tall) = if wide > 2560 { (2560, (u64::from(height) * 2560 / u64::from(width)) as u32) } else { (wide, tall) };
        ((wide / 2 * 2).max(128), (tall / 2 * 2).max(128))
    }

    /// la carpeta de los clips (`videos` es la de Windows)
    pub fn home(&self, videos: &Path) -> PathBuf {
        self.folder.clone().unwrap_or_else(|| videos.join("Atlas Clips"))
    }
}

/// `%APPDATA%\Atlas` (`ATLAS_CLIPS_DIR` lleva las pruebas a otro sitio)
pub fn folder() -> Option<PathBuf> {
    if let Some(folder) = std::env::var_os("ATLAS_CLIPS_DIR") {
        return Some(folder.into());
    }
    std::env::var_os("APPDATA").map(|root| PathBuf::from(root).join("Atlas"))
}

pub fn path() -> Option<PathBuf> {
    folder().map(|folder| folder.join("clips.toml"))
}

pub fn load() -> Settings {
    path()
        .filter(|path| std::fs::metadata(path).is_ok_and(|meta| meta.len() <= 256 * 1024))
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| Settings::parse(&text))
        .unwrap_or_default()
}

pub fn save(settings: &Settings) -> Result<(), String> {
    let path = path().ok_or("No se encontró la carpeta de Atlas.")?;
    let mut settings = settings.clone();
    settings.clamp();
    let text = toml::to_string(&settings).map_err(|error| error.to_string())?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    // aparte y con cambio de nombre para que nadie lea medio archivo
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, text).and_then(|()| std::fs::rename(&temporary, &path)).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strange_values_come_back_to_their_range() {
        let settings = Settings::parse("enabled = true\nseconds = 9000\nfps = 7\nsave_key = 'nada'\nchat = 'C:\\x\\Discord.exe'\nfolder = 'relativa'\nlimit_gb = 0\n[[games]]\nexe = 'C:\\a\\juego.exe'\nname = 'Mi: juego?'\n[[games]]\nexe = ''\nname = 'x'\n").unwrap();
        assert!(settings.enabled);
        assert_eq!((settings.seconds, settings.fps, settings.limit_gb), (180, 60, 1));
        assert_eq!((settings.save_key.as_str(), settings.chat.as_str()), ("Alt+F8", "Discord.exe"));
        assert_eq!(settings.folder, None);
        assert_eq!(settings.games, [OwnGame { exe: "juego.exe".into(), name: "Mi juego".into(), never: false }]);
        assert_eq!(Settings::parse(&toml::to_string(&settings).unwrap()), Some(settings));
        assert_eq!(Settings::parse(""), Some(Settings::default()));
        // los ajustes de antes de esta opcion siguen igual
        assert_eq!(Settings::parse("seconds = 30").unwrap().sounds, Sounds::All);
        assert_eq!(Settings::parse("sounds = 'game'").unwrap().sounds, Sounds::Game);
    }

    #[test]
    fn the_picture_keeps_its_shape() {
        let normal = Settings::default();
        assert_eq!(normal.picture(1920, 1080), (1920, 1080));
        assert_eq!(normal.picture(2560, 1440), (1920, 1080));
        assert_eq!(normal.picture(1366, 768), (1366, 768));
        assert_eq!(normal.picture(3440, 1440), (2560, 1070));
        assert_eq!(normal.picture(0, 0), (128, 128));
        let light = Settings { quality: Quality::Light, ..Settings::default() };
        assert_eq!(light.picture(1920, 1080), (1280, 720));
        // treinta segundos normales caben de sobra en lo prometido
        assert!(normal.memory() < 90_000_000);
    }
}
