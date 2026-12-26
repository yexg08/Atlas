//! the programs installed on this computer and how each one is removed
//!
//! every program runs its own uninstaller and never in silence
//! the only thing Atlas moves is the folder a program says was its own (to the Recycle Bin and after asking)

use std::path::{Component, Path, PathBuf};

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL_32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";

/// what the registry says about one entry
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    /// which hive and view it came from
    pub view: u8,
    pub key: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub uninstall: String,
    pub location: String,
    pub size_kb: u32,
    pub system_component: bool,
    pub has_parent: bool,
    pub release_type: String,
    pub windows_installer: bool,
}

/// the program and the words that remove it
#[derive(Clone, Debug, PartialEq)]
pub struct Launch {
    pub program: PathBuf,
    pub arguments: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub view: u8,
    pub key: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub size_kb: u32,
    pub location: Option<PathBuf>,
    pub launch: Launch,
    /// the full name of a Store package (removed by Windows and not by a program of its own)
    pub package: Option<String>,
}

/// `%NAME%` replaced with its value (what `lookup` does not know stays as written)
fn expand(text: &str, lookup: &dyn Fn(&str) -> Option<String>) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        let (before, after) = rest.split_at(start);
        result.push_str(before);
        match after[1..].find('%') {
            Some(end) => {
                let name = &after[1..=end];
                match lookup(name) {
                    Some(value) => result.push_str(&value),
                    None => result.push_str(&after[..end + 2]),
                }
                rest = &after[end + 2..];
            }
            None => {
                result.push_str(after);
                rest = "";
            }
        }
    }
    result.push_str(rest);
    result
}

/// the program of a command line and the rest of it (`None` unless the program is a full path)
pub fn split_command(line: &str) -> Option<Launch> {
    let line = line.trim();
    let (program, arguments) = if let Some(quoted) = line.strip_prefix('"') {
        quoted.split_once('"')?
    } else {
        // without quotes the program ends at the first `.exe` followed by a space or nothing
        let lower = line.to_ascii_lowercase();
        let end = lower.match_indices(".exe").map(|(at, _)| at + 4).find(|&end| lower[end..].chars().next().is_none_or(char::is_whitespace))?;
        line.split_at(end)
    };
    let program = PathBuf::from(program.trim());
    let text = program.to_string_lossy();
    let full = text.len() > 3 && text.as_bytes()[0].is_ascii_alphabetic() && &text[1..3] == ":\\";
    full.then(|| Launch { program, arguments: arguments.trim().to_string() })
}

/// the two tools of Windows that entries name without a path (each one resolved to where Windows keeps it)
fn known_tool(line: &str, system32: &Path, lookup: &dyn Fn(&str) -> Option<String>) -> Option<Launch> {
    let line = line.trim();
    let (name, arguments) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let program = match name.to_ascii_lowercase().as_str() {
        "msiexec" | "msiexec.exe" => system32.join("msiexec.exe"),
        "winget" | "winget.exe" => PathBuf::from(lookup("LOCALAPPDATA")?).join("Microsoft").join("WindowsApps").join("winget.exe"),
        _ => return None,
    };
    Some(Launch { program, arguments: arguments.trim().to_string() })
}

fn is_guid(text: &str) -> bool {
    text.len() == 38
        && text.starts_with('{')
        && text.ends_with('}')
        && text[1..37].chars().enumerate().all(|(at, c)| if matches!(at, 8 | 13 | 18 | 23) { c == '-' } else { c.is_ascii_hexdigit() })
}

/// the entry as a program a person can remove (`None` for parts and updates and Atlas itself)
pub fn program_of(entry: &Entry, system32: &Path, lookup: &dyn Fn(&str) -> Option<String>) -> Option<Program> {
    let name = entry.name.trim();
    let release = entry.release_type.to_ascii_lowercase();
    if name.is_empty() || entry.system_component || entry.has_parent || release.contains("update") || release.contains("hotfix") || entry.key.eq_ignore_ascii_case("Atlas") {
        return None;
    }
    let launch = if entry.windows_installer && is_guid(&entry.key) {
        Launch { program: system32.join("msiexec.exe"), arguments: format!("/X{}", entry.key) }
    } else {
        let line = expand(&entry.uninstall, lookup);
        split_command(&line).or_else(|| known_tool(&line, system32, lookup))?
    };
    let location = expand(entry.location.trim().trim_matches('"'), lookup);
    Some(Program {
        view: entry.view,
        key: entry.key.clone(),
        name: name.to_string(),
        version: entry.version.trim().to_string(),
        publisher: entry.publisher.trim().to_string(),
        size_kb: entry.size_kb,
        location: (!location.trim().is_empty()).then(|| PathBuf::from(location.trim_end_matches('\\'))),
        launch,
        package: None,
    })
}

/// what Windows says about a Store package
#[derive(Clone, Debug, Default)]
pub struct Package {
    pub full_name: String,
    pub name: String,
    pub display: String,
    pub publisher: String,
    pub version: String,
    /// shared pieces and translations and parts of Windows
    pub framework: bool,
    pub resource: bool,
    pub system: bool,
}

/// pieces that other apps or Windows itself need even though Windows would let them go
fn needed(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    const STARTS: [&str; 12] = [
        "microsoft.windowsstore", "microsoft.desktopappinstaller", "microsoft.storepurchaseapp", "microsoft.sechealthui", "microsoft.gamingservices",
        "microsoft.xboxidentityprovider", "microsoft.xboxspeechtotextoverlay", "microsoft.xbox.tcui", "microsoft.widgetsplatformruntime",
        "microsoft.applicationcompatibilityenhancements", "microsoft.languageexperiencepack", "microsoftwindows.",
    ];
    // codecs and runtimes come with many names
    STARTS.iter().any(|start| name.starts_with(start)) || name.contains("winappruntime") || (name.starts_with("microsoft.") && name.contains("extension"))
}

/// the package as an app a person can remove
pub fn app_of(package: &Package) -> Option<Program> {
    if package.framework || package.resource || package.system || package.full_name.is_empty() || needed(&package.name) {
        return None;
    }
    let shown = package.display.trim();
    let name = if shown.is_empty() || shown.starts_with("ms-resource:") { package.name.trim() } else { shown };
    (!name.is_empty()).then(|| Program {
        view: 3,
        key: package.full_name.clone(),
        name: name.to_string(),
        version: package.version.clone(),
        publisher: package.publisher.trim().to_string(),
        size_kb: 0,
        location: None,
        launch: Launch { program: PathBuf::new(), arguments: String::new() },
        package: Some(package.full_name.clone()),
    })
}

/// the Store apps of this person
#[cfg(windows)]
fn store_apps() -> windows::core::Result<Vec<Program>> {
    use windows::ApplicationModel::PackageSignatureKind;
    use windows::Management::Deployment::PackageManager;
    use windows::core::HSTRING;
    let mut apps = Vec::new();
    // an empty user is the current one
    for package in PackageManager::new()?.FindPackagesByUserSecurityId(&HSTRING::new())? {
        let Ok(id) = package.Id() else { continue };
        let text = |value: windows::core::Result<HSTRING>| value.map(|value| value.to_string()).unwrap_or_default();
        let version = id.Version().map(|v| format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision)).unwrap_or_default();
        apps.extend(app_of(&Package {
            full_name: text(id.FullName()),
            name: text(id.Name()),
            display: text(package.DisplayName()),
            publisher: text(package.PublisherDisplayName()),
            version,
            framework: package.IsFramework().unwrap_or(true),
            resource: package.IsResourcePackage().unwrap_or(true),
            // an app whose signature cannot be read is left alone
            system: package.SignatureKind().map_or(true, |kind| kind == PackageSignatureKind::System),
        }));
    }
    Ok(apps)
}

/// the programs of the entries without repeats and ordered by name
pub fn listed(entries: &[Entry], system32: &Path, lookup: &dyn Fn(&str) -> Option<String>) -> Vec<Program> {
    let mut programs: Vec<Program> = entries.iter().filter_map(|entry| program_of(entry, system32, lookup)).collect();
    programs.sort_by_key(|program| (program.name.to_lowercase(), program.version.clone()));
    programs.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name) && a.version == b.version);
    programs
}

fn parts(path: &Path) -> Vec<String> {
    path.components().filter(|part| !matches!(part, Component::RootDir)).map(|part| part.as_os_str().to_string_lossy().to_lowercase()).collect()
}

/// whether a folder a removed program left behind may be offered for the Recycle Bin
///
/// `roots` are the places programs live in and `others` the folders of the programs still installed
pub fn safe_leftover(folder: &Path, roots: &[PathBuf], others: &[PathBuf]) -> bool {
    if folder.components().any(|part| matches!(part, Component::ParentDir | Component::CurDir)) {
        return false;
    }
    let own = parts(folder);
    let inside = roots.iter().filter_map(|root| {
        let root = parts(root);
        (root.len() >= 2 && own.len() > root.len() && own.starts_with(&root)).then(|| own[root.len()..].to_vec())
    });
    // the deepest root wins so `AppData\Local\Programs\x` is judged from the nearest one
    let Some(below) = inside.min_by_key(Vec::len) else { return false };
    let first = below[0].as_str();
    let shared = ["microsoft", "common files", "windowsapps", "windows", "windows nt", "package cache", "packages", "temp", "dotnet", "reference assemblies"];
    if shared.contains(&first) || first.starts_with("windows ") || first.starts_with("atlas") {
        return false;
    }
    // the shared folder of programs installed for one person is not a program
    if below.len() == 1 && first == "programs" {
        return false;
    }
    !others.iter().any(|other| parts(other).starts_with(&own))
}

#[cfg(windows)]
fn variable(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

#[cfg(windows)]
fn read_view(view: u8, root: &windows_registry::Key, path: &str, entries: &mut Vec<Entry>) {
    let Ok(list) = root.open(path) else { return };
    let Ok(names) = list.keys() else { return };
    for name in names {
        let Ok(key) = list.open(&name) else { continue };
        let text = |value: &str| key.get_string(value).unwrap_or_default();
        let number = |value: &str| key.get_u32(value).unwrap_or_default();
        entries.push(Entry {
            view,
            key: name,
            name: text("DisplayName"),
            version: text("DisplayVersion"),
            publisher: text("Publisher"),
            uninstall: text("UninstallString"),
            location: text("InstallLocation"),
            size_kb: number("EstimatedSize"),
            system_component: number("SystemComponent") == 1,
            has_parent: !text("ParentKeyName").is_empty() || !text("ParentDisplayName").is_empty(),
            release_type: text("ReleaseType"),
            windows_installer: number("WindowsInstaller") == 1,
        });
    }
}

/// every program installed for the computer and for this person (blocking)
#[cfg(windows)]
pub fn installed() -> Vec<Program> {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
    let mut entries = Vec::new();
    read_view(0, LOCAL_MACHINE, UNINSTALL, &mut entries);
    read_view(1, LOCAL_MACHINE, UNINSTALL_32, &mut entries);
    read_view(2, CURRENT_USER, UNINSTALL, &mut entries);
    let system32 = variable("SystemRoot").map(|root| PathBuf::from(root).join("System32")).unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32"));
    let mut programs = listed(&entries, &system32, &variable);
    programs.extend(store_apps().unwrap_or_default());
    programs.sort_by_key(|program| (program.name.to_lowercase(), program.version.clone()));
    programs
}

/// removes a Store app (blocking until Windows is done)
#[cfg(windows)]
pub fn remove_app(full_name: &str) -> Result<(), String> {
    use windows::Management::Deployment::PackageManager;
    let failed = |error: windows::core::Error| format!("Windows no pudo quitar la app. {}", error.message());
    PackageManager::new()
        .and_then(|manager| manager.RemovePackageAsync(&windows::core::HSTRING::from(full_name)))
        .and_then(|removal| removal.join())
        .map(drop)
        .map_err(failed)
}

#[cfg(not(windows))]
pub fn remove_app(_: &str) -> Result<(), String> {
    Err("Solo en Windows.".into())
}

#[cfg(not(windows))]
pub fn installed() -> Vec<Program> {
    Vec::new()
}

/// whether that one entry is still there (cheap enough to ask every few seconds)
#[cfg(windows)]
pub fn present(program: &Program) -> bool {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
    if let Some(full_name) = &program.package {
        use windows::Management::Deployment::PackageManager;
        use windows::core::HSTRING;
        // when Windows cannot say it counts as still there
        return PackageManager::new()
            .and_then(|manager| manager.FindPackageByUserSecurityIdPackageFullName(&HSTRING::new(), &HSTRING::from(full_name)))
            .map_or_else(|error| error.code().is_err(), |_| true);
    }
    let (root, path) = match program.view {
        0 => (LOCAL_MACHINE, UNINSTALL),
        1 => (LOCAL_MACHINE, UNINSTALL_32),
        _ => (CURRENT_USER, UNINSTALL),
    };
    root.open(format!(r"{path}\{}", program.key)).is_ok()
}

#[cfg(not(windows))]
pub fn present(_: &Program) -> bool {
    true
}

/// opens the uninstaller of the program as it is registered (Windows asks for permission if it needs it)
#[cfg(windows)]
pub fn uninstall(launch: &Launch) -> Result<(), String> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};
    // (winget is a store alias that does not read as an ordinary file)
    if std::fs::symlink_metadata(&launch.program).is_err() {
        return Err("El desinstalador de este programa ya no existe.".into());
    }
    let wide = |text: &std::ffi::OsStr| {
        use std::os::windows::ffi::OsStrExt;
        text.encode_wide().chain(Some(0)).collect::<Vec<u16>>()
    };
    let program = wide(launch.program.as_os_str());
    let arguments = wide(std::ffi::OsStr::new(&launch.arguments));
    let folder = launch.program.parent().map(|folder| wide(folder.as_os_str()));
    let started = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(program.as_ptr()),
            PCWSTR(arguments.as_ptr()),
            folder.as_ref().map_or(PCWSTR::null(), |folder| PCWSTR(folder.as_ptr())),
            SW_SHOWNORMAL,
        )
    };
    if started.0 as usize > 32 { Ok(()) } else { Err("No se abrió el desinstalador (puede que se cancelara el permiso).".into()) }
}

#[cfg(not(windows))]
pub fn uninstall(_: &Launch) -> Result<(), String> {
    Err("Solo en Windows.".into())
}

/// the folder a removed program left and that may be offered (`None` if there is nothing safe to offer)
#[cfg(windows)]
pub fn leftover(removed: &Program, still_installed: &[Program]) -> Option<PathBuf> {
    let folder = removed.location.clone()?;
    let roots: Vec<PathBuf> = ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA", "APPDATA", "ProgramData"]
        .into_iter()
        .filter_map(|name| variable(name).map(PathBuf::from))
        .collect();
    let others: Vec<PathBuf> = still_installed.iter().filter_map(|program| program.location.clone()).collect();
    let real = std::fs::symlink_metadata(&folder).is_ok_and(|meta| meta.is_dir() && !meta.file_type().is_symlink());
    (real && safe_leftover(&folder, &roots, &others)).then_some(folder)
}

#[cfg(not(windows))]
pub fn leftover(_: &Program, _: &[Program]) -> Option<PathBuf> {
    None
}

/// sends the folder to the Recycle Bin (never deletes it for good)
#[cfg(windows)]
pub fn recycle_leftover(folder: &Path) -> Result<(), String> {
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let tracker = std::sync::Arc::new(rf_win::fileops::Tracker::new(Box::new(|_, _, _| {}), cancel));
    if rf_win::fastrecycle::recycle(std::slice::from_ref(&folder.to_path_buf()), &tracker).is_empty() {
        Ok(())
    } else {
        Err("No se pudo mover a la Papelera. Ábrela y bórrala desde el Explorador.".into())
    }
}

#[cfg(not(windows))]
pub fn recycle_leftover(_: &Path) -> Result<(), String> {
    Err("Solo en Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, uninstall: &str) -> Entry {
        Entry { key: name.into(), name: name.into(), uninstall: uninstall.into(), ..Entry::default() }
    }

    fn no_variables(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn atlas_uninstall_splits_registered_commands() {
        let launch = |line: &str| split_command(line).map(|launch| (launch.program.to_string_lossy().into_owned(), launch.arguments));
        assert_eq!(launch("\"C:\\A B\\un.exe\" /x y"), Some(("C:\\A B\\un.exe".into(), "/x y".into())));
        assert_eq!(launch("C:\\Program Files\\App\\unins000.exe /SILENT"), Some(("C:\\Program Files\\App\\unins000.exe".into(), "/SILENT".into())));
        assert_eq!(launch("C:\\a.exe.d\\un.exe"), Some(("C:\\a.exe.d\\un.exe".into(), String::new())));
        // a name to be searched for is not run
        assert_eq!(launch("un.exe /x"), None);
        assert_eq!(launch("rundll32 something"), None);
    }

    #[test]
    fn atlas_uninstall_hides_parts_updates_and_itself() {
        let system = Path::new(r"C:\Windows\System32");
        let shown = entry("Game", r"C:\Games\un.exe");
        let entries = vec![
            shown.clone(),
            shown,
            Entry { system_component: true, ..entry("Driver", r"C:\x\un.exe") },
            Entry { has_parent: true, ..entry("Patch", r"C:\x\un.exe") },
            Entry { release_type: "Security Update".into(), ..entry("KB1", r"C:\x\un.exe") },
            entry("Atlas", r"C:\Program Files\Atlas\uninstall.exe"),
            entry("", r"C:\x\un.exe"),
            Entry { key: "{01234567-89AB-CDEF-0123-456789ABCDEF}".into(), windows_installer: true, ..entry("Editor", "MsiExec.exe /I{x}") },
        ];
        let programs = listed(&entries, system, &no_variables);
        assert_eq!(programs.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Editor", "Game"]);
        assert_eq!(programs[0].launch.program, system.join("msiexec.exe"));
        assert_eq!(programs[0].launch.arguments, "/X{01234567-89AB-CDEF-0123-456789ABCDEF}");
        let tool = program_of(&entry("Tool", "winget uninstall --product-code a_b"), system, &|name| (name == "LOCALAPPDATA").then(|| r"C:\L".to_string())).unwrap();
        assert_eq!(tool.launch.program, PathBuf::from(r"C:\L\Microsoft\WindowsApps\winget.exe"));
        assert_eq!(tool.launch.arguments, "uninstall --product-code a_b");
        assert!(program_of(&entry("Script", "CMD /C \"C:\\x.cmd\""), system, &no_variables).is_none());
        let known = |name: &str| (name == "Base").then(|| r"D:\Apps".to_string());
        assert_eq!(expand(r"%Base%\x\%Other%", &known), r"D:\Apps\x\%Other%");
    }

    #[test]
    fn atlas_uninstall_shows_only_removable_store_apps() {
        let app = |change: fn(&mut Package)| {
            let mut package = Package { full_name: "A_1".into(), name: "Vendor.Tool".into(), display: "Tool".into(), ..Package::default() };
            change(&mut package);
            app_of(&package).map(|program| program.name)
        };
        assert_eq!(app(|_| {}), Some("Tool".into()));
        assert_eq!(app(|p| p.display = "ms-resource:AppName".into()), Some("Vendor.Tool".into()));
        assert_eq!(app(|p| p.framework = true), None);
        assert_eq!(app(|p| p.system = true), None);
        assert_eq!(app(|p| p.resource = true), None);
        for name in ["Microsoft.WindowsStore", "Microsoft.HEVCVideoExtension", "MicrosoftCorporationII.WinAppRuntime.Main.1.8", "MicrosoftWindows.Client.WebExperience"] {
            assert!(needed(name), "{name}");
        }
        assert!(!needed("Microsoft.WindowsCalculator") && !needed("Microsoft.Paint") && !needed("Facebook.InstagramBeta"));
    }

    #[test]
    fn atlas_uninstall_offers_only_folders_of_one_program() {
        let roots: Vec<PathBuf> = [r"C:\Program Files", r"C:\Users\a\AppData\Local"].iter().map(PathBuf::from).collect();
        let others = vec![PathBuf::from(r"C:\Program Files\Vendor\Other")];
        let safe = |folder: &str| safe_leftover(Path::new(folder), &roots, &others);
        assert!(safe(r"C:\Program Files\Game"));
        assert!(safe(r"C:\Users\a\AppData\Local\Programs\Tool"));
        for unsafe_folder in [
            r"C:\Program Files",
            r"C:\",
            r"C:\Users\a",
            r"C:\Users\a\Documents\Game",
            r"C:\Users\a\AppData\Local\Programs",
            r"C:\Program Files\Common Files\x",
            r"C:\Program Files\Microsoft\Edge",
            r"C:\Program Files\Atlas\app-1",
            r"C:\Program Files\Vendor",
            r"C:\Program Files\Game\..\..\Windows",
        ] {
            assert!(!safe(unsafe_folder), "{unsafe_folder}");
        }
    }
}
