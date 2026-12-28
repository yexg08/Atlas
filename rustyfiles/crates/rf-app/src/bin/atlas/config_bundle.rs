use serde_json::{Map, Value};
use std::os::windows::fs::MetadataExt;
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_BYTES: u64 = 4 * 1024 * 1024;
const FORMAT: u64 = 1;

fn error(message: &str) -> io::Error {
    io::Error::other(message)
}

fn local_path(path: &Path) -> io::Result<()> {
    if !path.is_absolute() || rf_win::localized::is_network(path) {
        return Err(error("Ruta de configuración no local"));
    }
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(meta) if meta.file_attributes() & 0x400 != 0 => {
                return Err(error("Ruta de configuración redirigida"));
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    local_path(path)?;
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if !file.metadata()?.is_file() {
        return Err(error("Archivo de configuración inválido"));
    }
    let mut bytes = Vec::new();
    Read::by_ref(&mut file)
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(error("Archivo de configuración demasiado grande"));
    }
    Ok(Some(bytes))
}

fn object(bytes: Option<&[u8]>) -> io::Result<Map<String, Value>> {
    match bytes {
        Some(bytes) => serde_json::from_slice(bytes).map_err(io::Error::other),
        None => Ok(Map::new()),
    }
}

fn file_table(bytes: Option<&[u8]>) -> io::Result<toml::Table> {
    match bytes {
        Some(bytes) => toml::from_str(std::str::from_utf8(bytes).map_err(io::Error::other)?)
            .map_err(io::Error::other),
        None => Ok(toml::Table::new()),
    }
}

fn paths() -> io::Result<[PathBuf; 4]> {
    let root = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| error("Perfil de Windows no disponible"))?;
    let system = root.join(atlas_runtime::SYSTEM_ID);
    Ok([
        root.join("Atlas/Files/settings.toml"),
        system.join("settings.json"),
        system.join("preferences.json"),
        root.join("Atlas/clips.toml"),
    ])
}

fn one_of(value: &Value, choices: &[&str]) -> bool {
    value.as_str().is_some_and(|s| choices.contains(&s))
}
fn range(value: &Value, min: u64, max: u64) -> bool {
    value.as_u64().is_some_and(|n| (min..=max).contains(&n))
}
fn locale(value: &Value) -> bool {
    value.as_str().is_some_and(|s| {
        !s.is_empty() && s.len() <= 16 && s.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-')
    })
}

fn allowed(group: &str, key: &str, value: &Value) -> bool {
    match (group, key) {
        ("files", "theme") => one_of(value, &["system", "light", "dark", "black"]),
        ("system", "theme") => one_of(value, &["system", "light", "dark"]),
        ("files" | "system", "language") => locale(value),
        ("files", "default_view") => one_of(
            value,
            &["details", "grid", "columns", "list", "cards", "adaptive"],
        ),
        ("files", "backdrop") => one_of(value, &["mica", "micaalt", "acrylic", "solid", "glass"]),
        ("files", "animations") => one_of(value, &["system", "on", "off"]),
        ("files", "accent_color") => value.as_str().is_some_and(|s| {
            let hex = s.strip_prefix('#').unwrap_or(s);
            s.is_empty() || (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        }),
        ("files", "background_opacity") => value.as_f64().is_some_and(|v| (0.0..=1.0).contains(&v)),
        ("files", "default_row_size" | "default_grid_size") => range(value, 0, 4),
        ("files", "text_percent") => range(value, 50, 200),
        ("files", "hg_frost" | "hg_tint" | "hg_refraction" | "hg_saturation" | "hg_surface") => {
            range(value, 0, 100)
        }
        (
            "files",
            "sidebar_open"
            | "sidebar_rail"
            | "sidebar_compact"
            | "sidebar_medium"
            | "sidebar_extra_compact"
            | "home_split_drives"
            | "home_drives_list"
            | "show_scrollbar"
            | "scrollbar_always"
            | "smooth_scroll"
            | "hg_flat_maximized"
            | "hg_freeze_behind"
            | "accent_active_tab"
            | "accent_address_bar"
            | "accent_commandbar"
            | "preview_open"
            | "preview_details"
            | "toolbar_accent_icons"
            | "toolbar_windows_icons"
            | "sidebar_windows_icons"
            | "menu_windows_icons",
        ) => value.is_boolean(),
        ("system", "closeToTray" | "trayVisible" | "trayCard" | "history") => value.is_boolean(),
        ("preferences", "atlasAppearance.accent") => one_of(
            value,
            &["system", "cyan", "blue", "violet", "coral", "green"],
        ),
        ("preferences", "atlasAppearance.material") => one_of(
            value,
            &[
                "system",
                "solid",
                "black",
                "mica-alt",
                "acrylic",
                "hyperglass",
            ],
        ),
        (
            "preferences",
            "atlasAppearance.backgroundOpacity"
            | "atlasAppearance.surfaceOpacity"
            | "atlasAppearance.glassFrost"
            | "atlasAppearance.glassTint"
            | "atlasAppearance.glassRefraction"
            | "atlasAppearance.glassSaturation",
        ) => range(value, 0, 100),
        ("preferences", "uiScale") => range(value, 80, 150),
        ("preferences", "fontSize") => range(value, 11, 20),
        ("preferences", "atlasAlerts.enabled") => one_of(value, &["on", "off"]),
        (
            "preferences",
            "atlasAlerts.cpu"
            | "atlasAlerts.memory"
            | "atlasAlerts.processCpu"
            | "atlasAlerts.processMemory",
        ) => range(value, 1, 100),
        ("preferences", "atlasAlerts.temperature") => range(value, 30, 110),
        // la carpeta y los juegos anadidos son de cada equipo y el encendido lo decide la persona
        ("clips", "mode") => one_of(value, &["game", "always"]),
        ("clips", "quality") => one_of(value, &["light", "normal", "high"]),
        ("clips", "sounds") => one_of(value, &["all", "voices", "game"]),
        ("clips", "seconds") => range(value, 15, 180),
        ("clips", "limit_gb") => range(value, 1, 500),
        ("clips", "fps") => value.as_u64().is_some_and(|fps| [30, 60, 120].contains(&fps)),
        ("clips", "save_key" | "record_key") => value.as_str().is_some_and(|key| clips_core::hotkey::Hotkey::parse(key).is_some()),
        ("clips", "hevc" | "separate" | "auto_delete" | "on_battery" | "sound" | "notice") => value.is_boolean(),
        _ => false,
    }
}

fn portable(group: &str, values: Map<String, Value>) -> Map<String, Value> {
    values
        .into_iter()
        .filter(|(key, value)| allowed(group, key, value))
        .collect()
}

fn parse_bundle(bytes: &[u8]) -> io::Result<[Map<String, Value>; 4]> {
    let mut root = object(Some(bytes))?;
    if root.remove("atlasConfig").and_then(|v| v.as_u64()) != Some(FORMAT) {
        return Err(error("Formato de Atlas no compatible"));
    }
    let mut sections = [Map::new(), Map::new(), Map::new(), Map::new()];
    for (index, group) in ["files", "system", "preferences", "clips"].into_iter().enumerate() {
        let values = match root.remove(group) {
            Some(Value::Object(values)) => values,
            // las copias de antes de Atlas Clips no traen esta parte
            None if group == "clips" => Map::new(),
            _ => return Err(error("Sección de configuración ausente")),
        };
        if values
            .iter()
            .any(|(key, value)| !allowed(group, key, value))
        {
            return Err(error(
                "El archivo contiene ajustes no admitidos o valores inválidos",
            ));
        }
        sections[index] = values;
    }
    if !root.is_empty() {
        return Err(error("El archivo contiene secciones no admitidas"));
    }
    Ok(sections)
}

fn stamp() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
}

fn staged_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    local_path(path)?;
    let parent = path.parent().ok_or_else(|| error("Directorio inválido"))?;
    fs::create_dir_all(parent)?;
    local_path(path)?;
    let temp = parent.join(format!(".atlas-{}.tmp", stamp()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

pub fn export(path: &Path) -> io::Result<()> {
    let [files, system, prefs, clips] = paths()?;
    let destination = path.parent().ok_or_else(|| error("Directorio inválido"))?;
    if [files.as_path(), system.as_path(), prefs.as_path()]
        .iter()
        .filter_map(|target| target.parent())
        .any(|directory| {
            destination.ancestors().any(|ancestor| {
                ancestor
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&directory.to_string_lossy())
            })
        })
    {
        return Err(error(
            "Elige un destino fuera de los directorios internos de Atlas",
        ));
    }
    let files =
        serde_json::to_value(file_table(read(&files)?.as_deref())?).map_err(io::Error::other)?;
    let system = object(read(&system)?.as_deref())?;
    let mut prefs = object(read(&prefs)?.as_deref())?;
    let prefs = match prefs.remove("values") {
        Some(Value::Object(values)) => values,
        None => Map::new(),
        _ => return Err(error("Preferencias inválidas")),
    };
    let Value::Object(files) = files else {
        return Err(error("Ajustes de archivos inválidos"));
    };
    let mut bundle = serde_json::json!({"atlasConfig": FORMAT, "files": portable("files", files), "system": portable("system", system), "preferences": portable("preferences", prefs)});
    if let Value::Object(clips) = serde_json::to_value(file_table(read(&clips)?.as_deref())?).map_err(io::Error::other)?
        && !clips.is_empty()
    {
        bundle["clips"] = Value::Object(portable("clips", clips));
    }
    let bytes = serde_json::to_vec_pretty(&bundle).map_err(io::Error::other)?;
    staged_write(path, &bytes)
}

/// dias entre dos copias automaticas
const BACKUP_DAYS: u64 = 7;
/// copias que se conservan
const BACKUP_KEEP: usize = 8;
const BACKUP_KEY: &str = r"Software\Atlas\Backup";

/// la carpeta elegida o Documentos (que OneDrive sincroniza si se usa)
fn backup_folder() -> io::Result<PathBuf> {
    let chosen = windows_registry::CURRENT_USER.open(BACKUP_KEY).and_then(|key| key.get_string("Folder")).ok();
    if let Some(folder) = chosen.filter(|folder| !folder.is_empty()) {
        return Ok(PathBuf::from(folder));
    }
    dirs::document_dir()
        .map(|documents| documents.join("Atlas Copias"))
        .ok_or_else(|| error("Carpeta de documentos no disponible"))
}

pub fn set_folder(folder: &Path) -> io::Result<()> {
    local_path(folder)?;
    windows_registry::CURRENT_USER
        .create(BACKUP_KEY)
        .and_then(|key| key.set_string("Folder", folder.to_string_lossy().as_ref()))
        .map_err(io::Error::other)
}

pub fn open_folder() -> io::Result<()> {
    let folder = backup_folder()?;
    fs::create_dir_all(&folder)?;
    let windows = std::env::var_os("SystemRoot").ok_or_else(|| error("Windows no disponible"))?;
    std::process::Command::new(PathBuf::from(windows).join("explorer.exe")).arg(folder).spawn()?;
    Ok(())
}

/// copias automaticas de la mas antigua a la mas reciente (el nombre lleva la fecha)
fn backups(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| is_backup(path))
        .collect();
    found.sort();
    found
}

fn is_backup(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("Atlas-ajustes-") && name.ends_with(".json"))
}

fn due(folder: &Path) -> bool {
    let newest = backups(folder).pop().and_then(|path| fs::metadata(path).ok()).and_then(|meta| meta.modified().ok());
    newest.is_none_or(|at| SystemTime::now().duration_since(at).is_ok_and(|age| age.as_secs() >= BACKUP_DAYS * 86_400))
}

/// guarda una copia si toca (o siempre con `force`) y borra las mas antiguas
pub fn automatic(force: bool) -> io::Result<Option<PathBuf>> {
    let folder = backup_folder()?;
    if !force && !due(&folder) {
        remember();
        return Ok(None);
    }
    fs::create_dir_all(&folder)?;
    let path = folder.join(format!("Atlas-ajustes-{}.json", chrono::Local::now().format("%Y-%m-%d")));
    export(&path)?;
    let all = backups(&folder);
    for old in all.iter().take(all.len().saturating_sub(BACKUP_KEEP)) {
        let _ = fs::remove_file(old);
    }
    remember();
    Ok(Some(path))
}

/// el actualizador lee esta marca para no abrir el centro cada media hora
fn remember() {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let _ = windows_registry::CURRENT_USER.create(BACKUP_KEY).and_then(|key| key.set_string("CheckedAt", now.to_string()));
}

pub fn last_automatic() -> String {
    backup_folder()
        .ok()
        .and_then(|folder| backups(&folder).pop())
        .and_then(|path| path.file_stem().and_then(|stem| stem.to_str()).map(|stem| stem.trim_start_matches("Atlas-ajustes-").to_owned()))
        .unwrap_or_else(|| "Sin copias todavía".into())
}

fn modules_closed() -> io::Result<()> {
    use windows::Win32::{Foundation::CloseHandle, System::Diagnostics::ToolHelp::*};
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map_err(io::Error::other)?;
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if let Err(e) = Process32FirstW(snapshot, &mut entry) {
            let _ = CloseHandle(snapshot);
            return Err(io::Error::other(e));
        }
        let mut more = true;
        let mut found = false;
        while more {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            if [
                "rustyfiles.exe",
                "argus.exe",
                "directlook.exe",
                "rustyfiles-launcher.exe",
            ]
            .iter()
            .any(|exe| name.eq_ignore_ascii_case(exe))
            {
                found = true;
                break;
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        if found {
            Err(error(
                "Cierra Atlas Files, el Dock, DirectLook y Task Manager antes de importar",
            ))
        } else {
            Ok(())
        }
    }
}

pub fn import(path: &Path) -> io::Result<()> {
    let bytes = read(path)?.ok_or_else(|| error("Archivo no encontrado"))?;
    let [files, system, preferences, clips] = parse_bundle(&bytes)?;
    modules_closed()?;
    let paths = paths()?;
    let old = [read(&paths[0])?, read(&paths[1])?, read(&paths[2])?, read(&paths[3])?];
    let with_clips = !clips.is_empty();
    let mut file_settings = file_table(old[0].as_deref())?;
    for (key, value) in files {
        file_settings.insert(key, toml::Value::try_from(value).map_err(io::Error::other)?);
    }
    let mut system_settings = object(old[1].as_deref())?;
    system_settings.extend(system);
    let mut prefs = object(old[2].as_deref())?;
    let mut values = match prefs.remove("values") {
        Some(Value::Object(values)) => values,
        None => Map::new(),
        _ => return Err(error("Preferencias inválidas")),
    };
    values.extend(preferences);
    prefs.insert("values".into(), Value::Object(values));
    let mut clip_settings = file_table(old[3].as_deref())?;
    for (key, value) in clips {
        clip_settings.insert(key, toml::Value::try_from(value).map_err(io::Error::other)?);
    }
    let updated = [
        toml::to_string_pretty(&file_settings)
            .map_err(io::Error::other)?
            .into_bytes(),
        serde_json::to_vec_pretty(&system_settings).map_err(io::Error::other)?,
        serde_json::to_vec_pretty(&prefs).map_err(io::Error::other)?,
        toml::to_string_pretty(&clip_settings).map_err(io::Error::other)?.into_bytes(),
    ];
    let backup = stamp();
    for (path, before) in paths.iter().zip(&old) {
        if let Some(bytes) = before {
            let backup_path = path.with_extension(format!("atlas-backup-{backup}"));
            staged_write(&backup_path, bytes)?;
        }
    }
    for index in 0..if with_clips { 4 } else { 3 } {
        let result = (|| {
            modules_closed()?;
            if read(&paths[index])? != old[index] {
                return Err(error("Los ajustes cambiaron durante la importación"));
            }
            staged_write(&paths[index], &updated[index])
        })();
        if let Err(failure) = result {
            for written in (0..index).rev() {
                if read(&paths[written]).ok().flatten().as_deref()
                    == Some(updated[written].as_slice())
                {
                    if let Some(bytes) = &old[written] {
                        let _ = staged_write(&paths[written], bytes);
                    } else {
                        let _ = fs::remove_file(&paths[written]);
                    }
                }
            }
            return Err(io::Error::other(format!(
                "{failure}. Se conservaron las copias de recuperación de los ajustes anteriores."
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_automatic_copies_are_counted_and_pruned() {
        assert!(is_backup(Path::new(r"C:\x\Atlas-ajustes-2026-12-25.json")));
        assert!(!is_backup(Path::new(r"C:\x\Atlas-configuracion.json")));
        assert!(!is_backup(Path::new(r"C:\x\Atlas-ajustes-2026-12-25.json.bak")));
    }

    #[test]
    fn portable_bundle_rejects_privileges_paths_and_unknown_fields() {
        let mut valid = serde_json::json!({"atlasConfig": 1, "files": {"theme":"dark"}, "system": {"theme":"light"}, "preferences": {"atlasAlerts.cpu": 80}});
        assert!(parse_bundle(&serde_json::to_vec(&valid).unwrap()).is_ok());
        valid["clips"] = serde_json::json!({"seconds": 60, "sounds": "game", "save_key": "Alt+F8"});
        assert!(parse_bundle(&serde_json::to_vec(&valid).unwrap()).is_ok());
        for (key, value) in [("folder", Value::String("C:\\x".into())), ("enabled", Value::Bool(true)), ("microphone", Value::Bool(true)), ("seconds", 900.into())] {
            let mut bad = valid.clone();
            bad["clips"][key] = value;
            assert!(parse_bundle(&serde_json::to_vec(&bad).unwrap()).is_err(), "{key}");
        }
        valid["system"]["kernelSensors"] = Value::Bool(true);
        assert!(parse_bundle(&serde_json::to_vec(&valid).unwrap()).is_err());
        valid["system"]
            .as_object_mut()
            .unwrap()
            .remove("kernelSensors");
        valid["files"]["background_image"] = Value::String("\\\\server\\file.png".into());
        assert!(parse_bundle(&serde_json::to_vec(&valid).unwrap()).is_err());
    }
}
