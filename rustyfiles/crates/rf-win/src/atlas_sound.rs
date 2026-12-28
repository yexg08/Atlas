//! what the computer is playing right now (for the bars of the media card)
//!
//! the output is listened to as a loopback of the default device so anything that sounds moves the bars
//! only the last moment is kept in memory and nothing is ever written or sent

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, DEVICE_STATE_ACTIVE,
    IAudioCaptureClient, IAudioClient, IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::core::{Interface, PWSTR};

/// samples per second the sound is asked in (Windows converts it from whatever the device uses)
pub const RATE: u32 = 44_100;
const KEPT: usize = 4096;
const FLOAT: u16 = 3;
/// a program quieter than this is not playing anything
const AUDIBLE: f32 = 0.004;

/// a program that sounds without telling Windows what it plays
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub exe: PathBuf,
    pub name: String,
    /// its icon as square BGRA pixels
    pub icon: Option<(u32, Arc<Vec<u8>>)>,
}

#[derive(Default)]
struct Shared {
    listening: AtomicBool,
    looking: AtomicBool,
    heard: Mutex<(VecDeque<f32>, Option<Instant>)>,
    program: Mutex<Option<Program>>,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// listens on threads of its own until it is dropped
pub struct Ear(Arc<Shared>);

impl Ear {
    pub fn open() -> Ear {
        let shared = Arc::new(Shared::default());
        let (hears, looks) = (Arc::downgrade(&shared), Arc::downgrade(&shared));
        let started = std::thread::Builder::new().name("atlas-ear".into()).spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let mut complained = false;
            while let Some(shared) = hears.upgrade() {
                if !shared.listening.load(Ordering::Relaxed) {
                    drop(shared);
                    std::thread::sleep(Duration::from_millis(150));
                    continue;
                }
                if let Err(error) = hear(&shared) {
                    if !std::mem::replace(&mut complained, true) {
                        log::warn!("atlas sound: the output cannot be heard: {error}");
                    }
                    drop(shared);
                    std::thread::sleep(Duration::from_secs(2));
                }
            }
        });
        let looked = std::thread::Builder::new().name("atlas-programs".into()).spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let mut steady = Steady::default();
            while let Some(shared) = looks.upgrade() {
                if shared.looking.load(Ordering::Relaxed) {
                    let loudest = loudest_program().unwrap_or_default();
                    let change = steady.step(loudest);
                    if let Some(next) = change {
                        *lock(&shared.program) = next.map(describe);
                    }
                } else if steady != Steady::default() {
                    steady = Steady::default();
                    *lock(&shared.program) = None;
                }
                drop(shared);
                std::thread::sleep(Duration::from_millis(600));
            }
        });
        for error in [started.err(), looked.err()].into_iter().flatten() {
            log::warn!("atlas sound: a thread did not start: {error}");
        }
        Ear(shared)
    }

    /// whether the sound itself is wanted (the device is only opened while it is)
    pub fn listen(&self, on: bool) {
        self.0.listening.store(on, Ordering::Relaxed);
    }

    /// whether to look for a program that sounds
    pub fn look(&self, on: bool) {
        self.0.looking.store(on, Ordering::Relaxed);
    }

    pub fn program(&self) -> Option<Program> {
        lock(&self.0.program).clone()
    }

    /// the newest `count` samples as mono (silence when nothing has sounded for a moment)
    pub fn window(&self, count: usize) -> Vec<f32> {
        let heard = lock(&self.0.heard);
        // a loopback sends nothing at all while no program plays
        if heard.1.is_none_or(|at| at.elapsed() > Duration::from_millis(120)) {
            return vec![0.0; count];
        }
        let missing = count.saturating_sub(heard.0.len());
        let mut out = vec![0.0; missing];
        out.extend(heard.0.iter().skip(heard.0.len().saturating_sub(count)));
        out
    }
}

/// the program that has sounded for a while (a short beep of another one does not take its place)
#[derive(Debug, Default, PartialEq)]
struct Steady {
    shown: Option<PathBuf>,
    next: Option<PathBuf>,
    seen: u8,
    missed: u8,
}

impl Steady {
    /// takes the loudest program of this moment and tells the new one to show when it changes
    fn step(&mut self, loudest: Option<PathBuf>) -> Option<Option<PathBuf>> {
        if loudest.is_some() && loudest == self.shown {
            (self.next, self.seen, self.missed) = (None, 0, 0);
            return None;
        }
        self.missed = self.missed.saturating_add(1);
        if loudest.is_some() {
            self.seen = if loudest == self.next { self.seen + 1 } else { 1 };
            self.next = loudest;
            if self.seen >= 3 {
                *self = Steady { shown: self.next.take(), ..Default::default() };
                return Some(self.shown.clone());
            }
        }
        if self.shown.is_some() && self.missed >= 6 {
            self.shown = None;
            return Some(None);
        }
        None
    }
}

fn devices() -> windows::core::Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn id_of(device: &IMMDevice) -> String {
    unsafe {
        let Ok(id) = device.GetId() else { return String::new() };
        let text = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0 as *const _));
        text
    }
}

/// hears the default output until nobody listens or another output takes its place
fn hear(shared: &Shared) -> windows::core::Result<()> {
    let list = devices()?;
    unsafe {
        let device = list.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let opened = id_of(&device);
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let format = WAVEFORMATEX { wFormatTag: FLOAT, nChannels: 2, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 8, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 };
        let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &format, None)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        let mut checked = Instant::now();
        while shared.listening.load(Ordering::Relaxed) {
            while capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut about) = (std::ptr::null_mut::<u8>(), 0_u32, 0_u32);
                capture.GetBuffer(&mut data, &mut frames, &mut about, None, None)?;
                if !data.is_null() && frames > 0 && about & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 {
                    let stereo = std::slice::from_raw_parts(data.cast::<f32>(), frames as usize * 2);
                    keep(&mut lock(&shared.heard), stereo);
                }
                capture.ReleaseBuffer(frames)?;
            }
            // headphones were plugged in or another output was chosen
            if checked.elapsed() > Duration::from_secs(2) {
                checked = Instant::now();
                if list.GetDefaultAudioEndpoint(eRender, eConsole).is_ok_and(|now| id_of(&now) != opened) {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        let _ = client.Stop();
    }
    Ok(())
}

fn keep(heard: &mut (VecDeque<f32>, Option<Instant>), stereo: &[f32]) {
    heard.0.extend(stereo.as_chunks::<2>().0.iter().map(|[left, right]| (left + right) / 2.0).map(|sample| if sample.is_finite() { sample } else { 0.0 }));
    let extra = heard.0.len().saturating_sub(KEPT);
    heard.0.drain(..extra);
    heard.1 = Some(Instant::now());
}

fn file_of(process: u32) -> Option<PathBuf> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) }.ok()?;
    let mut buffer = [0_u16; 1024];
    let mut length = buffer.len() as u32;
    let read = unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length) };
    let _ = unsafe { CloseHandle(handle) };
    read.ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(&buffer[..length as usize])))
}

/// the file of the program that sounds the most on any output (the sounds of Windows itself do not count)
fn loudest_program() -> windows::core::Result<Option<PathBuf>> {
    let mut loudest = (AUDIBLE, None);
    unsafe {
        // listening to an output gives this process a session there that is as loud as everything it hears
        let own = GetCurrentProcessId();
        let outputs = devices()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for output in 0..outputs.GetCount()? {
            let Ok(manager) = outputs.Item(output)?.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { continue };
            let sessions = manager.GetSessionEnumerator()?;
            for index in 0..sessions.GetCount()? {
                let Ok(control) = sessions.GetSession(index)?.cast::<IAudioSessionControl2>() else { continue };
                let peak = control.cast::<IAudioMeterInformation>().and_then(|meter| meter.GetPeakValue()).unwrap_or(0.0);
                if peak <= loudest.0 || control.IsSystemSoundsSession() == S_OK {
                    continue;
                }
                if let Some(file) = control.GetProcessId().ok().filter(|process| *process != own).and_then(file_of) {
                    loudest = (peak, Some(file));
                }
            }
        }
    }
    Ok(loudest.1)
}

fn describe(exe: PathBuf) -> Program {
    let named = crate::dock::launch::known_names(None, Some(&exe)).description;
    let name = named.unwrap_or_else(|| exe.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default());
    let icon = crate::dock::icons::icon_bgra(&crate::dock::model::IconSource::File(exe.clone()), 96).ok().map(|icon| (icon.width, Arc::new(icon.data)));
    Program { exe, name, icon }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_sound_keeps_only_the_last_moment_as_mono() {
        let ear = Ear(Arc::new(Shared::default()));
        assert_eq!(ear.window(4), [0.0; 4]);
        keep(&mut lock(&ear.0.heard), &[0.5, 0.1, f32::NAN, 0.0]);
        let heard = ear.window(4);
        assert_eq!(&heard[..2], [0.0, 0.0]);
        assert!((heard[2] - 0.3).abs() < 1e-6 && heard[3] == 0.0);
        keep(&mut lock(&ear.0.heard), &vec![0.2; KEPT * 4]);
        assert_eq!(lock(&ear.0.heard).0.len(), KEPT);
        lock(&ear.0.heard).1 = Instant::now().checked_sub(Duration::from_secs(1));
        assert_eq!(ear.window(3), [0.0; 3], "nothing has sounded for a while");
    }

    #[test]
    fn atlas_sound_shows_a_program_only_when_it_keeps_sounding() {
        let (game, chat) = (Some(PathBuf::from("game.exe")), Some(PathBuf::from("chat.exe")));
        let mut steady = Steady::default();
        assert_eq!(steady.step(game.clone()), None);
        assert_eq!(steady.step(game.clone()), None);
        assert_eq!(steady.step(game.clone()), Some(game.clone()));
        // a beep of another program and a short silence change nothing
        assert_eq!(steady.step(chat.clone()), None);
        assert_eq!(steady.step(None), None);
        assert_eq!(steady.step(game.clone()), None);
        assert_eq!(steady.shown, game);
        for _ in 0..5 {
            assert_eq!(steady.step(None), None);
        }
        assert_eq!(steady.step(None), Some(None));
        assert_eq!(steady.step(None), None);
    }

    /// opens the real output of this computer (`cargo test atlas_sound_hears -- --ignored --nocapture`)
    #[test]
    #[ignore]
    fn atlas_sound_hears_this_computer() {
        let ear = Ear::open();
        ear.listen(true);
        ear.look(true);
        for _ in 0..8 {
            std::thread::sleep(Duration::from_millis(500));
            let peak = ear.window(1024).into_iter().fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
            println!("peak {peak:.3} program {:?}", ear.program().map(|program| (program.name, program.icon.is_some())));
        }
        println!("session {:?}", crate::sysstatus::media::read_once().session.map(|session| (session.app, session.title, session.playing)));
    }
}
