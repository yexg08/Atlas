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

fn paths() -> io::Result<[PathBuf; 3]> {
    let root = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| error("Perfil de Windows no disponible"))?;
    let system = root.join(atlas_runtime::SYSTEM_ID);
    Ok([
        root.join("Atlas/Files/settings.toml"),
        system.join("settings.json"),
        system.join("preferences.json"),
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
        _ => false,
    }
}

fn portable(group: &str, values: Map<String, Value>) -> Map<String, Value> {
    values
        .into_iter()
        .filter(|(key, value)| allowed(group, key, value))
        .collect()
}

fn parse_bundle(bytes: &[u8]) -> io::Result<[Map<String, Value>; 3]> {
    let mut root = object(Some(bytes))?;
    if root.remove("atlasConfig").and_then(|v| v.as_u64()) != Some(FORMAT) {
        return Err(error("Formato de Atlas no compatible"));
    }
    let mut sections = [Map::new(), Map::new(), Map::new()];
    for (index, group) in ["files", "system", "preferences"].into_iter().enumerate() {
        let Some(Value::Object(values)) = root.remove(group) else {
            return Err(error("Sección de configuración ausente"));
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
    let [files, system, prefs] = paths()?;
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
    let bundle = serde_json::json!({"atlasConfig": FORMAT, "files": portable("files", files), "system": portable("system", system), "preferences": portable("preferences", prefs)});
    let bytes = serde_json::to_vec_pretty(&bundle).map_err(io::Error::other)?;
    staged_write(path, &bytes)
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
    let [files, system, preferences] = parse_bundle(&bytes)?;
    modules_closed()?;
    let paths = paths()?;
    let old = [read(&paths[0])?, read(&paths[1])?, read(&paths[2])?];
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
    let updated = [
        toml::to_string_pretty(&file_settings)
            .map_err(io::Error::other)?
            .into_bytes(),
        serde_json::to_vec_pretty(&system_settings).map_err(io::Error::other)?,
        serde_json::to_vec_pretty(&prefs).map_err(io::Error::other)?,
    ];
    let backup = stamp();
    for (path, before) in paths.iter().zip(&old) {
        if let Some(bytes) = before {
            let backup_path = path.with_extension(format!("atlas-backup-{backup}"));
            staged_write(&backup_path, bytes)?;
        }
    }
    for index in 0..paths.len() {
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
    fn portable_bundle_rejects_privileges_paths_and_unknown_fields() {
        let mut valid = serde_json::json!({"atlasConfig": 1, "files": {"theme":"dark"}, "system": {"theme":"light"}, "preferences": {"atlasAlerts.cpu": 80}});
        assert!(parse_bundle(&serde_json::to_vec(&valid).unwrap()).is_ok());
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
