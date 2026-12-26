#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    if std::env::args().skip(1).collect::<Vec<_>>() == ["--atlas-close-legacy-files"] {
        if atlas_runtime::require_standard_token().is_err() || !atlas_runtime::bundled() { std::process::exit(1); }
        rf_win::single_instance::send_to("rustyfiles-search", "\u{1}quit");
        rf_win::single_instance::send_to("directlook", "\u{1}dl:quit");
        return;
    }
    // atlas (draws the decorations over the Dock and nothing else of rustyfiles is started)
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [flag, dock] = args.as_slice()
        && flag == "--atlas-decor"
    {
        rf_app::atlas_decor::run(dock);
        return;
    }
    // atlas (the Spotify widget is also a process of its own)
    #[cfg(windows)]
    if let [flag, dock] = args.as_slice()
        && flag == "--atlas-widgets"
    {
        rf_app::atlas_widgets::run(dock);
        return;
    }
    if let Err(error) = atlas_runtime::configure_files_process() {
        eprintln!("Atlas: {error}");
        return;
    }
    #[cfg(windows)]
    {
        let args: Vec<_> = std::env::args().skip(1).collect();
        if args.as_slice() == ["--atlas-close-files"] {
            if atlas_runtime::require_standard_token().is_err() || !atlas_runtime::bundled() { std::process::exit(1); }
            let name = format!("{}-search", rf_win::single_instance::instance_name());
            rf_win::single_instance::send_to(&name, "\u{1}quit");
            let look = std::env::var("RUSTYFILES_LOOK_INSTANCE").map(|value| format!("directlook-{value}")).unwrap_or_else(|_| "directlook".into());
            rf_win::single_instance::send_to(&look, "\u{1}dl:quit");
            return;
        }
        if args.as_slice() == ["--atlas-default-disable"] {
            if atlas_runtime::require_standard_token().is_err() || !atlas_runtime::bundled() {
                std::process::exit(1);
            }
            if let Err(error) = rf_win::default_fm::disable(rf_win::default_fm::CLASSES) {
                eprintln!("Atlas Files: {error}");
                std::process::exit(1);
            }
            return;
        }
        if args.first().is_some_and(|arg| arg == "--atlas-configure-desktop") {
            let result = match args.as_slice() {
                [_, mode] if mode == "enable" => rf_app::configure_atlas_desktop(true),
                [_, mode] if mode == "disable" => rf_app::configure_atlas_desktop(false),
                _ => Err(anyhow::anyhow!("expected enable or disable")),
            };
            if let Err(error) = result { eprintln!("Atlas Files: {error}"); std::process::exit(1); }
            return;
        }
    }
    rf_app::main();
    rf_app::end_after_pdf(0);
}
