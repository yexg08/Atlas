//! la biblioteca son los archivos de la carpeta (si se pierde el indice no se pierde nada)

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// la carpeta de lo que no es de un juego conocido
pub const OTHER: &str = "Escritorio";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    pub path: PathBuf,
    pub game: String,
    pub name: String,
    pub size: u64,
    /// segundos desde 1970
    pub saved: u64,
    pub favorite: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

impl Moment {
    /// un nombre que se ordena solo
    pub fn name(&self) -> String {
        format!("{:04}-{:02}-{:02} {:02}-{:02}-{:02}", self.year, self.month, self.day, self.hour, self.minute, self.second)
    }
}

/// un nombre que Windows acepta como carpeta o archivo
pub fn safe_name(name: &str) -> String {
    let clean: String = name.chars().filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')).collect();
    let clean: String = clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
    let clean = clean.trim_matches([' ', '.']).to_string();
    let stem = clean.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
    if reserved { format!("{clean} (juego)") } else { clean }
}

/// un archivo que todavia no existe
pub fn free_path(folder: &Path, name: &str, extension: &str) -> PathBuf {
    let first = folder.join(format!("{name}.{extension}"));
    if !first.exists() {
        return first;
    }
    (2..).map(|number| folder.join(format!("{name} ({number}).{extension}"))).find(|path| !path.exists()).unwrap_or(first)
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Marks {
    favorites: BTreeSet<String>,
}

fn marks_path(home: &Path) -> PathBuf {
    home.join(".atlas-clips.json")
}

fn marks(home: &Path) -> Marks {
    std::fs::read(marks_path(home)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// el nombre de un clip dentro de la biblioteca
fn key(home: &Path, clip: &Path) -> Option<String> {
    Some(clip.strip_prefix(home).ok()?.to_string_lossy().replace('\\', "/").to_lowercase())
}

fn keep(home: &Path, marks: &Marks) -> std::io::Result<()> {
    let path = marks_path(home);
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, serde_json::to_vec_pretty(marks)?)?;
    std::fs::rename(temporary, path)
}

pub fn set_favorite(home: &Path, clip: &Path, on: bool) -> std::io::Result<()> {
    let Some(key) = key(home, clip) else { return Ok(()) };
    let mut marks = marks(home);
    let changed = if on { marks.favorites.insert(key) } else { marks.favorites.remove(&key) };
    if changed { keep(home, &marks) } else { Ok(()) }
}

/// cambia el nombre sin perder si era favorito
pub fn rename(home: &Path, clip: &Path, name: &str) -> std::io::Result<PathBuf> {
    let name = safe_name(name);
    if name.is_empty() {
        return Err(std::io::Error::other("Ese nombre no sirve."));
    }
    let folder = clip.parent().unwrap_or(home);
    let target = folder.join(format!("{name}.mp4"));
    if target == clip {
        return Ok(target);
    }
    // solo cambian mayusculas y es el mismo archivo
    let same = target.to_string_lossy().to_lowercase() == clip.to_string_lossy().to_lowercase();
    if target.exists() && !same {
        return Err(std::io::Error::other("Ya hay un clip con ese nombre."));
    }
    std::fs::rename(clip, &target)?;
    let mut marks = marks(home);
    if key(home, clip).is_some_and(|old| marks.favorites.remove(&old)) {
        marks.favorites.extend(key(home, &target));
        keep(home, &marks)?;
    }
    Ok(target)
}

/// todos los clips con los nuevos primero
pub fn scan(home: &Path) -> Vec<Clip> {
    let marks = marks(home);
    let mut clips = Vec::new();
    let mut look = |folder: &Path, game: &str| {
        let Ok(list) = std::fs::read_dir(folder) else { return };
        for entry in list.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() || !path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("mp4")) {
                continue;
            }
            clips.push(Clip {
                favorite: key(home, &path).is_some_and(|key| marks.favorites.contains(&key)),
                game: game.to_string(),
                name: path.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
                size: meta.len(),
                saved: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH).duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs()),
                path,
            });
        }
    };
    look(home, OTHER);
    for entry in std::fs::read_dir(home).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            look(&entry.path(), &entry.file_name().to_string_lossy());
        }
    }
    clips.sort_by(|a, b| b.saved.cmp(&a.saved).then_with(|| b.name.cmp(&a.name)));
    clips
}

pub fn total(clips: &[Clip]) -> u64 {
    clips.iter().map(|clip| clip.size).sum()
}

/// los mas viejos que habria que quitar para caber (los favoritos y el mas nuevo no se tocan)
pub fn too_many(clips: &[Clip], limit: u64) -> Vec<&Clip> {
    let mut size = total(clips);
    let mut old: Vec<&Clip> = clips.iter().skip(1).filter(|clip| !clip.favorite).collect();
    old.sort_by_key(|clip| clip.saved);
    old.into_iter()
        .take_while(|clip| {
            let over = size > limit;
            if over {
                size -= clip.size;
            }
            over
        })
        .collect()
}

/// si un clip responde a lo que se escribe en la busqueda
pub fn matches(clip: &Clip, words: &str) -> bool {
    let text = format!("{} {}", clip.game, clip.name).to_lowercase();
    words.to_lowercase().split_whitespace().all(|word| text.contains(word))
}

pub fn size_text(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    let mb = bytes as f64 / MB;
    if mb >= 1024.0 { format!("{:.1} GB", mb / 1024.0) } else if mb >= 10.0 { format!("{mb:.0} MB") } else { format!("{mb:.1} MB") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_for_windows() {
        assert_eq!(safe_name("Mi: juego?  "), "Mi juego");
        assert_eq!(safe_name("..\\..\\x"), "x");
        assert_eq!(safe_name("con"), "con (juego)");
        assert_eq!(safe_name("com1.txt"), "com1.txt (juego)");
        assert_eq!(safe_name(" . "), "");
        assert_eq!(safe_name(&"a".repeat(300)).len(), 80);
    }

    #[test]
    fn the_folder_is_the_library() {
        let home = std::env::temp_dir().join(format!("atlas-clips-biblioteca-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("Hades")).unwrap();
        for (name, size) in [("suelto.mp4", 10), ("Hades/uno.mp4", 20), ("Hades/dos.MP4", 30), ("Hades/a.part", 5), ("Hades/nota.txt", 5)] {
            std::fs::write(home.join(name), vec![0; size]).unwrap();
        }
        let clips = scan(&home);
        assert_eq!((clips.len(), total(&clips)), (3, 60));
        set_favorite(&home, &home.join("Hades").join("uno.mp4"), true).unwrap();
        let moved = rename(&home, &home.join("Hades").join("uno.mp4"), "Gran jugada!").unwrap();
        assert!(rename(&home, &moved, "dos").is_err() && rename(&home, &moved, "??").is_err());
        let clips = scan(&home);
        let best = clips.iter().find(|clip| clip.name == "Gran jugada!").unwrap();
        assert!(best.favorite && best.game == "Hades");
        assert!(matches(best, "hades JUGADA") && !matches(best, "roblox"));
        assert_eq!(free_path(&home, "suelto", "mp4"), home.join("suelto (2).mp4"));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn only_old_clips_without_a_star_make_room() {
        let clip = |saved: u64, favorite: bool| Clip { path: PathBuf::new(), game: String::new(), name: saved.to_string(), size: 100, saved, favorite };
        let clips = [clip(9, false), clip(5, false), clip(3, true), clip(2, false), clip(1, false)];
        assert!(too_many(&clips, 500).is_empty());
        assert_eq!(too_many(&clips, 350).iter().map(|c| c.saved).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(too_many(&clips, 0).iter().map(|c| c.saved).collect::<Vec<_>>(), [1, 2, 5]);
    }
}
