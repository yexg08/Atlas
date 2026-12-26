//! short notes kept as plain text files in `%APPDATA%\Atlas\Notes`

use std::path::{Path, PathBuf};

pub const MOST_NOTES: usize = 100;
const MOST_BYTES: u64 = 512 * 1024;

pub fn folder() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|root| PathBuf::from(root).join("Atlas").join("Notes"))
}

pub fn file(folder: &Path, id: u32) -> PathBuf {
    folder.join(format!("nota-{id}.txt"))
}

/// what a note is called (its first line with something in it)
pub fn title(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("Nota nueva");
    let short: String = line.chars().take(28).collect();
    if line.chars().count() > 28 { format!("{short}…") } else { short }
}

/// the notes of the folder by number (id and title)
pub fn list(folder: &Path) -> Vec<(u32, String)> {
    let mut notes: Vec<(u32, String)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name().into_string().ok()?;
            let id = name.strip_prefix("nota-")?.strip_suffix(".txt")?.parse().ok()?;
            Some((id, title(&read(folder, id).unwrap_or_default())))
        })
        .collect();
    notes.sort_by_key(|note| note.0);
    notes.truncate(MOST_NOTES);
    notes
}

/// `None` for a note that is missing or too large to edit here (it is never overwritten then)
pub fn read(folder: &Path, id: u32) -> Option<String> {
    let path = file(folder, id);
    if std::fs::metadata(&path).ok()?.len() > MOST_BYTES {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

pub fn write(folder: &Path, id: u32, text: &str) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    let path = file(folder, id);
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, text).and_then(|()| std::fs::rename(&temporary, &path)).map_err(|error| error.to_string())
}

/// an empty note with the next free number
pub fn create(folder: &Path) -> Result<u32, String> {
    let notes = list(folder);
    if notes.len() >= MOST_NOTES {
        return Err("Ya hay demasiadas notas.".into());
    }
    let id = notes.last().map_or(1, |note| note.0 + 1);
    write(folder, id, "").map(|()| id)
}

/// sends the note to the Recycle Bin (it stays where it is if that is not possible)
#[cfg(windows)]
pub fn remove(folder: &Path, id: u32) -> Result<(), String> {
    let path = file(folder, id);
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let tracker = std::sync::Arc::new(rf_win::fileops::Tracker::new(Box::new(|_, _, _| {}), cancel));
    if rf_win::fastrecycle::recycle(std::slice::from_ref(&path), &tracker).is_empty() {
        Ok(())
    } else {
        Err("No se pudo mover la nota a la Papelera.".into())
    }
}

#[cfg(not(windows))]
pub fn remove(_: &Path, _: u32) -> Result<(), String> {
    Err("Solo en Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_notes_are_named_by_their_first_line() {
        assert_eq!(title(""), "Nota nueva");
        assert_eq!(title("\n  compras  \nleche"), "compras");
        assert_eq!(title(&"a".repeat(40)), format!("{}…", "a".repeat(28)));
    }

    #[test]
    fn atlas_notes_are_written_and_listed() {
        let folder = std::env::temp_dir().join(format!("atlas-notes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(create(&folder), Ok(1));
        write(&folder, 1, "uno").unwrap();
        assert_eq!(create(&folder), Ok(2));
        assert_eq!(list(&folder), [(1, "uno".to_string()), (2, "Nota nueva".to_string())]);
        assert_eq!(read(&folder, 1).as_deref(), Some("uno"));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
