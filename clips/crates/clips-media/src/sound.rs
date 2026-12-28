//! lo que suena (todo o un solo programa) y el microfono

use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use clips_core::timeline::{Stitcher, Timeline};
use clips_core::{RATE, frame_at};
use windows::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0};
use windows::Win32::System::Com::{BLOB, CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::{Interface, Ref, implement};

use crate::{Result, Step};

pub type Line = Arc<Mutex<Timeline>>;

pub enum Source {
    /// todo lo que suena por la salida elegida en Windows
    Output,
    Microphone,
    /// un programa y sus hijos (se busca de nuevo si se cierra)
    Program(Box<dyn Fn() -> Option<u32> + Send>),
    /// el juego de ahora (cero si no hay y se cambia a otro en cuanto aparece)
    Game(Arc<AtomicU32>),
}

/// escucha en un hilo propio hasta que se suelta
pub struct Listener {
    stop: Arc<AtomicBool>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

const FORMAT: WAVEFORMATEX = WAVEFORMATEX {
    // muestras con decimales
    wFormatTag: 3,
    nChannels: 2,
    nSamplesPerSec: RATE,
    nAvgBytesPerSec: RATE * 8,
    nBlockAlign: 8,
    wBitsPerSample: 32,
    cbSize: 0,
};

/// medio segundo de margen
const ROOM: i64 = clips_core::SECOND / 2;

struct Open {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    /// el aparato que se esta usando (para notar si cambia)
    device: String,
    process: Option<u32>,
}

impl Drop for Open {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

fn default_device(flow: EDataFlow) -> windows::core::Result<(IMMDevice, String)> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(flow, eConsole)?;
        let id = device.GetId()?;
        let name = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0.cast()));
        Ok((device, name))
    }
}

fn started(client: IAudioClient, flags: u32, device: String, process: Option<u32>) -> Result<Open> {
    let flags = flags | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    unsafe {
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, ROOM, 0, &FORMAT, None).step("abrir el sonido")?;
        let capture: IAudioCaptureClient = client.GetService().step("abrir el sonido")?;
        client.Start().step("escuchar")?;
        Ok(Open { client, capture, device, process })
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(Arc<(Mutex<bool>, Condvar)>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
        *self.0.0.lock().unwrap_or_else(|broken| broken.into_inner()) = true;
        self.0.1.notify_all();
        Ok(())
    }
}

/// el sonido de un programa (Windows 11 o la compilacion 20348)
fn program_client(process: u32) -> Result<IAudioClient> {
    let params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: process, ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE },
        },
    };
    // el sistema no debe liberar estos datos porque son nuestros
    let variant = ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 { blob: BLOB { cbSize: size_of_val(&params) as u32, pBlobData: (&raw const params).cast_mut().cast() } },
            }),
        },
    });
    let state = Arc::new((Mutex::new(false), Condvar::new()));
    let handler: IActivateAudioInterfaceCompletionHandler = Done(state.clone()).into();
    let operation = unsafe { ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*variant), &handler) }.step("sonido del programa")?;
    let done = state.0.lock().unwrap_or_else(|broken| broken.into_inner());
    let (done, _) = state.1.wait_timeout_while(done, Duration::from_secs(3), |done| !*done).unwrap_or_else(|broken| broken.into_inner());
    if !*done {
        return Err("Windows no respondio al pedir el sonido del programa".into());
    }
    let (mut result, mut unknown) = (windows::core::HRESULT(0), None);
    unsafe { operation.GetActivateResult(&mut result, &mut unknown) }.step("sonido del programa")?;
    result.ok().step("sonido del programa")?;
    unknown.ok_or("sonido del programa")?.cast().step("sonido del programa")
}

fn open(source: &Source) -> Result<Open> {
    match source {
        Source::Output | Source::Microphone => {
            let output = matches!(source, Source::Output);
            let (device, name) = default_device(if output { eRender } else { eCapture }).step("no hay aparato de sonido")?;
            let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }.step("aparato de sonido")?;
            started(client, if output { AUDCLNT_STREAMFLAGS_LOOPBACK } else { 0 }, name, None)
        }
        Source::Program(_) | Source::Game(_) => {
            let process = match source {
                Source::Program(find) => find().ok_or("el programa no está abierto")?,
                Source::Game(game) => Some(game.load(Ordering::Relaxed)).filter(|game| *game != 0).ok_or("no hay un juego abierto")?,
                _ => return Err("no es un programa".into()),
            };
            started(program_client(process)?, AUDCLNT_STREAMFLAGS_LOOPBACK, String::new(), Some(process))
        }
    }
}

fn ended(process: u32) -> bool {
    match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, process) } {
        Ok(handle) => {
            let running = unsafe { WaitForSingleObject(handle, 0) } == WAIT_TIMEOUT;
            let _ = unsafe { CloseHandle(handle) };
            !running
        }
        // sin permiso para mirar no quiere decir que se haya cerrado
        Err(error) => error.code() == windows::Win32::Foundation::E_INVALIDARG,
    }
}

/// si hay que volver a abrir (otros audifonos o el programa se cerro)
fn changed(source: &Source, open: &Open) -> bool {
    match source {
        Source::Output => default_device(eRender).is_ok_and(|(_, name)| name != open.device),
        Source::Microphone => default_device(eCapture).is_ok_and(|(_, name)| name != open.device),
        Source::Program(_) => open.process.is_some_and(ended),
        Source::Game(game) => open.process != Some(game.load(Ordering::Relaxed)) || open.process.is_some_and(ended),
    }
}

fn read(open: &Open, stitcher: &mut Stitcher, lines: &[Line]) -> windows::core::Result<()> {
    loop {
        let (mut data, mut frames, mut flags, mut when) = (std::ptr::null_mut(), 0, 0, 0);
        if unsafe { open.capture.GetNextPacketSize() }? == 0 {
            return Ok(());
        }
        unsafe { open.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut when)) }?;
        if frames > 0 {
            let at = if when == 0 || flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0 {
                frame_at(crate::now()) - i64::from(frames)
            } else {
                frame_at(when as i64)
            };
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 {
                // SAFETY (Windows entrega `frames` muestras de dos canales con decimales)
                let stereo = unsafe { std::slice::from_raw_parts(data.cast::<f32>(), frames as usize * 2) };
                let (place, stereo) = stitcher.place(at, stereo);
                for line in lines {
                    line.lock().unwrap_or_else(|broken| broken.into_inner()).add(place, &stereo);
                }
            }
        }
        unsafe { open.capture.ReleaseBuffer(frames) }?;
    }
}

/// empieza a escuchar y deja el sonido en cada linea
pub fn listen(source: Source, lines: Vec<Line>, trouble: impl Fn(Option<String>) + Send + 'static) -> Listener {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let spawned = std::thread::Builder::new().name("clips-sonido".into()).spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        while !flag.load(Ordering::Relaxed) {
            let open = match open(&source) {
                Ok(open) => open,
                Err(why) => {
                    trouble(Some(why));
                    // se intenta de nuevo sin gastar (quiza enchufen algo o abran el programa)
                    for _ in 0..20 {
                        if flag.load(Ordering::Relaxed) {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    continue;
                }
            };
            trouble(None);
            let mut stitcher = Stitcher::default();
            let mut looks = 0_u32;
            while !flag.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(20));
                looks += 1;
                if read(&open, &mut stitcher, &lines).is_err() || (looks.is_multiple_of(50) && changed(&source, &open)) {
                    break;
                }
            }
        }
    });
    debug_assert!(spawned.is_ok());
    Listener { stop }
}
