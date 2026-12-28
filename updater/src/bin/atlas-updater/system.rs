//! the real [`Host`] (registry and processes and downloads and the installer)

use crate::{http, ui};
use atlas_update::check::{Channel, Host, Installed, Process, Record, Release, plain_version};
use atlas_update::{MAX_MANIFEST, VerifiedManifest, install, verified_package, verify_manifest};
use ed25519_dalek::VerifyingKey;
use semver::Version;
use std::collections::HashMap;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, LocalFree};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER, TokenElevation, TokenUser};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_SZ, RRF_RT_REG_SZ, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RRF_SUBKEY_WOW6464KEY: u32 = 0x0001_0000;
const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Atlas";
const STATE: &str = r"Software\Atlas\Updates";
const REPOSITORY: &str = "/yexg08/Atlas/releases";
/// lanzamiento fijo que solo guarda el manifiesto y la firma de la version de prueba
const TEST_FEED: &str = "canal-prueba";

fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(Some(0)).collect()
}

fn other(message: &str) -> io::Error {
    io::Error::other(message.to_owned())
}

fn registry_text(root: HKEY, key: &str, value: &str) -> Option<String> {
    let key = wide(key);
    let value = wide(value);
    let mut buffer = [0u16; 2048];
    let mut bytes = size_of_val(&buffer) as u32;
    let view = if root == HKEY_LOCAL_MACHINE { RRF_SUBKEY_WOW6464KEY } else { 0 };
    let result = unsafe {
        RegGetValueW(root, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ | view, std::ptr::null_mut(), buffer.as_mut_ptr().cast(), &mut bytes)
    };
    if result != 0 {
        return None;
    }
    let length = (bytes as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buffer[..length]))
}

fn write_state(name: &str, value: &str) -> io::Result<()> {
    let key = wide(STATE);
    let name = wide(name);
    let data = wide(value);
    let result = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32)
    };
    if result == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(result as i32)) }
}

pub fn channel() -> Channel {
    registry_text(HKEY_CURRENT_USER, STATE, "Channel").map_or(Channel::Stable, |text| Channel::parse(&text))
}

pub fn set_channel(channel: Channel) -> io::Result<()> {
    write_state("Channel", channel.name())
}

/// an ordinary user token (neither elevated nor the system account)
pub fn standard_user() -> io::Result<String> {
    let mut token: HANDLE = std::ptr::null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let result = (|| {
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut length = 0;
        let size = size_of::<TOKEN_ELEVATION>() as u32;
        if unsafe { GetTokenInformation(token, TokenElevation, (&mut elevation as *mut TOKEN_ELEVATION).cast(), size, &mut length) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if elevation.TokenIsElevated != 0 {
            return Err(other("El actualizador no se ejecuta como administrador."));
        }
        unsafe { GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut length) };
        let mut buffer = vec![0usize; (length as usize).div_ceil(size_of::<usize>())];
        if unsafe { GetTokenInformation(token, TokenUser, buffer.as_mut_ptr().cast(), length, &mut length) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
        let mut sid = std::ptr::null_mut();
        if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut sid) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let text = unsafe {
            let mut length = 0;
            while *sid.add(length) != 0 {
                length += 1;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(sid, length));
            LocalFree(sid.cast());
            text
        };
        if text == "S-1-5-18" {
            return Err(other("El actualizador no se ejecuta como SYSTEM."));
        }
        Ok(text)
    })();
    unsafe { CloseHandle(token) };
    result
}

/// the same mutex name the PowerShell check takes so the two never ask at once (`None` means one is running)
pub fn single_instance(sid: &str) -> Option<HANDLE> {
    let name = wide(format!(r"Local\AtlasUpdate-{sid}"));
    let handle = unsafe { CreateMutexW(std::ptr::null(), 1, name.as_ptr()) };
    if handle.is_null() {
        return None;
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe { CloseHandle(handle) };
        return None;
    }
    Some(handle)
}

pub fn program_files() -> io::Result<PathBuf> {
    std::env::var_os("ProgramW6432")
        .or_else(|| std::env::var_os("ProgramFiles"))
        .map(PathBuf::from)
        .ok_or_else(|| other("Falta la carpeta de programas."))
}

fn plain_directory(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
}

/// a file that is not a link to somewhere else
pub fn plain_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.file_attributes() & 0x400 == 0)
}

/// the installed version and its folder (only when the registry names the expected place)
pub fn installed() -> io::Result<Installed> {
    let text = registry_text(HKEY_LOCAL_MACHINE, UNINSTALL, "DisplayVersion").ok_or_else(|| other("Atlas no está instalado."))?;
    let location = registry_text(HKEY_LOCAL_MACHINE, UNINSTALL, "InstallLocation").ok_or_else(|| other("Atlas no está instalado."))?;
    let version = plain_version(&text).ok_or_else(|| other("La versión registrada de Atlas no es válida."))?;
    let root = program_files()?.join("Atlas");
    let expected = root.join(format!("app-{version}"));
    if !location.eq_ignore_ascii_case(&expected.to_string_lossy()) {
        return Err(other("La ruta registrada de Atlas no es válida."));
    }
    if !plain_directory(&root) || !plain_directory(&expected) {
        return Err(other("Ruta de instalación insegura."));
    }
    Ok(Installed { version, directory: expected })
}

pub fn powershell() -> io::Result<PathBuf> {
    let windows = std::env::var_os("SystemRoot").map(PathBuf::from).ok_or_else(|| other("Windows no disponible."))?;
    Ok(windows.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
}

fn public_key() -> io::Result<VerifyingKey> {
    let bytes: [u8; 32] = hex::decode(include_str!("../../../../packaging/release-public.key").trim())
        .map_err(io::Error::other)?
        .try_into()
        .map_err(|_| other("clave pública incorporada no válida"))?;
    VerifyingKey::from_bytes(&bytes).map_err(io::Error::other)
}

/// manifest and signature of a feed (checked against the embedded key)
fn signed_manifest(channel: Channel) -> io::Result<Option<(VerifiedManifest, Vec<u8>)>> {
    let folder = match channel {
        Channel::Stable => format!("{REPOSITORY}/latest/download"),
        Channel::Test => format!("{REPOSITORY}/download/{TEST_FEED}"),
    };
    let mut manifest = Vec::new();
    if !http::get(&format!("{folder}/manifest.json"), MAX_MANIFEST as u64, &mut manifest, &mut |_| {})? {
        return Ok(None);
    }
    let mut signature = Vec::new();
    if !http::get(&format!("{folder}/manifest.sig"), 64, &mut signature, &mut |_| {})? {
        return Err(other("No se encontró la firma de la versión."));
    }
    let signature: [u8; 64] = signature.try_into().map_err(|_| other("Firma de longitud no válida."))?;
    let platform = if cfg!(target_arch = "aarch64") { "windows-arm64" } else { "windows-x64" };
    // cualquier version pasa aqui (la comparacion con la instalada la hace la comprobacion)
    let verified = verify_manifest(&manifest, &signature, &public_key()?, &Version::new(0, 0, 0), platform)
        .map_err(|_| other("El manifiesto de actualización no pudo autenticarse."))?;
    Ok(Some((verified, manifest)))
}

fn image_path(process: HANDLE) -> Option<PathBuf> {
    let mut buffer = vec![0u16; 32_768];
    let mut length = buffer.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buffer.as_mut_ptr(), &mut length) };
    (ok != 0).then(|| PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length as usize])))
}

fn processes() -> io::Result<Vec<Process>> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    let mut found = Vec::new();
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while more {
        let length = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..length]);
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("atlas") || lower.starts_with("argus") || lower.starts_with("rustyfiles") || lower.starts_with("directlook") {
            let pid = entry.th32ProcessID;
            let mut session = 0;
            unsafe { ProcessIdToSessionId(pid, &mut session) };
            let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
            let path = (!handle.is_null()).then(|| image_path(handle)).flatten();
            if !handle.is_null() {
                unsafe { CloseHandle(handle) };
            }
            found.push(Process { pid, name, path, session });
        }
        more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    unsafe { CloseHandle(snapshot) };
    Ok(found)
}

struct Windows {
    pid: u32,
    found: Vec<HWND>,
}

unsafe extern "system" fn collect(window: HWND, data: LPARAM) -> i32 {
    // SAFETY (`data` is the address of the struct `windows_of` passes and lives for the whole call)
    let search = unsafe { &mut *(data as *mut Windows) };
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    if pid == search.pid && unsafe { IsWindowVisible(window) } != 0 {
        search.found.push(window);
    }
    1
}

/// the visible top level windows of a process
fn windows_of(pid: u32) -> Vec<HWND> {
    let mut search = Windows { pid, found: Vec::new() };
    unsafe { EnumWindows(Some(collect), (&mut search as *mut Windows) as LPARAM) };
    search.found
}

/// segundos unix a fecha en formato ISO 8601 UTC (el que lee el script de PowerShell)
pub fn iso_time(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64 + 719_468;
    let era = days / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    let rest = seconds % 86_400;
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.0000000+00:00", rest / 3600, rest / 60 % 60, rest % 60)
}

/// lee una fecha UTC en formato ISO 8601
pub fn unix_time(text: &str) -> Option<u64> {
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    let year = year - i64::from(month <= 2);
    let era = year / 400;
    let year_of_era = year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    u64::try_from(days * 86_400 + hour * 3600 + minute * 60 + second).ok()
}

fn local_atlas() -> io::Result<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|root| PathBuf::from(root).join("Atlas"))
        .ok_or_else(|| other("Falta la carpeta local del usuario."))
}

#[derive(Default)]
pub struct System {
    own: PathBuf,
    manifests: HashMap<Version, (VerifiedManifest, Vec<u8>)>,
    staging: Option<PathBuf>,
}

impl System {
    pub fn new(own: PathBuf) -> System {
        System { own, ..System::default() }
    }

    fn app(&self, name: &str) -> io::Result<PathBuf> {
        let path = installed()?.directory.join(name);
        if !plain_file(&path) {
            return Err(other("Falta un programa de Atlas o no es seguro."));
        }
        Ok(path)
    }
}

impl Host for System {
    fn installed(&mut self) -> io::Result<Installed> {
        installed()
    }

    fn own_directory(&self) -> PathBuf {
        self.own.clone()
    }

    fn privileged_directory(&self) -> PathBuf {
        program_files().unwrap_or_default().join("Atlas System Privileged")
    }

    fn session(&self) -> u32 {
        let mut session = 0;
        unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) };
        session
    }

    fn last_check(&mut self) -> Option<(String, u64)> {
        let version = registry_text(HKEY_CURRENT_USER, STATE, "LastCheckVersion")?;
        let at = unix_time(&registry_text(HKEY_CURRENT_USER, STATE, "LastCheckUtc")?)?;
        Some((version, at))
    }

    fn record_check(&mut self, version: &Version, at: u64) {
        // si el registro falla solo se pierde la espera entre comprobaciones
        let _ = write_state("LastCheckVersion", &version.to_string());
        let _ = write_state("LastCheckUtc", &iso_time(at));
    }

    fn now(&self) -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
    }

    fn channel(&mut self) -> Channel {
        channel()
    }

    fn published(&mut self, channel: Channel) -> io::Result<Option<Release>> {
        let Some((verified, bytes)) = signed_manifest(channel)? else { return Ok(None) };
        let manifest = verified.manifest();
        let release = Release { version: manifest.version.clone(), file: manifest.file.clone(), size: manifest.size };
        self.manifests.insert(release.version.clone(), (verified, bytes));
        Ok(Some(release))
    }

    fn processes(&mut self) -> io::Result<Vec<Process>> {
        processes()
    }

    fn ask(&mut self, text: &str) -> bool {
        ui::ask(text)
    }

    fn notify(&mut self, text: &str) {
        ui::notify(text);
    }

    fn download(&mut self, release: &Release) -> io::Result<()> {
        let (verified, _) = self.manifests.get(&release.version).ok_or_else(|| other("Falta el manifiesto verificado."))?;
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let directory = local_atlas()?.join("Updates").join(format!("{:08x}{nanos:024x}", std::process::id()));
        std::fs::create_dir_all(&directory)?;
        self.staging = Some(directory.clone());

        let progress = ui::Progress::show(&format!("Descargando Atlas {}", release.version));
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(directory.join(&release.file))?;
        let path = format!("{REPOSITORY}/download/v{}/{}", release.version, release.file);
        let found = http::get(&path, release.size, &mut file, &mut |received| {
            progress.set((received.saturating_mul(100) / release.size) as u32);
        })?;
        if !found {
            return Err(other("El instalador publicado no está disponible."));
        }
        file.sync_all()?;
        drop(file);
        verified_package(&directory, verified).map_err(|_| other("La integridad del instalador no coincide."))?;
        Ok(())
    }

    fn close_files(&mut self) -> io::Result<()> {
        let status = Command::new(self.app("rustyfiles.exe")?).arg("--atlas-close-files").status()?;
        if status.success() { Ok(()) } else { Err(other("Atlas Files no se pudo cerrar.")) }
    }

    fn close_clips(&mut self) -> io::Result<()> {
        // sin grabador abierto la orden falla y no importa (se vuelve a mirar despues)
        let _ = Command::new(self.app("atlas-clips-recorder.exe")?).args(["--orden", "salir"]).creation_flags(CREATE_NO_WINDOW).status();
        let library = self.app("atlas-clips.exe")?;
        for process in self.processes()? {
            if process.path.is_some_and(|path| path.as_os_str().eq_ignore_ascii_case(library.as_os_str())) {
                for window in windows_of(process.pid) {
                    unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
                }
            }
        }
        Ok(())
    }

    fn close_center(&mut self, pid: u32) -> io::Result<()> {
        let message = "Cierra Atlas y vuelve a intentar la actualización.";
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            return Err(other(message));
        }
        let expected = self.app("atlas.exe");
        let same = expected.is_ok_and(|expected| image_path(handle).is_some_and(|path| path.as_os_str().eq_ignore_ascii_case(expected.as_os_str())));
        let windows = if same { windows_of(pid) } else { Vec::new() };
        for window in &windows {
            unsafe { PostMessageW(*window, WM_CLOSE, 0, 0) };
        }
        let gone = !windows.is_empty() && unsafe { WaitForSingleObject(handle, 15_000) } == 0;
        unsafe { CloseHandle(handle) };
        if gone { Ok(()) } else { Err(other(message)) }
    }

    fn install(&mut self, release: &Release) -> io::Result<()> {
        let (verified, _) = self.manifests.get(&release.version).ok_or_else(|| other("Falta el manifiesto verificado."))?;
        let directory = self.staging.as_ref().ok_or_else(|| other("Falta el instalador descargado."))?;
        let _progress = ui::Progress::show("Instalando la actualización verificada...");
        install::apply(directory, verified)
            .map_err(|_| other("No se completó la instalación. Revisa las integraciones de Windows y vuelve a intentarlo."))
    }

    fn start_center(&mut self) -> bool {
        let Ok(executable) = self.app("atlas.exe") else { return false };
        let Ok(mut child) = Command::new(executable).spawn() else { return false };
        for _ in 0..60 {
            if !matches!(child.try_wait(), Ok(None)) {
                return false;
            }
            if !windows_of(child.id()).is_empty() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        // un arranque lento se deja correr y no autoriza volver atras
        true
    }

    fn recover(&mut self) -> bool {
        let Ok(script) = self.app("atlas-recovery.ps1") else { return false };
        let Ok(powershell) = powershell() else { return false };
        let parameters = format!("-NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File \"{}\" -Apply", script.display());
        install::run_elevated(&powershell.to_string_lossy(), &parameters).is_ok_and(|code| code == 0)
    }

    fn start_files(&mut self) -> io::Result<()> {
        Command::new(self.app("rustyfiles.exe")?).arg("--background").creation_flags(CREATE_NO_WINDOW).spawn()?;
        Ok(())
    }

    fn start_clips(&mut self) -> io::Result<()> {
        Command::new(self.app("atlas-clips-recorder.exe")?).spawn()?;
        Ok(())
    }

    fn start_manager(&mut self) -> io::Result<()> {
        Command::new(self.app("argus.exe")?).args(["--identifier", "dev.atlas.system", "--hidden"]).spawn()?;
        Ok(())
    }

    fn backup(&mut self) {
        // el centro marca cada revision (asi no se abre un programa grande cada media hora)
        let recent = registry_text(HKEY_CURRENT_USER, r"Software\Atlas\Backup", "CheckedAt")
            .and_then(|text| text.parse::<u64>().ok())
            .is_some_and(|at| self.now().saturating_sub(at) < 7 * 86_400);
        if !recent && let Ok(center) = self.app("atlas.exe") {
            let _ = Command::new(center).arg("--atlas-backup").spawn();
        }
    }

    fn history(&mut self, version: &Version, record: Record) {
        let _ = (|| -> io::Result<()> {
            let folder = local_atlas()?;
            std::fs::create_dir_all(&folder)?;
            let path = folder.join("update-history.txt");
            let previous = std::fs::read_to_string(&path).unwrap_or_default();
            let mut lines: Vec<&str> = previous.lines().collect();
            let keep = lines.len().saturating_sub(99);
            lines.drain(..keep);
            let line = format!("{} | {version} | {}", iso_time(self.now()), record.name());
            lines.push(&line);
            std::fs::write(&path, lines.join("\r\n") + "\r\n")
        })();
    }

    fn wait_a_second(&mut self) {
        std::thread::sleep(Duration::from_secs(1));
    }

    fn cleanup(&mut self) {
        if let Some(directory) = self.staging.take() {
            if let Ok(entries) = std::fs::read_dir(&directory) {
                for entry in entries.flatten() {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
            let _ = std::fs::remove_dir(&directory);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip_with_the_format_the_script_reads() {
        assert_eq!(iso_time(0), "1970-01-01T00:00:00.0000000+00:00");
        assert_eq!(iso_time(1_798_200_000), "2026-12-25T12:00:00.0000000+00:00");
        for seconds in [0, 951_782_400, 1_798_200_000, 4_102_444_799] {
            assert_eq!(unix_time(&iso_time(seconds)), Some(seconds));
        }
        assert_eq!(unix_time("2026-12-25T12:00:00.1234567+00:00"), Some(1_798_200_000));
        assert_eq!(unix_time("no es una fecha"), None);
    }
}
