//! un destello y un pitido a la vez para medir si el clip los junta (`palmada <archivo.mp4>`)

use clips_core::settings::Settings;
use clips_media::capture::Target;
use clips_media::engine::{Engine, Plan};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

fn paint(window: HWND, white: bool) {
    unsafe {
        let screen = GetDC(Some(window));
        let brush = CreateSolidBrush(COLORREF(if white { 0xFF_FFFF } else { 0 }));
        FillRect(screen, &RECT { left: 0, top: 0, right: 160, bottom: 160 }, brush);
        let _ = DeleteObject(brush.into());
        ReleaseDC(Some(window), screen);
        let _ = GdiFlush();
    }
}

fn main() {
    let path = std::path::PathBuf::from(std::env::args().nth(1).expect("archivo"));
    clips_media::prepare().unwrap();
    let monitor = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }.0 as isize;
    let window = unsafe {
        CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), w!(""), WS_POPUP | WS_VISIBLE, 0, 0, 160, 160, None, None, None, None).unwrap()
    };
    paint(window, false);
    let engine = Engine::start(Plan { target: Target::Monitor(monitor), monitor, settings: Settings::default(), game: std::sync::Arc::default(), chat: None });
    let (client, render) = unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
        let client: IAudioClient = devices.GetDefaultAudioEndpoint(eRender, eConsole).unwrap().Activate(CLSCTX_ALL, None).unwrap();
        let format = WAVEFORMATEX { wFormatTag: 3, nChannels: 2, nSamplesPerSec: 48_000, nAvgBytesPerSec: 384_000, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 };
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 2_000_000, 0, &format, None).unwrap();
        let render: IAudioRenderClient = client.GetService().unwrap();
        client.Start().unwrap();
        (client, render)
    };
    std::thread::sleep(std::time::Duration::from_millis(1500));
    for clap in 0..8 {
        paint(window, true);
        unsafe {
            println!("palmada {clap} cola {} ms", client.GetCurrentPadding().unwrap() / 48);
            let data = render.GetBuffer(2400).unwrap().cast::<f32>();
            for index in 0..2400 {
                let value = (index as f32 * 1000.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.03;
                *data.add(index * 2) = value;
                *data.add(index * 2 + 1) = value;
            }
            render.ReleaseBuffer(2400, 0).unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        paint(window, false);
        std::thread::sleep(std::time::Duration::from_millis(600));
    }
    println!("{:?}", engine.save(path).recv());
}
