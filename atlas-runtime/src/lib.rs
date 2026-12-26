pub mod theme;

use std::{io, path::{Path, PathBuf}, process::{Child, Command}};

pub const PRODUCT: &str = "Atlas";
pub const FILES_PRODUCT: &str = "Atlas Files";
pub const SYSTEM_PRODUCT: &str = "Atlas Task Manager";
pub const CENTER_APP_ID: &str = "dev.atlas.center";
pub const FILES_APP_ID: &str = "dev.atlas.files";
pub const DIRECTLOOK_APP_ID: &str = "dev.atlas.files.directlook";
pub const SYSTEM_ID: &str = "dev.atlas.system";
pub const SYSTEM_SERVICE: &str = "AtlasSystemPrivileged";
pub const SYSTEM_SERVICE_DEV: &str = "AtlasSystemPrivilegedDev";
pub const SYSTEM_PIPE: &str = r"\\.\pipe\Atlas.System.Privileged.v1";
pub const SYSTEM_PIPE_DEV: &str = r"\\.\pipe\Atlas.System.Privileged.Dev.v1";
pub const SYSTEM_DIRECTORY: &str = "Atlas System Privileged";
pub const SYSTEM_DIRECTORY_DEV: &str = "Atlas System Privileged Dev";
pub const FILES_HELPER_DIRECTORY: &str = "atlas-files-helper";
pub const FILES_HELPER_TASK_PREFIX: &str = "Atlas Files helper ";
pub const FILES_HELPER_PIPE_PREFIX: &str = r"\\.\pipe\atlas-files-elevated-";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Module {
    Home,
    Files,
    System,
    FilesPermissions,
    FilesTransfer,
    SystemPermissions,
    SystemProfiles,
    SystemStartupSettings,
    SystemAppearance,
    SystemTransfer,
    StorageAnalyzer,
    SystemStartup,
    SystemServices,
    FilesAppearance,
    DockSettings,
    FilesClipboard,
    FilesEmoji,
    FilesIsland,
    FilesAddons,
    FilesLook,
}

impl Module {
    pub fn executable(self) -> &'static str {
        match self {
            Self::Home => "atlas.exe",
            Self::Files | Self::FilesPermissions | Self::FilesTransfer | Self::DockSettings | Self::FilesAppearance | Self::StorageAnalyzer | Self::FilesClipboard | Self::FilesEmoji | Self::FilesIsland | Self::FilesAddons | Self::FilesLook => "rustyfiles.exe",
            Self::System | Self::SystemPermissions | Self::SystemStartup | Self::SystemServices | Self::SystemProfiles | Self::SystemStartupSettings | Self::SystemAppearance | Self::SystemTransfer => "argus.exe",
        }
    }

    pub fn arguments(self) -> &'static [&'static str] {
        match self {
            Self::System => &["--identifier", SYSTEM_ID],
            Self::SystemPermissions => &["--identifier", SYSTEM_ID, "--page", "settings:privilege"],
            Self::SystemProfiles => &["--identifier", SYSTEM_ID, "--page", "settings:rules"],
            Self::SystemStartupSettings => &["--identifier", SYSTEM_ID, "--page", "settings:startup"],
            Self::SystemTransfer => &["--identifier", SYSTEM_ID, "--page", "settings:transfer"],
            Self::SystemAppearance => &["--identifier", SYSTEM_ID, "--page", "settings:appearance"],
            Self::StorageAnalyzer => &["--disk-usage"],
            Self::FilesTransfer => &["--settings=general/backup"],
            Self::FilesPermissions => &["--settings=advanced"],
            Self::FilesAppearance => &["--settings=appearance"],
            Self::SystemStartup => &["--identifier", SYSTEM_ID, "--page", "startup"],
            Self::SystemServices => &["--identifier", SYSTEM_ID, "--page", "services"],
            Self::DockSettings => &["--settings=dock"],
            Self::FilesClipboard => &["--settings=input/shortcuts#clipboard"],
            Self::FilesEmoji => &["--settings=input/shortcuts#emoji"],
            Self::FilesIsland => &["--settings=shell/dockmiddle#island"],
            Self::FilesAddons => &["--settings=addons"],
            Self::FilesLook => &["--settings=directlook/window#directlook"],
            Self::Home | Self::Files => &[],
        }
    }
}

pub fn module_path(directory: &Path, module: Module) -> io::Result<PathBuf> {
    let path = directory.join(module.executable());
    let metadata = path.symlink_metadata()?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid Atlas module"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Atlas module is a reparse point"));
        }
    }
    Ok(path)
}

pub fn installed_module(module: Module) -> io::Result<PathBuf> {
    let executable = std::env::current_exe()?;
    let directory = executable.parent().ok_or_else(|| io::Error::other("Atlas directory unavailable"))?;
    module_path(directory, module)
}

pub fn bundled() -> bool {
    static BUNDLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *BUNDLED.get_or_init(|| installed_module(Module::Home).is_ok())
}

#[cfg(windows)]
pub fn configure_files_process() -> io::Result<()> {
    if !bundled() { return Ok(()); }
    let profile = std::env::var_os("APPDATA").map(PathBuf::from)
        .ok_or_else(|| io::Error::other("Windows profile unavailable"))?.join("Atlas").join("Files");
    // windows supports environment changes even if other threads are running
    unsafe {
        if std::env::var_os("RUSTYFILES_CONFIG_DIR").is_none() {
            std::env::set_var("RUSTYFILES_CONFIG_DIR", profile);
            if std::env::var_os("RUSTYFILES_COVER_REAL_DESKTOP").is_none() {
                std::env::set_var("RUSTYFILES_COVER_REAL_DESKTOP", "1");
            }
        }
        for name in ["RUSTYFILES_INSTANCE", "RUSTYFILES_LOOK_INSTANCE"] {
            if std::env::var_os(name).is_none() { std::env::set_var(name, "atlas"); }
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn configure_files_process() -> io::Result<()> { Ok(()) }

#[cfg(windows)]
pub fn require_standard_token() -> io::Result<()> {
    use windows_sys::Win32::{Foundation::CloseHandle, Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation}, System::Threading::{GetCurrentProcess, OpenProcessToken}};
    let mut token = std::ptr::null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut length = 0;
    let result = unsafe { GetTokenInformation(token, TokenElevation, (&mut elevation as *mut TOKEN_ELEVATION).cast(), size_of::<TOKEN_ELEVATION>() as u32, &mut length) };
    let error = (result == 0).then(io::Error::last_os_error);
    unsafe { CloseHandle(token); }
    if let Some(error) = error { return Err(error); }
    if elevation.TokenIsElevated != 0 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "run Atlas without administrator rights"));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn require_standard_token() -> io::Result<()> { Ok(()) }

#[cfg(windows)]
pub fn request_background_updates() -> io::Result<()> {
    use std::{os::windows::process::CommandExt, process::Stdio};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, LocalFree},
        Security::{Authorization::ConvertSidToStringSidW, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser},
        System::{SystemInformation::GetSystemDirectoryW, Threading::{GetCurrentProcess, OpenProcessToken}},
    };

    static LAST_REQUEST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let mut last_request = LAST_REQUEST.lock().map_err(|_| io::Error::other("update request lock unavailable"))?;
    if last_request.is_some_and(|last| last.elapsed().as_secs() < 60) { return Ok(()); }

    let mut token = std::ptr::null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut length = 0;
    unsafe { GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut length); }
    let mut buffer = vec![0usize; (length as usize).div_ceil(size_of::<usize>())];
    let result = unsafe { GetTokenInformation(token, TokenUser, buffer.as_mut_ptr().cast(), length, &mut length) };
    let error = (result == 0).then(io::Error::last_os_error);
    unsafe { CloseHandle(token); }
    if let Some(error) = error { return Err(error); }

    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    let mut sid = std::ptr::null_mut();
    if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut sid) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let sid_text = unsafe {
        let mut length = 0;
        while *sid.add(length) != 0 { length += 1; }
        let value = String::from_utf16_lossy(std::slice::from_raw_parts(sid, length));
        LocalFree(sid.cast());
        value
    };

    let mut system = [0u16; 32768];
    let length = unsafe { GetSystemDirectoryW(system.as_mut_ptr(), system.len() as u32) } as usize;
    if length == 0 || length >= system.len() {
        return Err(io::Error::last_os_error());
    }
    let system = PathBuf::from(String::from_utf16_lossy(&system[..length]));
    Command::new(system.join("schtasks.exe"))
        .current_dir(&system)
        .args(["/Run", "/TN", &format!("Atlas Updates {sid_text}")])
        .creation_flags(0x08000000)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn()?;
    *last_request = Some(std::time::Instant::now());
    Ok(())
}

#[cfg(not(windows))]
pub fn request_background_updates() -> io::Result<()> { Ok(()) }

pub fn launch(module: Module) -> io::Result<Child> {
    require_standard_token()?;
    let path = installed_module(module)?;
    let mut command = Command::new(&path);
    command.args(module.arguments());
    if matches!(module, Module::Files | Module::FilesPermissions | Module::FilesTransfer | Module::DockSettings | Module::FilesAppearance
        | Module::FilesClipboard | Module::FilesEmoji | Module::FilesIsland | Module::FilesAddons | Module::FilesLook) {
        let profile = std::env::var_os("APPDATA").map(PathBuf::from)
            .ok_or_else(|| io::Error::other("Windows profile unavailable"))?.join("Atlas").join("Files");
        command.env("RUSTYFILES_CONFIG_DIR", profile)
            .env("RUSTYFILES_INSTANCE", "atlas")
            .env("RUSTYFILES_LOOK_INSTANCE", "atlas")
            .env("RUSTYFILES_COVER_REAL_DESKTOP", "1");
    }
    command.spawn()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuditOutcome {
    Completed,
    Refused,
    Failed(Option<u32>),
}

// record only fixed operation names and optional numeric windows errors
#[cfg(windows)]
pub fn audit_privileged(component: &'static str, operation: &'static str, outcome: AuditOutcome) {
    use windows_sys::Win32::System::EventLog::{
        DeregisterEventSource, RegisterEventSourceW, ReportEventW, EVENTLOG_INFORMATION_TYPE,
        EVENTLOG_WARNING_TYPE, EVENTLOG_ERROR_TYPE,
    };
    let source: Vec<u16> = "Atlas Privileged".encode_utf16().chain(Some(0)).collect();
    let (level, result) = match outcome {
        AuditOutcome::Completed => (EVENTLOG_INFORMATION_TYPE, "completed".to_owned()),
        AuditOutcome::Refused => (EVENTLOG_WARNING_TYPE, "refused".to_owned()),
        AuditOutcome::Failed(code) => (EVENTLOG_ERROR_TYPE, code.map_or_else(|| "failed".into(), |code| format!("failed (0x{code:08x})"))),
    };
    let message: Vec<u16> = format!("{component} | {operation} | {result}").encode_utf16().chain(Some(0)).collect();
    let strings = [message.as_ptr()];
    unsafe {
        let handle = RegisterEventSourceW(std::ptr::null(), source.as_ptr());
        if !handle.is_null() {
            let _ = ReportEventW(handle, level, 0, 100, std::ptr::null_mut(), 1, 0,
                strings.as_ptr(), std::ptr::null());
            let _ = DeregisterEventSource(handle);
        }
    }
}

#[cfg(not(windows))]
pub fn audit_privileged(_: &'static str, _: &'static str, _: AuditOutcome) {}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_module_names_and_system_identity() {
        assert_eq!(CENTER_APP_ID, "dev.atlas.center");
        assert_eq!(FILES_APP_ID, "dev.atlas.files");
        assert_eq!(DIRECTLOOK_APP_ID, "dev.atlas.files.directlook");
        assert_eq!(Module::Home.executable(), "atlas.exe");
        assert_eq!(Module::Files.executable(), "rustyfiles.exe");
        assert_eq!(Module::System.arguments(), ["--identifier", SYSTEM_ID]);
        assert_eq!(Module::SystemPermissions.arguments(), ["--identifier", SYSTEM_ID, "--page", "settings:privilege"]);
        assert_eq!(Module::FilesPermissions.arguments(), ["--settings=advanced"]);
        assert_eq!(Module::DockSettings.arguments(), ["--settings=dock"]);
        assert_eq!(Module::FilesTransfer.arguments(), ["--settings=general/backup"]);
        assert_eq!(Module::SystemTransfer.arguments(), ["--identifier", SYSTEM_ID, "--page", "settings:transfer"]);
    }

    #[test]
    fn only_existing_regular_module_files_are_accepted() {
        let root = std::env::temp_dir().join(format!("atlas-runtime-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        assert!(module_path(&root, Module::System).is_err());
        let path = root.join(Module::System.executable());
        std::fs::create_dir(&path).unwrap();
        assert!(module_path(&root, Module::System).is_err());
        std::fs::remove_dir(&path).unwrap();
        std::fs::write(&path, b"fixture").unwrap();
        assert_eq!(module_path(&root, Module::System).unwrap(), path);
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&root).unwrap();
    }
}
