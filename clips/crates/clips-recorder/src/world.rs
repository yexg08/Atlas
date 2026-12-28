//! lo que el grabador le pregunta a Windows

use std::path::{Path, PathBuf};

use clips_core::games::{Catalog, epic_game, steam_folders, steam_game};
use clips_core::library::Moment;
use clips_core::settings::OwnGame;
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, MonitorFromWindow};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, OpenInputDesktop};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NO_UI, FOLDERID_Videos, KF_FLAG_DEFAULT, SHFILEOPSTRUCTW, SHFileOperationW, SHGetKnownFolderPath};
use windows::Win32::UI::WindowsAndMessaging::{GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, WS_CAPTION};
use windows::core::{HSTRING, PCWSTR, w};

use crate::watch::Front;

pub fn screen() -> isize {
    unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }.0 as isize
}

/// la ventana tapa toda su pantalla y no tiene barra de titulo
fn covers(window: HWND, monitor: HMONITOR) -> bool {
    let (mut area, mut info) = (RECT::default(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() });
    let titled = unsafe { GetWindowLongPtrW(window, GWL_STYLE) } as u32 & WS_CAPTION.0 == WS_CAPTION.0;
    !titled
        && unsafe { GetWindowRect(window, &mut area) }.is_ok()
        && unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool()
        && area.left <= info.rcMonitor.left
        && area.top <= info.rcMonitor.top
        && area.right >= info.rcMonitor.right
        && area.bottom >= info.rcMonitor.bottom
}

/// programas que se ponen a pantalla completa y no son juegos
const EVERYDAY: [&str; 22] = [
    "explorer.exe", "chrome.exe", "msedge.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe", "zen.exe", "vlc.exe", "mpv.exe", "mpc-hc64.exe", "potplayermini64.exe", "powerpnt.exe",
    "applicationframehost.exe", "lockapp.exe", "logonui.exe", "rustyfiles.exe", "atlas.exe", "argus.exe", "atlas-clips.exe", "code.exe", "obs64.exe",
];

fn class_of(window: HWND) -> String {
    let mut name = [0_u16; 64];
    let length = unsafe { GetClassNameW(window, &mut name) }.clamp(0, 64) as usize;
    String::from_utf16_lossy(&name[..length])
}

pub fn front(catalog: &Catalog) -> Front {
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() || matches!(class_of(window).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
        return Front::default();
    }
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
    let game = clips_media::process::path_of(process).and_then(|path| {
        if let Some(name) = catalog.name_of(&path) {
            return Some(name);
        }
        let exe = path.rsplit('\\').next().unwrap_or_default();
        let unknown = !catalog.refused(&path) && !EVERYDAY.contains(&exe.to_ascii_lowercase().as_str());
        // a pantalla completa y sin conocerlo se usa el nombre del programa
        (unknown && covers(window, monitor)).then(|| exe.rsplit_once('.').map_or(exe, |(name, _)| name).to_string())
    });
    Front { window: window.0 as isize, process, monitor: monitor.0 as isize, game }
}

pub fn on_battery() -> bool {
    let mut power = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut power) }.is_ok() && power.ACLineStatus == 0
}

/// la pantalla esta bloqueada (o pide permiso de administrador)
pub fn locked() -> bool {
    match unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) } {
        Ok(desktop) => {
            let _ = unsafe { CloseDesktop(desktop) };
            false
        }
        Err(_) => true,
    }
}

pub fn moment() -> Moment {
    let now = unsafe { GetLocalTime() };
    Moment { year: now.wYear, month: now.wMonth, day: now.wDay, hour: now.wHour, minute: now.wMinute, second: now.wSecond }
}

pub fn videos() -> PathBuf {
    let folder = unsafe { SHGetKnownFolderPath(&FOLDERID_Videos, KF_FLAG_DEFAULT, None) }.ok().and_then(|path| {
        let text = unsafe { path.to_string() }.ok();
        unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(path.0.cast())) };
        text
    });
    folder.map(PathBuf::from).or_else(|| std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("Videos"))).unwrap_or_default()
}

/// bytes libres donde esta una carpeta (aunque todavia no exista)
pub fn free_space(folder: &Path) -> Option<u64> {
    let there = folder.ancestors().find(|folder| folder.is_dir())?;
    let mut free = 0;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(there), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

/// manda un archivo a la papelera
pub fn recycle(path: &Path) -> bool {
    let mut from: Vec<u16> = path.to_string_lossy().encode_utf16().collect();
    // la lista termina con dos ceros
    from.extend([0, 0]);
    let mut order = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()), fFlags: (FOF_ALLOWUNDO | FOF_NO_UI).0 as u16, ..Default::default() };
    unsafe { SHFileOperationW(&mut order) == 0 && !order.fAnyOperationsAborted.as_bool() }
}

fn steam() -> Option<PathBuf> {
    let mut buffer = [0_u16; 520];
    let mut size = size_of_val(&buffer) as u32;
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Valve\\Steam"), w!("SteamPath"), RRF_RT_REG_SZ, None, Some(buffer.as_mut_ptr().cast()), Some(&mut size)) };
    (read == ERROR_SUCCESS).then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..(size as usize / 2).saturating_sub(1)])))
}

fn small_text(path: &Path) -> Option<String> {
    std::fs::metadata(path).ok().filter(|meta| meta.len() < 1024 * 1024)?;
    std::fs::read_to_string(path).ok()
}

/// los juegos instalados que dicen Steam y Epic
pub fn catalog(own: Vec<OwnGame>) -> Catalog {
    let mut found = Vec::new();
    if let Some(steam) = steam() {
        let mut folders = small_text(&steam.join("steamapps").join("libraryfolders.vdf")).map(|text| steam_folders(&text)).unwrap_or_default();
        folders.push(steam.to_string_lossy().into_owned());
        for folder in folders {
            let apps = Path::new(&folder).join("steamapps");
            for entry in std::fs::read_dir(&apps).into_iter().flatten().flatten() {
                let name = entry.file_name();
                if name.to_string_lossy().starts_with("appmanifest_")
                    && let Some((directory, title)) = small_text(&entry.path()).and_then(|text| steam_game(&text))
                {
                    found.push((apps.join("common").join(directory).to_string_lossy().into_owned(), title));
                }
            }
        }
    }
    let epic = std::env::var_os("ProgramData").map(|root| PathBuf::from(root).join("Epic\\EpicGamesLauncher\\Data\\Manifests"));
    for entry in epic.and_then(|folder| std::fs::read_dir(folder).ok()).into_iter().flatten().flatten() {
        if entry.path().extension().is_some_and(|kind| kind == "item") {
            found.extend(small_text(&entry.path()).and_then(|text| epic_game(&text)));
        }
    }
    Catalog::new(found, own)
}
