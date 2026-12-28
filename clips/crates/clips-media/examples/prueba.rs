//! prueba de consola (graba unos segundos de la pantalla y dice cuanto costo)
//!
//! `prueba <archivo.mp4> <segundos> [programa del chat]`

use clips_core::settings::Settings;
use clips_media::capture::Target;
use clips_media::engine::{Engine, Plan};
use windows::Win32::Foundation::{FILETIME, POINT};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

fn processor() -> u64 {
    let mut times = [FILETIME::default(); 4];
    let [a, b, kernel, user] = &mut times;
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), a, b, kernel, user) };
    let ticks = |time: &FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    ticks(kernel) + ticks(user)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = std::path::PathBuf::from(args.next().expect("archivo"));
    let seconds: u64 = args.next().and_then(|text| text.parse().ok()).unwrap_or(10);
    let chat = args.next();
    for adapter in clips_media::gpu::adapters() {
        if let Ok(gpu) = clips_media::gpu::Gpu::open(&adapter) {
            let outputs: Vec<isize> = (0..).map_while(|index| unsafe { adapter.EnumOutputs(index) }.ok()).filter_map(|output| unsafe { output.GetDesc() }.ok()).map(|desc| desc.Monitor.0 as isize).collect();
            println!("grafica {} {:04x} pantallas {outputs:?}", gpu.name, gpu.vendor);
        }
    }
    let monitor = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }.0 as isize;
    println!("pantalla principal {monitor}");
    // `JUEGO` es el numero de un programa y entonces solo se oye ese
    let game: u32 = std::env::var("JUEGO").ok().and_then(|text| text.parse().ok()).unwrap_or(0);
    let mut settings = Settings { hevc: std::env::var_os("HEVC").is_some(), ..Settings::default() };
    if let Some(fps) = std::env::var("FPS").ok().and_then(|fps| fps.parse().ok()) {
        settings.fps = fps;
    }
    if game != 0 {
        settings.sounds = clips_core::settings::Sounds::Game;
    }
    let find = chat.map(|name| Box::new(move || clips_media::process::root_of(&name)) as clips_media::engine::Finder);
    let engine = Engine::start(Plan { target: Target::Monitor(monitor), monitor, settings, game: std::sync::Arc::new(game.into()), chat: find });
    std::thread::sleep(std::time::Duration::from_secs(1));
    let before = (processor(), clips_media::now());
    let long = std::env::var_os("LARGA").is_some().then(|| engine.record(path.with_file_name("larga.mp4")));
    if let Some((started, _)) = &long {
        println!("grabar: {:?}", started.recv());
    }
    std::thread::sleep(std::time::Duration::from_secs(seconds));
    let used = (processor() - before.0) as f64 / (clips_media::now() - before.1) as f64;
    println!("{:#?}", engine.status());
    println!("procesador {:.2} % de un nucleo", used * 100.0);
    println!("clip: {:?}", engine.save(path.clone()).recv());
    if let Some((_, end)) = long {
        engine.finish();
        println!("larga: {:?}", end.recv());
    }
    println!("fin: {:?}", engine.status().ended);
}
