//! how loud one program is playing right now (the peak meter of its audio sessions)
//!
//! nothing is recorded or captured and only a number between 0 and 1 is read

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator, eRender};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::core::{Interface, PWSTR};

fn file_name_of(process: u32) -> Option<String> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) }.ok()?;
    let mut buffer = [0_u16; 520];
    let mut length = buffer.len() as u32;
    let read = unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length) };
    let _ = unsafe { CloseHandle(handle) };
    read.ok()?;
    let path = String::from_utf16_lossy(&buffer[..length as usize]);
    path.rsplit('\\').next().map(str::to_string)
}

/// the meters of every session the program has on any output (it may have chosen one that is not the default)
fn meters(program: &str) -> windows::core::Result<Vec<IAudioMeterInformation>> {
    let mut found = Vec::new();
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let outputs = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for output in 0..outputs.GetCount()? {
            let Ok(manager) = outputs.Item(output)?.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { continue };
            let sessions = manager.GetSessionEnumerator()?;
            for index in 0..sessions.GetCount()? {
                let Ok(control) = sessions.GetSession(index)?.cast::<IAudioSessionControl2>() else { continue };
                let Ok(process) = control.GetProcessId() else { continue };
                if file_name_of(process).is_some_and(|name| name.eq_ignore_ascii_case(program))
                    && let Ok(meter) = control.cast::<IAudioMeterInformation>()
                {
                    found.push(meter);
                }
            }
        }
    }
    Ok(found)
}

/// follows the loudness of a program on a thread of its own while `listening` is set
///
/// the level is left in `level` as the bits of a `f32` from 0 to 1
pub fn follow(program: &'static str, listening: Arc<AtomicBool>, level: Arc<AtomicU32>) {
    let spawned = std::thread::Builder::new().name("atlas-meter".into()).spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut found: Vec<IAudioMeterInformation> = Vec::new();
        let mut looked: Option<Instant> = None;
        loop {
            if !listening.load(Ordering::Relaxed) {
                found.clear();
                looked = None;
                level.store(0, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            // sessions come and go with the songs and the output
            if looked.is_none_or(|at| at.elapsed() >= Duration::from_secs(2)) {
                looked = Some(Instant::now());
                found = meters(program).unwrap_or_default();
            }
            let peak = found.iter().filter_map(|meter| unsafe { meter.GetPeakValue() }.ok()).fold(0.0_f32, f32::max);
            level.store(peak.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(33));
        }
    });
    if let Err(error) = spawned {
        log::warn!("atlas meter: the thread did not start: {error}");
    }
}
