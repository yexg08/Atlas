#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! DirectLook: Hızlı Bakış, rustyfiles'tan ayrı süreç.

fn main() {
    if let Err(error) = atlas_runtime::configure_files_process() {
        eprintln!("Atlas: {error}");
        return;
    }
    rf_app::look::app::main();
}
