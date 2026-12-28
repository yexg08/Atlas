//! reproducir un clip (el sonido marca el paso y la imagen lo sigue)

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use clips_core::mp4::Movie;
use clips_core::{RATE, SECOND, frame_at, ticks_at};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};

use crate::read::{Picture, SoundReader, VideoReader};
use crate::{Result, Step, now};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub playing: bool,
    pub at: i64,
    pub length: i64,
    pub ended: bool,
}

struct Control {
    playing: bool,
    at: i64,
    ended: bool,
    volume: f32,
    /// pista de sonido (`None` si el clip no tiene)
    track: Option<usize>,
    /// cambia con cada salto para tirar lo que estaba preparado
    jump: u64,
    /// se detiene al llegar aqui
    until: i64,
}

struct Shared {
    control: Mutex<Control>,
    ready: Mutex<VecDeque<(u64, Arc<Picture>)>>,
    shown: Mutex<Option<Arc<Picture>>>,
    stop: AtomicBool,
    trouble: Mutex<Option<String>>,
    length: i64,
}

pub struct Player {
    shared: Arc<Shared>,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// imagenes preparadas por adelantado
const AHEAD: usize = 6;

impl Player {
    pub fn open(path: &Path, movie: &Movie, most: (u32, u32)) -> Player {
        let track = movie.sounds().next().map(|(index, _)| index);
        let control = Control { playing: false, at: 0, ended: false, volume: 1.0, track, jump: 1, until: movie.length };
        let shared = Arc::new(Shared {
            control: Mutex::new(control),
            ready: Mutex::default(),
            shown: Mutex::default(),
            stop: AtomicBool::new(false),
            trouble: Mutex::default(),
            length: movie.length,
        });
        for (name, work) in [("clips-ver", see as fn(&Shared, PathBuf, Movie, (u32, u32)) -> Result<()>), ("clips-oir", hear)] {
            let (shared, path, movie) = (shared.clone(), path.to_path_buf(), movie.clone());
            let _ = std::thread::Builder::new().name(name.into()).spawn(move || {
                if let Err(why) = crate::prepare().and_then(|()| work(&shared, path, movie, most)) {
                    *lock(&shared.trouble) = Some(why);
                }
            });
        }
        Player { shared }
    }

    pub fn state(&self) -> State {
        let control = lock(&self.shared.control);
        State { playing: control.playing, at: control.at, length: self.shared.length, ended: control.ended }
    }

    pub fn trouble(&self) -> Option<String> {
        lock(&self.shared.trouble).clone()
    }

    pub fn play(&self, on: bool) {
        let mut control = lock(&self.shared.control);
        if on && (control.ended || control.at >= control.until) {
            control.at = 0;
            control.jump += 1;
        }
        control.ended = false;
        control.playing = on;
    }

    pub fn seek(&self, at: i64) {
        let mut control = lock(&self.shared.control);
        control.at = at.clamp(0, self.shared.length);
        control.ended = false;
        control.jump += 1;
    }

    pub fn set_until(&self, until: i64) {
        lock(&self.shared.control).until = until.clamp(0, self.shared.length);
    }

    pub fn set_volume(&self, volume: f32) {
        lock(&self.shared.control).volume = volume.clamp(0.0, 1.0);
    }

    pub fn set_track(&self, track: usize) {
        let mut control = lock(&self.shared.control);
        if control.track != Some(track) {
            control.track = Some(track);
            control.jump += 1;
        }
    }

    pub fn track(&self) -> Option<usize> {
        lock(&self.shared.control).track
    }

    /// la imagen que toca ahora
    pub fn picture(&self) -> Option<Arc<Picture>> {
        let (at, jump) = {
            let control = lock(&self.shared.control);
            (control.at, control.jump)
        };
        let mut ready = lock(&self.shared.ready);
        let mut shown = lock(&self.shared.shown);
        while ready.front().is_some_and(|(from, picture)| *from != jump || picture.at <= at + SECOND / 200) {
            if let Some((from, picture)) = ready.pop_front()
                && from == jump
            {
                *shown = Some(picture);
            }
        }
        shown.clone()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

fn see(shared: &Shared, path: PathBuf, _: Movie, most: (u32, u32)) -> Result<()> {
    let mut reader = VideoReader::open(&path, most)?;
    let (mut jump, mut over) = (0, false);
    let mut from = 0;
    while !shared.stop.load(Ordering::Relaxed) {
        let (wanted, at) = {
            let control = lock(&shared.control);
            (control.jump, control.at)
        };
        if wanted != jump {
            (jump, over, from) = (wanted, false, at);
            reader.seek(at)?;
            lock(&shared.ready).clear();
        }
        if over || lock(&shared.ready).len() >= AHEAD {
            std::thread::sleep(Duration::from_millis(4));
            continue;
        }
        // desde el fotograma clave se avanza hasta el momento pedido y se queda la ultima imagen de antes
        let mut before = None;
        loop {
            match reader.next()? {
                Some(picture) if picture.at < from && lock(&shared.control).jump == jump => before = Some(picture),
                Some(picture) => {
                    let mut ready = lock(&shared.ready);
                    ready.extend(before.take().map(|picture| (jump, Arc::new(picture))));
                    ready.push_back((jump, Arc::new(picture)));
                    from = i64::MIN;
                    break;
                }
                None => {
                    lock(&shared.ready).extend(before.take().map(|picture| (jump, Arc::new(picture))));
                    over = true;
                    break;
                }
            }
        }
    }
    Ok(())
}

struct Speaker {
    client: IAudioClient,
    render: IAudioRenderClient,
    room: u32,
}

impl Speaker {
    fn open() -> Result<Speaker> {
        let format = WAVEFORMATEX { wFormatTag: 3, nChannels: 2, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 8, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 };
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).step("sonido")?;
            let client: IAudioClient = devices.GetDefaultAudioEndpoint(eRender, eConsole).and_then(|device| device.Activate(CLSCTX_ALL, None)).step("no hay salida de sonido")?;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, SECOND / 10, 0, &format, None).step("sonido")?;
            let render: IAudioRenderClient = client.GetService().step("sonido")?;
            let room = client.GetBufferSize().step("sonido")?;
            Ok(Speaker { client, render, room })
        }
    }

    fn waiting(&self) -> windows::core::Result<u32> {
        unsafe { self.client.GetCurrentPadding() }
    }

    fn write(&self, stereo: &[f32]) -> windows::core::Result<()> {
        let frames = (stereo.len() / 2) as u32;
        unsafe {
            let to = self.render.GetBuffer(frames)?;
            // SAFETY (Windows da sitio para `frames` muestras de dos canales)
            std::ptr::copy_nonoverlapping(stereo.as_ptr(), to.cast::<f32>(), stereo.len());
            self.render.ReleaseBuffer(frames, 0)
        }
    }
}

/// lleva la cuenta del tiempo (con sonido si lo hay)
fn hear(shared: &Shared, path: PathBuf, movie: Movie, _: (u32, u32)) -> Result<()> {
    let mut speaker = Speaker::open().ok();
    let mut reader: Option<SoundReader> = None;
    let mut queue: VecDeque<f32> = VecDeque::new();
    let (mut jump, mut running, mut last) = (0, false, now());
    // la siguiente muestra que se manda a la salida
    let mut next = 0_i64;
    while !shared.stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(5));
        let time = now();
        let (wanted, at, playing, volume, track, until) = {
            let control = lock(&shared.control);
            (control.jump, control.at, control.playing, control.volume, control.track, control.until)
        };
        if wanted != jump {
            jump = wanted;
            queue.clear();
            next = frame_at(at);
            if let Some(speaker) = &speaker {
                let _ = unsafe { speaker.client.Stop() };
                let _ = unsafe { speaker.client.Reset() };
            }
            running = false;
            // sin sonido el clip se ve igual y se dice por que
            reader = track.and_then(|track| SoundReader::open(&path, &movie, track).map_err(|why| *lock(&shared.trouble) = Some(why)).ok());
            if let Some(reader) = &mut reader {
                reader.seek(at)?;
            }
        }
        if playing != running {
            running = playing;
            if let Some(speaker) = &speaker {
                let _ = if playing { unsafe { speaker.client.Start() } } else { unsafe { speaker.client.Stop() } };
            }
            last = time;
        }
        if !playing {
            continue;
        }
        let position = match &speaker {
            Some(output) => {
                let Ok(waiting) = output.waiting() else {
                    // cambio la salida de sonido y se abre la nueva
                    speaker = Speaker::open().ok();
                    running = false;
                    next = frame_at(at);
                    queue.clear();
                    continue;
                };
                let free = (output.room - waiting) as usize;
                while queue.len() < free * 2 {
                    match reader.as_mut().map(SoundReader::next).transpose()?.flatten() {
                        Some((from, stereo)) => {
                            // lo de antes del salto no se oye y un hueco es silencio
                            let head = next + (queue.len() / 2) as i64;
                            if from > head {
                                queue.extend(std::iter::repeat_n(0.0, ((from - head) * 2) as usize));
                            }
                            queue.extend(stereo.into_iter().skip(((head - from).max(0) * 2) as usize));
                        }
                        None => queue.extend(std::iter::repeat_n(0.0, free * 2 - queue.len())),
                    }
                }
                if free > 0 {
                    let part: Vec<f32> = queue.drain(..free * 2).map(|value| value * volume).collect();
                    if output.write(&part).is_ok() {
                        next += free as i64;
                    }
                }
                let waiting = output.waiting().unwrap_or(0);
                ticks_at(next - i64::from(waiting))
            }
            None => at + (time - last),
        };
        last = time;
        let mut control = lock(&shared.control);
        if control.jump == jump {
            control.at = position.clamp(0, shared.length);
            if control.at >= until {
                control.at = until;
                control.playing = false;
                control.ended = true;
            }
        }
    }
    Ok(())
}
