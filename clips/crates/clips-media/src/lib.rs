//! captura sonido y codificadores de Windows para atlas clips
//!
//! solo se usan las funciones publicas de captura de Windows (nada entra en otros programas)
#![cfg(windows)]

pub mod aac;
pub mod capture;
pub mod engine;
pub mod export;
pub mod gpu;
pub mod play;
pub mod process;
pub mod read;
pub mod scale;
pub mod sound;
pub mod video;

use windows::Win32::Media::MediaFoundation::{MF_VERSION, MFSTARTUP_LITE, MFStartup};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

pub type Result<T> = std::result::Result<T, String>;

/// dice en que paso fallo algo
pub(crate) trait Step<T> {
    fn step(self, what: &str) -> Result<T>;
}

impl<T> Step<T> for windows::core::Result<T> {
    fn step(self, what: &str) -> Result<T> {
        self.map_err(|error| format!("{what} ({error})"))
    }
}

/// el reloj de todo (el mismo que usan la captura y el sonido de Windows)
pub fn now() -> i64 {
    static RATE: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    let rate = *RATE.get_or_init(|| {
        let mut rate = 0;
        let _ = unsafe { QueryPerformanceFrequency(&mut rate) };
        rate.max(1)
    });
    let mut count = 0;
    let _ = unsafe { QueryPerformanceCounter(&mut count) };
    (i128::from(count) * i128::from(clips_core::SECOND) / i128::from(rate)) as i64
}

/// prepara el hilo que va a usar Windows
pub fn prepare() -> Result<()> {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) }.step("Media Foundation")
}
