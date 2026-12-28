//! the library of Atlas Clips
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
#[path = "atlas_clips/film.rs"]
mod film;
#[cfg(windows)]
#[path = "atlas_clips/library.rs"]
mod library;
#[cfg(windows)]
#[path = "atlas_clips/viewer.rs"]
mod viewer;

#[cfg(windows)]
fn main() {
    use gpui::{AppContext as _, TitlebarOptions, WindowBounds, WindowOptions, px, size};
    if std::env::args().skip(1).eq(["--atlas-health-check"]) {
        std::process::exit(if library::icons_present() { 0 } else { 1 });
    }
    rf_win::window::set_app_id("dev.atlas.clips");
    gpui_platform::application().with_assets(library::Assets).run(|cx| {
        rf_ui::init(cx, rf_ui::Interface::Workspace);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(1120.), px(760.)), cx)),
            window_min_size: Some(size(px(860.), px(600.))),
            titlebar: Some(TitlebarOptions { title: Some("Atlas Clips".into()), ..Default::default() }),
            app_id: Some("dev.atlas.clips".into()),
            ..Default::default()
        };
        if cx.open_window_sync(options, |window, cx| cx.new(|cx| library::Library::new(window, cx))).is_err() {
            cx.quit();
        }
    });
}

#[cfg(not(windows))]
fn main() {}
