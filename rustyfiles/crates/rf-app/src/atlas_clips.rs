//! what the control center and the library do with the recorder of Atlas Clips

use std::path::{Path, PathBuf};

use clips_core::remote::{self, Order, State};

/// the name of its startup entry (the updater moves the path by itself)
const RUN: &str = "Atlas Clips";

fn beside(name: &str) -> Option<PathBuf> {
    std::env::current_exe().ok().map(|exe| exe.with_file_name(name)).filter(|path| path.is_file())
}

/// the logo ready to draw (made once)
pub fn logo() -> Option<std::sync::Arc<gpui::RenderImage>> {
    static LOGO: std::sync::OnceLock<Option<std::sync::Arc<gpui::RenderImage>>> = std::sync::OnceLock::new();
    LOGO.get_or_init(|| {
        let mut pixels = image::load_from_memory(include_bytes!("../../../../branding/atlas-clips.png")).ok()?.resize_exact(96, 96, image::imageops::FilterType::Lanczos3).into_rgba8();
        for pixel in pixels.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Some(std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(pixels)])))
    })
    .clone()
}

pub fn installed() -> bool {
    beside("atlas-clips-recorder.exe").is_some()
}

pub fn starts_with_windows() -> bool {
    rf_win::dialogs::starts_with_windows_as(RUN)
}

pub fn set_start_with_windows(on: bool) -> Result<(), String> {
    let exe = beside("atlas-clips-recorder.exe").ok_or("El grabador no está instalado.")?;
    rf_win::dialogs::set_start_with_windows_as(RUN, &exe, &[], on).map_err(|error| error.to_string())
}

/// opens the recorder (a second copy ends by itself)
pub fn start() -> Result<(), String> {
    let exe = beside("atlas-clips-recorder.exe").ok_or("El grabador no está instalado.")?;
    std::process::Command::new(exe).spawn().map(|_| ()).map_err(|error| error.to_string())
}

pub fn open_library() -> Result<(), String> {
    let exe = beside("atlas-clips.exe").ok_or("La biblioteca no está instalada.")?;
    std::process::Command::new(exe).spawn().map(|_| ()).map_err(|error| error.to_string())
}

pub fn ask(order: Order) -> Option<State> {
    remote::send(order)
}

/// shows a file selected in Atlas Files (from there Ferry sends it to another device)
pub fn show_in_folder(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let argument = format!("/select,\"{}\"", path.display());
    let files = beside("rustyfiles.exe").unwrap_or_else(|| "explorer.exe".into());
    std::process::Command::new(files).raw_arg(argument).spawn().map(|_| ()).map_err(|error| error.to_string())
}

/// leaves the file ready to paste in a chat
pub fn copy_file(path: PathBuf) {
    rf_win::sta::run_clipboard(move |owner| {
        if let Err(error) = rf_win::clipboard::set_files(owner, &[path], rf_win::fileops::Transfer::Copy) {
            log::warn!("atlas clips: {error}");
        }
    });
}

/// moves a clip to the recycle bin
pub fn recycle(path: &Path) -> Result<(), String> {
    crate::atlas_uninstall::recycle_leftover(path)
}

/// the folder where the clips are
pub fn home(settings: &clips_core::settings::Settings) -> PathBuf {
    let videos = rf_win::known::KnownFolder::Videos.path().unwrap_or_else(|| std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("Videos")).unwrap_or_default());
    settings.home(&videos)
}
