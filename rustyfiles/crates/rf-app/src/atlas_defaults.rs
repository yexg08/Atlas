//! add-ons the person chose to use by default inside Atlas
//!
//! inalterm answers to `cmd` in the address bar and gets a row in the menu of File Explorer
//! hypersnip takes the Print Screen key (nothing changes until asked and everything goes back)

use std::path::{Path, PathBuf};

pub const TERMINAL: &str = "inalterm";
pub const SNIP: &str = "hypersnip";

const STATE: &str = r"Software\Atlas\Defaults";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const KEYBOARD: &str = r"Control Panel\Keyboard";
const PRINT_SCREEN: &str = "PrintScreenKeyForSnippingEnabled";
/// where the menu of File Explorer reads its rows for folders and drives
const VERBS: [&str; 3] = [
    r"Software\Classes\Directory\shell\AtlasInalterm",
    r"Software\Classes\Directory\Background\shell\AtlasInalterm",
    r"Software\Classes\Drive\shell\AtlasInalterm",
];

pub fn offers(id: &str) -> bool {
    atlas_runtime::bundled() && (id == TERMINAL || id == SNIP)
}

/// the question asked once the add-on is installed (title and text)
pub fn question(id: &str) -> Option<(&'static str, &'static str)> {
    match id {
        TERMINAL => Some((
            "¿Usar inalterm por defecto?",
            "Escribir cmd en la barra de direcciones de Atlas Files abrirá inalterm, y el clic derecho del Explorador de Windows tendrá «Abrir en inalterm aquí». Puedes deshacerlo en Funciones, en el centro de control.",
        )),
        SNIP => Some((
            "¿Usar hypersnip para capturar la pantalla?",
            "La tecla Impr Pant abrirá hypersnip en lugar de Recortes y hypersnip arrancará con Windows. Puedes deshacerlo en Funciones, en el centro de control.",
        )),
        _ => None,
    }
}

#[cfg(windows)]
pub fn is_default(id: &str) -> bool {
    windows_registry::CURRENT_USER.open(STATE).and_then(|key| key.get_u32(id)).is_ok_and(|value| value == 1)
}

#[cfg(not(windows))]
pub fn is_default(_: &str) -> bool {
    false
}

/// the command of the menu row (the dot keeps the backslash of a drive root from escaping the quote)
fn menu_command(program: &Path) -> String {
    format!("\"{}\" --cwd \"%V\\.\"", program.display())
}

/// `text` (the settings file of hypersnip) with its hotkey and startup changed and every other key kept
fn with_hotkey(text: &str, hotkey: &str, at_startup: bool) -> Result<String, String> {
    let mut table: toml::Table = if text.trim().is_empty() {
        toml::Table::new()
    } else {
        text.parse().map_err(|error: toml::de::Error| error.to_string())?
    };
    table.insert("hotkey".into(), hotkey.into());
    table.insert("start_with_windows".into(), at_startup.into());
    Ok(table.to_string())
}

fn hypersnip_settings() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|root| PathBuf::from(root).join("hypersnip").join("settings.toml"))
}

/// the hotkey and startup choice hypersnip has now
fn hypersnip_hotkey() -> (String, bool) {
    let table = hypersnip_settings()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|text| text.parse::<toml::Table>().ok())
        .unwrap_or_default();
    (
        table.get("hotkey").and_then(toml::Value::as_str).unwrap_or_default().to_string(),
        table.get("start_with_windows").and_then(toml::Value::as_bool).unwrap_or(false),
    )
}

fn write_hypersnip(hotkey: &str, at_startup: bool) -> Result<(), String> {
    let file = hypersnip_settings().ok_or("No se encontró la carpeta de hypersnip.")?;
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.to_string()),
    };
    let next = with_hotkey(&text, hotkey, at_startup)?;
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    std::fs::write(file, next).map_err(|error| error.to_string())
}

#[cfg(windows)]
fn program(id: &str) -> Result<PathBuf, String> {
    crate::addons::program(id).ok_or_else(|| format!("Instala {id} desde Complementos de Atlas Files."))
}

#[cfg(windows)]
fn add_menu_rows(exe: &Path) -> windows_registry::Result<()> {
    for path in VERBS {
        let key = windows_registry::CURRENT_USER.create(path)?;
        key.set_string("MUIVerb", "Abrir en inalterm aquí")?;
        key.set_string("Icon", format!("\"{}\"", exe.display()))?;
        windows_registry::CURRENT_USER.create(format!(r"{path}\command"))?.set_string("", menu_command(exe))?;
    }
    Ok(())
}

#[cfg(windows)]
fn remove_menu_rows() {
    for path in VERBS {
        let _ = windows_registry::CURRENT_USER.remove_tree(path);
    }
}

/// starts hypersnip without a window so it holds the key
#[cfg(windows)]
fn start_resident(exe: &Path) -> Result<(), String> {
    std::process::Command::new(exe).arg("--resident").spawn().map(drop).map_err(|error| error.to_string())
}

#[cfg(windows)]
fn run_at_sign_in(exe: &Path) -> windows_registry::Result<()> {
    windows_registry::CURRENT_USER.create(RUN)?.set_string(SNIP, format!("\"{}\" --resident", exe.display()))
}

#[cfg(windows)]
fn failed(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// turns a default on or off (blocking so call it off the interface thread)
#[cfg(windows)]
pub fn set_default(id: &str, on: bool) -> Result<(), String> {
    if id != TERMINAL && id != SNIP {
        return Err("Ese complemento no se puede usar por defecto.".into());
    }
    if !on {
        return turn_off(id);
    }
    // nothing is touched unless the program is there
    let exe = program(id)?;
    turn_on(id, &exe).inspect_err(|_| drop(turn_off(id)))
}

#[cfg(windows)]
fn turn_on(id: &str, exe: &Path) -> Result<(), String> {
    use windows_registry::CURRENT_USER;
    let state = CURRENT_USER.create(STATE).map_err(failed)?;
    if id == TERMINAL {
        add_menu_rows(exe).map_err(failed)?;
    } else {
        // what was there is kept once so turning this off gives it back
        if state.get_string("PrintScreenBefore").is_err() {
            let before = CURRENT_USER.open(KEYBOARD).and_then(|key| key.get_u32(PRINT_SCREEN));
            state.set_string("PrintScreenBefore", before.map_or_else(|_| "none".into(), |value| value.to_string())).map_err(failed)?;
            let (hotkey, at_startup) = hypersnip_hotkey();
            state.set_string("HotkeyBefore", hotkey).map_err(failed)?;
            state.set_u32("StartBefore", u32::from(at_startup)).map_err(failed)?;
        }
        write_hypersnip("PrintScreen", true)?;
        CURRENT_USER.create(KEYBOARD).and_then(|key| key.set_u32(PRINT_SCREEN, 0)).map_err(failed)?;
        run_at_sign_in(exe).map_err(failed)?;
        start_resident(exe)?;
    }
    state.set_u32(id, 1).map_err(failed)
}

#[cfg(windows)]
fn turn_off(id: &str) -> Result<(), String> {
    use windows_registry::CURRENT_USER;
    let state = CURRENT_USER.create(STATE).map_err(failed)?;
    if id == TERMINAL {
        remove_menu_rows();
    } else if let Ok(before) = state.get_string("PrintScreenBefore") {
        let at_startup = state.get_u32("StartBefore").is_ok_and(|value| value == 1);
        write_hypersnip(&state.get_string("HotkeyBefore").unwrap_or_default(), at_startup)?;
        if !at_startup {
            if let Ok(run) = CURRENT_USER.create(RUN) {
                let _ = run.remove_value(SNIP);
            }
        }
        let keyboard = CURRENT_USER.create(KEYBOARD).map_err(failed)?;
        match before.parse::<u32>() {
            Ok(value) => keyboard.set_u32(PRINT_SCREEN, value).map_err(failed)?,
            Err(_) => drop(keyboard.remove_value(PRINT_SCREEN)),
        }
        for name in ["PrintScreenBefore", "HotkeyBefore", "StartBefore"] {
            let _ = state.remove_value(name);
        }
    }
    let _ = state.remove_value(id);
    Ok(())
}

#[cfg(not(windows))]
pub fn set_default(_: &str, _: bool) -> Result<(), String> {
    Err("Solo en Windows.".into())
}

/// opens a snip of hypersnip (its toolbar also records short GIFs)
#[cfg(windows)]
pub fn open_snip() -> Result<(), String> {
    std::process::Command::new(program(SNIP)?).arg("--snip").spawn().map(drop).map_err(|error| error.to_string())
}

#[cfg(not(windows))]
pub fn open_snip() -> Result<(), String> {
    Err("Solo en Windows.".into())
}

/// an update moves the add-on to another folder so the paths are written again at start
#[cfg(windows)]
pub(crate) fn resume() {
    if !atlas_runtime::bundled() {
        return;
    }
    std::thread::spawn(|| {
        if is_default(TERMINAL) {
            match program(TERMINAL) {
                Ok(exe) => drop(add_menu_rows(&exe)),
                Err(_) => drop(set_default(TERMINAL, false)),
            }
        }
        if is_default(SNIP) {
            match program(SNIP) {
                Ok(exe) => {
                    let _ = run_at_sign_in(&exe);
                    let _ = start_resident(&exe);
                }
                Err(_) => drop(set_default(SNIP, false)),
            }
        }
    });
}

#[cfg(not(windows))]
pub(crate) fn resume() {}

/// `cmd` typed in the address bar opens the chosen terminal in that folder
pub(crate) fn typed_terminal(text: &str, folder: &Path) -> bool {
    #[cfg(windows)]
    {
        let typed = text.trim();
        if (typed.eq_ignore_ascii_case("cmd") || typed.eq_ignore_ascii_case("cmd.exe")) && is_default(TERMINAL) {
            return program(TERMINAL).is_ok_and(|exe| std::process::Command::new(exe).arg("--cwd").arg(folder).current_dir(folder).spawn().is_ok());
        }
    }
    let _ = (text, folder);
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_theme_defaults_keep_the_other_settings_of_hypersnip() {
        let next = with_hotkey("format = \"png\"\nhotkey = \"\"\nquality = 90\n", "PrintScreen", true).unwrap();
        let table: toml::Table = next.parse().unwrap();
        assert_eq!(table.get("hotkey").and_then(|v| v.as_str()), Some("PrintScreen"));
        assert_eq!(table.get("start_with_windows").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(table.get("format").and_then(|v| v.as_str()), Some("png"));
        assert!(with_hotkey("not = = toml", "", false).is_err());
    }

    #[test]
    fn atlas_theme_defaults_quote_the_menu_command() {
        assert_eq!(menu_command(Path::new(r"C:\a b\inalterm.exe")), "\"C:\\a b\\inalterm.exe\" --cwd \"%V\\.\"");
    }
}
