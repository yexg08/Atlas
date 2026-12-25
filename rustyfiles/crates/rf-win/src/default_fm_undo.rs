//! The undoing half of the default file manager (`default_fm`): the keys it writes and `disable`, which takes them away again. Its
//! own file, with nothing but the registry crate, so that the Store edition's launcher (crates/rf-launcher, `rustyfiles-open`) can
//! compile it in and undo the registration after the package is gone: an MSIX uninstall runs none of our code, and a folder verb
//! left pointing at a removed program leaves Windows unable to open any folder (notes/design/2026-12-16-store-uninstall-safety.md).

use windows_registry::CURRENT_USER;

pub const CLASSES: &str = r"Software\Classes";
pub const WIN_E_CLSID: &str = r"CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";
/// The Recycle Bin and This PC classes. Their desktop icons run the open verb (issue 2577).
pub const RECYCLE_BIN_CLSID: &str = r"CLSID\{645FF040-5081-101B-9F08-00AA002F954E}";
pub const THIS_PC_CLSID: &str = r"CLSID\{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
/// Shell classes whose open verb points at rustyfiles with a fixed shell name. The app maps
/// each name to its own view.
pub const SHELL_CLASS_VERBS: [(&str, &str); 2] = [
    (RECYCLE_BIN_CLSID, "shell:RecycleBinFolder"),
    (THIS_PC_CLSID, "shell:MyComputerFolder"),
];
/// zip (CompressedFolder) and 7z, rar, tar, gz… (ArchiveFolder): their `open` verbs. Earlier
/// versions pointed these at rustyfiles; no more: "Open with" then merged Windows' own handler
/// ("File Explorer") with ours into one entry with Explorer's name. Ours are removed.
pub const ARCHIVE_VERBS: [&str; 2] = [r"CompressedFolder\shell\open", r"ArchiveFolder\shell\open"];

/// Archive types rustyfiles browses, offered in Windows' Default apps and "Open with". Which
/// app opens them is the user's choice (Windows keeps it signed; no program may set it).
/// (Windows types a file by its last extension: a `.tar.gz` is a `.gz` to it.)
pub const ARCHIVE_EXTS: [&str; 13] = [".zip", ".7z", ".rar", ".tar", ".tgz", ".txz", ".tzst", ".tbz2", ".tbz", ".gz", ".bz2", ".xz", ".zst"];
pub const PROGID: &str = "Atlas.Files.Archive";
/// Name under RegisteredApplications (`ms-settings:defaultapps?registeredAppUser=rustyfiles`).
pub const APP_NAME: &str = "Atlas Files";
pub const APP_KEY: &str = "AtlasFiles";

/// `Software` for `Software\Classes` (tests use a scratch root).
pub fn software_root(classes_root: &str) -> &str {
    classes_root.strip_suffix(r"\Classes").unwrap_or(classes_root)
}

pub fn unregister_app(classes_root: &str) {
    let Ok(base) = CURRENT_USER.create(classes_root) else { return };
    let _ = base.remove_tree(PROGID);
    for e in ARCHIVE_EXTS {
        // (`open` is read-only in windows-registry, so removing a value through it failed silently: issue 2194)
        if let Ok(k) = base.options().read().write().open(format!(r"{e}\OpenWithProgids")) {
            let _ = k.remove_value(PROGID);
        }
    }
    let root = software_root(classes_root);
    let _ = CURRENT_USER.remove_tree(format!(r"{root}\{APP_KEY}"));
    if let Ok(k) = CURRENT_USER.options().read().write().open(format!(r"{root}\RegisteredApplications")) {
        let _ = k.remove_value(APP_NAME);
    }
}

pub fn verb_command(classes_root: &str, verb: &str) -> Option<String> {
    CURRENT_USER.open(format!(r"{classes_root}\{verb}\command")).and_then(|k| k.get_string("")).ok()
}

pub fn command_program(command: &str) -> Option<std::path::PathBuf> {
    let text = command.trim();
    let executable = match text.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => text.split(' ').next()?,
    };
    (!executable.is_empty()).then(|| executable.into())
}

pub fn atlas_command(classes_root: &str, command: &str) -> bool {
    let Some(executable) = command_program(command) else { return false };
    let normalized = executable.to_string_lossy().to_ascii_lowercase();
    if let Some(registered) = verb_command(classes_root, &format!(r"{PROGID}\shell\open"))
        .and_then(|value| command_program(&value))
    {
        if normalized == registered.to_string_lossy().to_ascii_lowercase() { return true; }
    }
    if CURRENT_USER.open(backup_key(classes_root)).and_then(|key| key.get_string("AtlasExecutable"))
        .is_ok_and(|value| normalized == value.to_ascii_lowercase())
    { return true; }
    let Some(program_files) = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles")) else { return false };
    let atlas = std::path::PathBuf::from(program_files).join("Atlas");
    let Some(parent) = executable.parent() else { return false };
    parent.parent().is_some_and(|directory| directory.to_string_lossy().eq_ignore_ascii_case(&atlas.to_string_lossy()))
        && parent.file_name().is_some_and(|name| name.to_string_lossy().starts_with("app-"))
        && executable.file_name().is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("rustyfiles.exe"))
}

pub fn ours(classes_root: &str, verb: &str) -> bool {
    verb_command(classes_root, verb).is_some_and(|value| atlas_command(classes_root, &value))
}

/// Our old archive verb overrides go (another app's own ones stay).
pub fn remove_archive_verbs(classes_root: &str) -> bool {
    let Ok(base) = CURRENT_USER.create(classes_root) else { return false };
    let mut removed = false;
    for v in ARCHIVE_VERBS {
        if ours(classes_root, v) {
            removed |= base.remove_tree(v).is_ok();
        }
    }
    removed
}

/// The classes another program's handler is looked for in, and what the backup calls each one's two values. `Directory` is a
/// folder on a disk; `Drive` is a drive itself, and a program that registers for folders registers for it too (Discord, 2026-12-18:
/// File Pilot's `Drive\shell\open` stayed after `Directory` had been taken over (`default_fm::take_over_folders`), so `D:` and the folders programs open through it
/// still went to an exe that was gone).
pub const HANDLER_CLASSES: [(&str, &str, &str, &str); 2] =
    [("Directory", "ShellDefault", "OpenCommand", "Saved"), ("Drive", "DriveShellDefault", "DriveOpenCommand", "DriveSaved")];

/// Where the other handler's values are kept while ours stand in their place (see [`take_over_folders`]).
pub fn backup_key(classes_root: &str) -> String {
    format!(r"{}\{APP_KEY}\FolderHandlerBackup", software_root(classes_root))
}

/// The program a command line starts: the quoted first part, or up to the first space; `%VARIABLES%` in it are expanded.
pub fn program_of(command: &str) -> Option<std::path::PathBuf> {
    let c = command.trim();
    let p = match c.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => c.split(' ').next()?,
    };
    (!p.is_empty()).then(|| expand_vars(p).into())
}

/// `%NAME%` replaced by the environment variable's value; a name with no value is left as it is. Std only (see the module).
fn expand_vars(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        let Some(len) = rest[start + 1..].find('%') else { break };
        let name = &rest[start + 1..start + 1 + len];
        out.push_str(&rest[..start]);
        match std::env::var(name) {
            Ok(v) if !name.is_empty() => out.push_str(&v),
            _ => out.push_str(&rest[start..start + len + 2]),
        }
        rest = &rest[start + len + 2..];
    }
    out.push_str(rest);
    out
}

/// Whether the program a saved folder command starts is still there. A command whose program is not a full path (`explorer.exe`)
/// cannot be told and counts as there.
pub fn command_still_works(command: &str) -> bool {
    match program_of(command) {
        Some(p) if p.is_absolute() => p.exists(),
        Some(_) => true,
        None => false,
    }
}

/// Puts back what [`take_over_folders`] replaced (nothing when it never ran).
///
/// Only a handler whose program is still on the disk is put back. The other file manager is often uninstalled while ours stands in
/// its place, and its values put back then made Windows start a program that is gone for every folder: Explorer's windows failed
/// and the user had to edit the registry (issue 4454). With the program gone, our values go and Windows' own folder handling takes
/// over, as when there was nothing to give back.
pub fn give_back_folders(classes_root: &str) {
    let backup = CURRENT_USER.open(backup_key(classes_root)).ok();
    for (class, default_name, open_name, saved_name) in HANDLER_CLASSES {
        if !ours(classes_root, &format!(r"{class}\shell\open")) { continue; }
        let saved = backup.as_ref().filter(|key| key.get_string(saved_name).is_ok());
        let mut open = saved.and_then(|key| key.get_string(open_name).ok()).unwrap_or_default();
        // el programa guardado ya no existe (no se devuelve nada y queda el manejo de windows)
        let gone = !open.is_empty() && !command_still_works(&open);
        if gone { open.clear(); }
        if let Ok(base) = CURRENT_USER.create(classes_root) {
            if let Ok(key) = base.create(format!(r"{class}\shell\open\command")) {
                let _ = if open.is_empty() { key.remove_value("") } else { key.set_string("", &open) };
                if key.get_string("DelegateExecute").is_ok_and(|value| value.is_empty()) {
                    if let Some(delegate) = saved.and_then(|backup| backup.get_string(&format!("{saved_name}Delegate")).ok()) {
                        let _ = key.set_string("DelegateExecute", &delegate);
                    } else {
                        let _ = key.remove_value("DelegateExecute");
                    }
                }
            }
            if let Some(saved) = saved
                && let Ok(shell) = base.create(format!(r"{class}\shell"))
                && shell.get_string("").is_ok_and(|value| value == "open")
            {
                let default = if gone { String::new() } else { saved.get_string(default_name).unwrap_or_default() };
                let _ = if default.is_empty() { shell.remove_value("") } else { shell.set_string("", &default) };
            }
        }
    }
    if backup.is_some() { let _ = CURRENT_USER.remove_tree(backup_key(classes_root)); }
}

/// Removes our overrides (the system defaults under HKLM take over again), and gives another program's folder handler back when we
/// had taken its place.
fn restore_setup_registration(classes_root: &str) -> anyhow::Result<()> {
    if classes_root != CLASSES || CURRENT_USER.open(r"Software\Atlas\Integrations")
        .and_then(|key| key.get_string("FilesPrevious")).is_err()
    {
        return Ok(());
    }
    use std::os::windows::process::CommandExt;
    let Some(program_files) = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles")) else {
        anyhow::bail!("Atlas installation directory unavailable");
    };
    let root = std::path::PathBuf::from(program_files).join("Atlas");
    let executable = std::env::current_exe()?;
    let directory = executable.parent().ok_or_else(|| anyhow::anyhow!("Atlas directory unavailable"))?;
    if !directory.parent().is_some_and(|parent| parent.to_string_lossy().eq_ignore_ascii_case(&root.to_string_lossy())) {
        anyhow::bail!("Open the installed Atlas Files to restore this registration");
    }
    let script = directory.join("atlas-integrations.ps1");
    anyhow::ensure!(script.is_file(), "Atlas integration recovery script unavailable");
    let windows = std::env::var_os("SystemRoot").ok_or_else(|| anyhow::anyhow!("Windows directory unavailable"))?;
    let result = std::process::Command::new(std::path::PathBuf::from(windows).join("System32/WindowsPowerShell/v1.0/powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "RemoteSigned", "-File"])
        .arg(script).args(["-Mode", "FilesJournalRestore"]).creation_flags(0x08000000).status()?;
    anyhow::ensure!(result.success(), "Atlas could not restore the previous file manager");
    Ok(())
}
pub fn disable(classes_root: &str) -> anyhow::Result<()> {
    restore_setup_registration(classes_root)?;
    let base = CURRENT_USER.create(classes_root)?;
    for sub in [r"Folder\shell\open", r"Folder\shell\explore"] {
        if ours(classes_root, sub) { let _ = base.remove_tree(sub); }
    }
    let win_e = format!(r"{WIN_E_CLSID}\shell\opennewwindow");
    if ours(classes_root, &win_e) { let _ = base.remove_tree(win_e); }
    // Only our open verbs go. The rest of each class may hold a choice of the user.
    for (clsid, _) in SHELL_CLASS_VERBS {
        if ours(classes_root, &format!(r"{clsid}\shell\open")) {
            let _ = base.remove_tree(format!(r"{clsid}\shell\open"));
        }
    }
    give_back_folders(classes_root);
    remove_archive_verbs(classes_root);
    unregister_app(classes_root);
    Ok(())
}

pub fn is_enabled(classes_root: &str) -> bool {
    ours(classes_root, r"Folder\shell\open")
}
