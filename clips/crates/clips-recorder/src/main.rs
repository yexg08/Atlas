//! el grabador de atlas clips (sin ventanas propias salvo el aviso y el icono junto al reloj)
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod discord;
#[cfg(windows)]
mod notice;
#[cfg(windows)]
mod pipe;
#[cfg(windows)]
mod tray;
mod watch;
#[cfg(windows)]
mod world;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // `--orden guardar` habla con el grabador que ya esta abierto
    if let [flag, word] = args.as_slice()
        && flag == "--orden"
    {
        let state = clips_core::remote::Order::parse(word).and_then(clips_core::remote::send);
        if let Some(state) = &state {
            println!("{state:#?}");
        }
        std::process::exit(i32::from(state.is_none()));
    }
    #[cfg(windows)]
    app::run();
}
