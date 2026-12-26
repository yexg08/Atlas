//! decorations over the Dock (the person's own pictures and GIFs)
//!
//! the control center edits `decor.toml` and a separate small process draws it over the islands
//! everything is off until a picture is added and nothing here touches the Dock itself

pub mod art;
pub mod motion;
pub mod pack;
pub mod profiles;
pub mod render;
pub mod widgets;
pub mod zones;
#[cfg(windows)]
pub(crate) mod layer;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// the island a decoration sits on
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Anchor {
    Left,
    #[default]
    Middle,
    Right,
}

/// what an item does over its island
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Behavior {
    #[default]
    Still,
    Walk,
    Sleep,
    /// walks and rests and falls asleep while nobody touches the computer
    Lively,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: u32,
    /// file name inside the Decor folder (never a path) or `mascot.<name>`
    pub file: String,
    pub name: String,
    pub anchor: Anchor,
    /// centre of the picture along the island (0 is its left end and 1 its right end)
    pub x: f32,
    /// how far the bottom of the picture sits above the top of the island (negative overlaps it)
    pub y: i32,
    /// sizes are logical pixels so they follow the scale of the screen
    pub width: u32,
    pub height: u32,
    pub natural_width: u32,
    pub natural_height: u32,
    pub lock_ratio: bool,
    /// height over width held while locked (0 until the first change of size)
    pub ratio: f32,
    pub opacity: u8,
    pub rotation: i32,
    pub flip: bool,
    /// percent of the speed of the animation
    pub speed: u32,
    pub paused: bool,
    pub behavior: Behavior,
}

impl Default for Item {
    fn default() -> Self {
        Self {
            id: 0,
            file: String::new(),
            name: String::new(),
            anchor: Anchor::Middle,
            x: 0.5,
            y: -6,
            width: 64,
            height: 64,
            natural_width: 64,
            natural_height: 64,
            lock_ratio: true,
            ratio: 0.0,
            opacity: 100,
            rotation: 0,
            flip: false,
            speed: 100,
            paused: false,
            behavior: Behavior::Still,
        }
    }
}

pub const SIDE: std::ops::RangeInclusive<u32> = 8..=400;
pub const HEIGHT_ABOVE: std::ops::RangeInclusive<i32> = -120..=200;
pub const MOST_ITEMS: usize = 24;

impl Item {
    /// brings every value into its range (the file can be edited by hand)
    pub fn clamp(&mut self) {
        self.x = if self.x.is_finite() { self.x.clamp(0.0, 1.0) } else { 0.5 };
        self.y = self.y.clamp(*HEIGHT_ABOVE.start(), *HEIGHT_ABOVE.end());
        self.width = self.width.clamp(*SIDE.start(), *SIDE.end());
        self.height = self.height.clamp(*SIDE.start(), *SIDE.end());
        self.ratio = if self.ratio.is_finite() { self.ratio.clamp(0.0, 50.0) } else { 0.0 };
        self.natural_width = self.natural_width.clamp(1, 4096);
        self.natural_height = self.natural_height.clamp(1, 4096);
        self.opacity = self.opacity.clamp(5, 100);
        self.rotation = (self.rotation + 180).rem_euclid(360) - 180;
        self.speed = self.speed.clamp(25, 300);
    }

    /// changes one side (the other follows while the ratio is locked)
    pub fn resize(&mut self, width: Option<u32>, height: Option<u32>) {
        // held from before the drag so rounding does not creep into the shape
        if self.ratio <= 0.0 {
            self.ratio = self.height as f32 / self.width.max(1) as f32;
        }
        let ratio = self.ratio;
        if let Some(width) = width {
            self.width = width.clamp(*SIDE.start(), *SIDE.end());
            if self.lock_ratio {
                self.height = ((self.width as f32 * ratio).round() as u32).clamp(*SIDE.start(), *SIDE.end());
            }
        }
        if let Some(height) = height {
            self.height = height.clamp(*SIDE.start(), *SIDE.end());
            if self.lock_ratio {
                self.width = ((self.height as f32 / ratio.max(0.01)).round() as u32).clamp(*SIDE.start(), *SIDE.end());
            }
        }
        if !self.lock_ratio {
            self.ratio = self.height as f32 / self.width.max(1) as f32;
        }
    }

    /// the picture as it was added (its place on the Dock is kept)
    pub fn reset(&mut self) {
        let (width, height) = fitted(self.natural_width, self.natural_height, 72);
        *self = Self {
            id: self.id,
            file: std::mem::take(&mut self.file),
            name: std::mem::take(&mut self.name),
            anchor: self.anchor,
            x: self.x,
            width,
            height,
            natural_width: self.natural_width,
            natural_height: self.natural_height,
            ..Self::default()
        };
    }
}

/// the size of a picture brought down until its longest side is `most`
pub fn fitted(width: u32, height: u32, most: u32) -> (u32, u32) {
    let longest = width.max(height).max(1);
    let scale = (most as f32 / longest as f32).min(1.0);
    let side = |value: u32| ((value as f32 * scale).round() as u32).clamp(*SIDE.start(), *SIDE.end());
    (side(width), side(height))
}

/// particles falling or floating over the islands
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Particles {
    pub kind: art::Kind,
    /// how many (1 to 100)
    pub amount: u32,
    /// percent of the usual size
    pub size: u32,
    /// `0xRRGGBB` (none keeps the color of the kind)
    pub color: Option<u32>,
}

impl Default for Particles {
    fn default() -> Self {
        Self { kind: art::Kind::None, amount: 30, size: 100, color: None }
    }
}

/// the Spotify widget (drawn by its own process)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Music {
    pub enabled: bool,
    /// bars that move with how loud the music is
    pub bars: bool,
}

impl Default for Music {
    fn default() -> Self {
        Self { enabled: false, bars: true }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Decor {
    pub enabled: bool,
    /// game mode by hand (everything of Atlas over the screen steps aside)
    pub game: bool,
    pub zones: zones::Zones,
    pub widgets: widgets::Widgets,
    pub music: Music,
    pub particles: Particles,
    /// drawn in this order so the last one is in front
    pub items: Vec<Item>,
}

/// only the names this module writes are read back
fn safe_name(file: &str) -> bool {
    let Some((stem, extension)) = file.split_once('.') else { return false };
    if stem == "mascot" {
        return art::MASCOTS.iter().any(|(name, _)| *name == extension);
    }
    stem.len() == 16 && stem.bytes().all(|b| b.is_ascii_hexdigit()) && matches!(extension, "png" | "gif" | "webp" | "jpg")
}

impl Decor {
    pub fn parse(text: &str) -> Option<Self> {
        let mut decor: Self = toml::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        decor.items.retain(|item| safe_name(&item.file));
        decor.items.truncate(MOST_ITEMS);
        decor.items.iter_mut().for_each(Item::clamp);
        decor.zones.gap = decor.zones.gap.min(64);
        decor.widgets.clamp();
        decor.particles.amount = decor.particles.amount.clamp(1, 100);
        decor.particles.size = decor.particles.size.clamp(50, 250);
        decor.particles.color = decor.particles.color.map(|color| color & 0x00FF_FFFF);
        Some(decor)
    }

    pub fn next_id(&self) -> u32 {
        self.items.iter().map(|item| item.id).max().map_or(1, |id| id.saturating_add(1))
    }

    /// a mascot of Atlas walking over the middle island
    pub fn mascot(&self, name: &str) -> Option<Item> {
        let (name, shown) = art::MASCOTS.iter().find(|(known, _)| *known == name)?;
        let (width, height) = art::MASCOT_SIZE;
        Some(Item {
            id: self.next_id(),
            file: format!("mascot.{name}"),
            name: (*shown).into(),
            width,
            height,
            natural_width: width,
            natural_height: height,
            y: -4,
            behavior: Behavior::Lively,
            ..Item::default()
        })
    }

    /// moves an item one step toward the front (`true`) or the back
    pub fn reorder(&mut self, id: u32, front: bool) {
        let Some(at) = self.items.iter().position(|item| item.id == id) else { return };
        let to = if front { (at + 1).min(self.items.len() - 1) } else { at.saturating_sub(1) };
        self.items.swap(at, to);
    }
}

/// `%APPDATA%\Atlas` (`ATLAS_DECOR_DIR` points the tests elsewhere)
fn folder() -> Option<PathBuf> {
    if let Some(folder) = std::env::var_os("ATLAS_DECOR_DIR") {
        return Some(folder.into());
    }
    std::env::var_os("APPDATA").map(|root| PathBuf::from(root).join("Atlas"))
}

pub fn config_path() -> Option<PathBuf> {
    folder().map(|folder| folder.join("decor.toml"))
}

pub fn pictures() -> Option<PathBuf> {
    folder().map(|folder| folder.join("Decor"))
}

pub fn load() -> Decor {
    config_path()
        .filter(|path| std::fs::metadata(path).is_ok_and(|meta| meta.len() <= 256 * 1024))
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| Decor::parse(&text))
        .unwrap_or_default()
}

pub fn save(decor: &Decor) -> Result<(), String> {
    let path = config_path().ok_or("No se encontró la carpeta de Atlas.")?;
    let text = toml::to_string(decor).map_err(|error| error.to_string())?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    // written aside and renamed so the drawing process never reads half a file
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, text).and_then(|()| std::fs::rename(&temporary, &path)).map_err(|error| error.to_string())
}

pub(crate) fn fingerprint(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3))
}

/// copies a picture into the Decor folder once it proves it can be drawn
pub fn import(source: &Path) -> Result<Item, String> {
    let bytes = render::read_limited(source)?;
    let sprite = render::decode(&bytes)?;
    let extension = render::extension(&bytes).ok_or("Ese archivo no es PNG, GIF, WEBP ni JPEG.")?;
    let file = format!("{:016x}.{extension}", fingerprint(&bytes));
    let pictures = pictures().ok_or("No se encontró la carpeta de Atlas.")?;
    std::fs::create_dir_all(&pictures).map_err(|error| error.to_string())?;
    let target = pictures.join(&file);
    if !target.is_file() {
        std::fs::write(&target, &bytes).map_err(|error| error.to_string())?;
    }
    let (width, height) = fitted(sprite.natural.0, sprite.natural.1, 72);
    let name = source.file_stem().map(|name| name.to_string_lossy().chars().take(40).collect()).unwrap_or_default();
    Ok(Item { file, name, width, height, natural_width: sprite.natural.0, natural_height: sprite.natural.1, ..Item::default() })
}

/// there is something to draw over the Dock
pub fn decorated(decor: &Decor) -> bool {
    decor.enabled && (!decor.items.is_empty() || decor.particles.kind != art::Kind::None)
}

/// the helper process has work to do
pub fn wanted(decor: &Decor) -> bool {
    decorated(decor) || decor.zones.enabled || decor.widgets.any() || profiles::any()
}

/// the widget process has work to do
pub fn music_wanted(decor: &Decor) -> bool {
    decor.music.enabled && !decor.game
}

/// one helper process of the Dock
#[cfg(windows)]
struct Helper {
    flag: &'static str,
    wanted: fn(&Decor) -> bool,
    child: Option<(std::process::Child, std::time::Instant)>,
    /// quick failures in a row stop new starts until the file changes
    failures: u32,
    failed_with: Option<std::time::SystemTime>,
}

#[cfg(windows)]
impl Helper {
    fn new(flag: &'static str, wanted: fn(&Decor) -> bool) -> Self {
        Self { flag, wanted, child: None, failures: 0, failed_with: None }
    }

    fn keep(&mut self, decor: &Decor, dock: &str) {
        let ended = match self.child.as_mut() {
            Some((process, started)) => process.try_wait().ok().flatten().map(|status| (status, started.elapsed())),
            None => None,
        };
        if let Some((status, lived)) = ended {
            self.child = None;
            self.failures = if !status.success() && lived.as_secs() < 10 { self.failures + 1 } else { 0 };
        }
        if self.child.is_some() || !(self.wanted)(decor) {
            return;
        }
        let stamp = config_path().and_then(|path| std::fs::metadata(path).ok()).and_then(|meta| meta.modified().ok());
        if self.failures >= 3 && stamp == self.failed_with {
            return;
        }
        self.failed_with = stamp;
        match std::env::current_exe().and_then(|program| std::process::Command::new(program).arg(self.flag).arg(dock).spawn()) {
            Ok(process) => self.child = Some((process, std::time::Instant::now())),
            Err(error) => log::warn!("atlas {}: {error}", self.flag),
        }
    }
}

/// the Dock keeps each helper process only while it has something to draw
#[cfg(windows)]
pub(crate) fn start_for_dock() {
    if !atlas_runtime::bundled() {
        return;
    }
    let dock = std::process::id().to_string();
    std::thread::spawn(move || {
        let mut helpers = [Helper::new("--atlas-decor", wanted), Helper::new("--atlas-widgets", music_wanted)];
        loop {
            let decor = load();
            for helper in &mut helpers {
                helper.keep(&decor, &dock);
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    });
}

/// the drawing process (`--atlas-decor <pid of the Dock>`)
pub fn run(dock: &str) {
    #[cfg(windows)]
    if let Ok(dock) = dock.parse::<u32>() {
        layer::run(dock);
    }
    #[cfg(not(windows))]
    let _ = dock;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u32) -> Item {
        Item { id, file: "0123456789abcdef.gif".into(), ..Item::default() }
    }

    #[test]
    fn atlas_decor_reads_only_safe_values() {
        let decor = Decor { enabled: true, items: vec![item(1)], ..Decor::default() };
        assert_eq!(Decor::parse(&toml::to_string(&decor).unwrap()), Some(decor));
        let hostile = "enabled = true\n[[items]]\nfile = '..\\..\\x.png'\n[[items]]\nfile = '0123456789abcdef.exe'\n[[items]]\nfile = '0123456789abcdef.png'\nx = 9.0\nwidth = 100000\nopacity = 0\nrotation = 540\n";
        let decor = Decor::parse(hostile).unwrap();
        assert_eq!(decor.items.len(), 1);
        let only = &decor.items[0];
        assert_eq!((only.x, only.width, only.opacity, only.rotation), (1.0, 400, 5, -180));
    }

    #[test]
    fn atlas_decor_keeps_the_ratio_while_locked() {
        let mut picture = Item { width: 80, height: 40, ..item(1) };
        picture.resize(Some(100), None);
        assert_eq!((picture.width, picture.height), (100, 50));
        picture.resize(None, Some(25));
        assert_eq!((picture.width, picture.height), (50, 25));
        picture.lock_ratio = false;
        picture.resize(Some(90), None);
        assert_eq!((picture.width, picture.height), (90, 25));
        assert_eq!(fitted(400, 200, 72), (72, 36));
        // a drag to the smallest and back keeps the shape
        let mut dragged = Item { width: 63, height: 60, ..item(1) };
        for width in (8..=63).rev().chain(8..=63) {
            dragged.resize(Some(width), None);
        }
        assert_eq!((dragged.width, dragged.height), (63, 60));
        assert_eq!(fitted(20, 20, 72), (20, 20));
    }

    #[test]
    fn atlas_decor_orders_and_numbers_the_items() {
        let mut decor = Decor { enabled: true, items: vec![item(1), item(2), item(3)], ..Decor::default() };
        assert_eq!(decor.next_id(), 4);
        decor.reorder(1, true);
        assert_eq!(decor.items.iter().map(|i| i.id).collect::<Vec<_>>(), [2, 1, 3]);
        decor.reorder(2, false);
        assert_eq!(decor.items.iter().map(|i| i.id).collect::<Vec<_>>(), [2, 1, 3]);
    }
}
