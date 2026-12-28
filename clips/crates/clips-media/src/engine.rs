//! une la imagen el sonido y el bufer (un solo hilo marca el paso)

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

use clips_core::journal::Journal;
use clips_core::mp4::Format;
use clips_core::reel::{Reel, Sample, Take};
use clips_core::settings::{Settings, Sounds};
use clips_core::timeline::Timeline;
use clips_core::{BLOCK, SECOND, frame_at};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, GetCurrentThread, SetThreadPriority, SetWaitableTimer, THREAD_PRIORITY_HIGHEST, TIMER_ALL_ACCESS, WaitForSingleObject,
};

use crate::aac::AacEncoder;
use crate::capture::{Capture, Target};
use crate::gpu::Gpu;
use crate::scale::Scaler;
use crate::sound::{Line, Listener, Source, listen};
use crate::video::{Spec, VideoEncoder};
use crate::{Result, now};

/// lo que espera el sonido antes de codificarse (los aparatos lo entregan un poco tarde)
const LATE: i64 = SECOND * 15 / 100;
/// sin ninguna imagen en este tiempo la captura no sirve
const BLIND: i64 = SECOND * 3;

pub type Finder = Box<dyn Fn() -> Option<u32> + Send>;

pub struct Plan {
    pub target: Target,
    /// la pantalla donde esta (decide la grafica)
    pub monitor: isize,
    pub settings: Settings,
    /// programa del juego (cero si no hay uno y puede cambiar mientras se graba)
    pub game: Arc<AtomicU32>,
    /// busca el programa del chat de voz
    pub chat: Option<Finder>,
}

/// como termino de guardarse algo
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub path: PathBuf,
    /// segundos de video
    pub length: f64,
    pub bytes: u64,
    /// milisegundos desde la orden hasta el archivo completo
    pub took: u64,
}

enum Order {
    Save { path: PathBuf, asked: i64, done: Sender<Result<Saved>> },
    Record { path: PathBuf, started: Sender<Result<()>>, done: Sender<Result<Saved>> },
    Finish,
    Pause(bool),
    Seconds(u32),
    Stop,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub encoder: String,
    pub gpu: String,
    pub hardware: bool,
    pub size: (u32, u32),
    /// segundos guardados en memoria
    pub buffered: f64,
    pub bytes: usize,
    pub frames: u64,
    pub skipped: u64,
    pub paused: bool,
    pub recording: Option<f64>,
    /// avisos que no impiden grabar (por ejemplo sin microfono)
    pub notices: BTreeMap<&'static str, String>,
    /// por que se detuvo
    pub ended: Option<String>,
}

pub struct Engine {
    orders: Sender<Order>,
    status: Arc<Mutex<Status>>,
    thread: Option<JoinHandle<()>>,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|broken| broken.into_inner())
}

impl Engine {
    pub fn start(plan: Plan) -> Engine {
        let (orders, receive) = channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let shared = status.clone();
        let thread = std::thread::Builder::new()
            .name("clips-motor".into())
            .spawn(move || {
                let why = match run(plan, &receive, &shared) {
                    Ok(()) => String::new(),
                    Err(why) => why,
                };
                lock(&shared).ended = Some(why);
            })
            .ok();
        Engine { orders, status, thread }
    }

    pub fn status(&self) -> Status {
        lock(&self.status).clone()
    }

    pub fn ended(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// guarda los ultimos segundos (el resultado llega cuando el archivo esta completo)
    pub fn save(&self, path: PathBuf) -> Receiver<Result<Saved>> {
        let (done, wait) = channel();
        let _ = self.orders.send(Order::Save { path, asked: now(), done });
        wait
    }

    /// empieza una grabacion larga que terminara en `path`
    ///
    /// lo primero dice si empezo y lo segundo como termino (tambien si el motor se detiene antes)
    pub fn record(&self, path: PathBuf) -> (Receiver<Result<()>>, Receiver<Result<Saved>>) {
        let (started, wait) = channel();
        let (done, end) = channel();
        let _ = self.orders.send(Order::Record { path, started, done });
        (wait, end)
    }

    pub fn finish(&self) {
        let _ = self.orders.send(Order::Finish);
    }

    pub fn pause(&self, on: bool) {
        let _ = self.orders.send(Order::Pause(on));
    }

    pub fn set_seconds(&self, seconds: u32) {
        let _ = self.orders.send(Order::Seconds(seconds));
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// espera con precision de menos de un milisegundo sin ocupar el procesador
struct Clock {
    timer: Option<HANDLE>,
}

impl Clock {
    fn new() -> Clock {
        let timer = unsafe { CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0) }.ok();
        if timer.is_none() {
            unsafe { timeBeginPeriod(1) };
        }
        Clock { timer }
    }

    fn until(&self, at: i64) {
        let left = at - now();
        if left <= 0 {
            return;
        }
        match self.timer {
            Some(timer) if unsafe { SetWaitableTimer(timer, &-left, 0, None, None, false) }.is_ok() => {
                unsafe { WaitForSingleObject(timer, 200) };
            }
            _ => std::thread::sleep(Duration::from_micros((left / 10) as u64)),
        }
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        match self.timer {
            Some(timer) => {
                let _ = unsafe { CloseHandle(timer) };
            }
            None => {
                unsafe { timeEndPeriod(1) };
            }
        }
    }
}

struct Voice {
    name: &'static str,
    line: Line,
    encoder: AacEncoder,
    /// la ultima vez que sono algo
    heard: i64,
}

/// la grabacion larga escribe en su propio hilo para que el disco nunca frene la imagen
enum Note {
    Sample(usize, Sample),
    Finish(PathBuf, Sender<Result<Saved>>),
}

struct Recording {
    notes: Sender<Note>,
    since: i64,
    path: PathBuf,
    done: Sender<Result<Saved>>,
    /// se pidio terminar en este momento (el sonido llega un poco despues)
    ending: Option<i64>,
    writer: Option<JoinHandle<()>>,
}

impl Recording {
    fn until(&self) -> i64 {
        self.ending.unwrap_or(i64::MAX)
    }
}

impl Drop for Recording {
    /// termina el archivo aunque el motor se detenga por un error
    fn drop(&mut self) {
        let _ = self.notes.send(Note::Finish(self.path.clone(), self.done.clone()));
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

fn write_recording(mut journal: Journal, notes: Receiver<Note>) {
    let mut settled = now();
    let mut broken: Option<String> = None;
    while let Ok(note) = notes.recv() {
        match note {
            Note::Sample(track, sample) => {
                if broken.is_none()
                    && let Err(error) = journal.push(track, &sample)
                {
                    broken = Some(error.to_string());
                }
                if now() - settled > SECOND {
                    settled = now();
                    let _ = journal.settle();
                }
            }
            Note::Finish(path, done) => {
                let (asked, length, bytes) = (now(), journal.length(), journal.bytes());
                let result = match journal.finish(&path) {
                    Ok(()) => Ok(Saved { path, length: length as f64 / SECOND as f64, bytes, took: ((now() - asked) / 10_000) as u64 }),
                    Err(error) => Err(format!("No se pudo terminar la grabación. {error}")),
                };
                let _ = done.send(result);
                return;
            }
        }
    }
    // el motor se detuvo sin terminar (el diario queda y se recupera despues)
    let _ = journal.settle();
}

fn write_take(take: &Take, formats: &[(Format, String)], path: &Path) -> std::io::Result<u64> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let temporary = path.with_extension("tmp");
    let written = (|| {
        let mut out = BufWriter::with_capacity(1 << 20, File::create(&temporary)?);
        take.write(&mut out, formats)?;
        out.flush()?;
        out.into_inner().map_err(std::io::IntoInnerError::into_error)?.sync_all()?;
        std::fs::rename(&temporary, path)?;
        Ok(std::fs::metadata(path)?.len())
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

/// primer momento de imagen a partir de ahora
fn beat(at: i64, fps: i64) -> i64 {
    at.div_euclid(SECOND) * fps + (at.rem_euclid(SECOND) * fps + SECOND - 1) / SECOND
}

fn moment(beat: i64, fps: i64) -> i64 {
    beat.div_euclid(fps) * SECOND + beat.rem_euclid(fps) * SECOND / fps
}

fn voices(plan: &mut Plan, status: &Arc<Mutex<Status>>) -> Result<(Vec<Voice>, Vec<Listener>)> {
    let from = frame_at(now());
    let mut voices = Vec::new();
    let mut add = |name: &'static str| -> Result<Line> {
        let line = Arc::new(Mutex::new(Timeline::new(3, from)));
        voices.push(Voice { name, line: line.clone(), encoder: AacEncoder::new()?, heard: i64::MIN });
        Ok(line)
    };
    let tell = |what: &'static str| {
        let status = status.clone();
        move |trouble: Option<String>| {
            let notices = &mut lock(&status).notices;
            match trouble {
                Some(why) => notices.insert(what, why),
                None => notices.remove(what),
            };
        }
    };
    let quiet = |_: Option<String>| {};
    let mut listeners = Vec::new();
    let settings = &plan.settings;
    // la mezcla va primero porque casi todo reproduce solo la primera pista
    let mix = add("Mezcla")?;
    if settings.sounds == Sounds::All {
        listeners.push(listen(Source::Output, vec![mix.clone()], quiet));
        if settings.separate && plan.game.load(Ordering::Relaxed) != 0 {
            listeners.push(listen(Source::Game(plan.game.clone()), vec![add("Juego")?], quiet));
        }
        if settings.separate && let Some(find) = plan.chat.take() {
            listeners.push(listen(Source::Program(find), vec![add("Chat")?], quiet));
        }
    } else {
        // aqui la mezcla se arma solo con lo elegido y lo demas nunca se escucha
        let chat = plan.chat.take().filter(|_| settings.sounds == Sounds::Voices);
        let apart = settings.separate && (chat.is_some() || settings.microphone);
        let mut lines = vec![mix.clone()];
        if apart {
            lines.push(add("Juego")?);
        }
        listeners.push(listen(Source::Game(plan.game.clone()), lines, tell("Sin sonido del juego")));
        if let Some(find) = chat {
            let mut lines = vec![mix.clone()];
            if apart {
                lines.push(add("Chat")?);
            }
            listeners.push(listen(Source::Program(find), lines, quiet));
        }
    }
    if settings.microphone {
        let mut lines = vec![mix];
        if settings.separate {
            lines.push(add("Micrófono")?);
        }
        listeners.push(listen(Source::Microphone, lines, tell("Sin micrófono")));
    }
    Ok((voices, listeners))
}

#[allow(clippy::too_many_lines)]
fn run(mut plan: Plan, orders: &Receiver<Order>, status: &Arc<Mutex<Status>>) -> Result<()> {
    crate::prepare()?;
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    let settings = plan.settings.clone();
    let gpu = match std::env::var("ATLAS_CLIPS_GPU").ok().and_then(|text| text.parse::<usize>().ok()).and_then(|index| crate::gpu::adapters().into_iter().nth(index)) {
        // para comparar graficas en las pruebas
        Some(adapter) => Gpu::open(&adapter)?,
        None => Gpu::of_monitor(plan.monitor)?,
    };
    let mut capture = Capture::open(&gpu, plan.target, settings.fps)?;
    let (width, height) = capture.size();
    let size = settings.picture(width, height);
    let mut scaler = Scaler::new(&gpu, size, settings.fps)?;
    let spec = Spec { width: size.0, height: size.1, fps: settings.fps, bits: settings.bits(), hevc: settings.hevc };
    let mut encoder = VideoEncoder::open(&gpu, spec)?;
    let (mut voices, _listeners) = voices(&mut plan, status)?;
    {
        let mut status = lock(status);
        status.encoder.clone_from(&encoder.name);
        status.hardware = encoder.hardware;
        status.gpu.clone_from(&gpu.name);
        status.size = size;
    }
    let mut reel = Reel::new(voices.len() + 1, i64::from(settings.seconds) * SECOND, (settings.memory() * 2) as usize);
    let clock = Clock::new();
    let fps = i64::from(settings.fps);
    let begun = now();
    let mut next = beat(begun, fps);
    let mut picture = None;
    let mut paused = false;
    let mut recording: Option<Recording> = None;
    let mut waiting: Vec<(PathBuf, i64, Sender<Result<Saved>>)> = Vec::new();
    let (mut frames, mut skipped) = (0_u64, 0_u64);
    let mut told = 0;
    let mut coded = Vec::new();
    let mut block = vec![0.0_f32; BLOCK * 2];

    loop {
        clock.until(moment(next, fps));
        // las ordenes
        loop {
            match orders.try_recv() {
                Ok(Order::Save { path, asked, done }) => waiting.push((path, asked, done)),
                Ok(Order::Record { path, started, done }) => {
                    let formats = formats(&encoder, &voices);
                    let result = match (&recording, formats) {
                        (Some(_), _) => Err("Ya se está grabando.".into()),
                        (_, None) => Err("Todavía no hay imagen.".into()),
                        (None, Some(formats)) => {
                            let part = path.with_extension("part");
                            let made = part.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| Journal::begin(&part, &formats));
                            made.map_err(|error| format!("No se pudo empezar a grabar. {error}")).and_then(|journal| {
                                let (notes, receive) = channel();
                                let writer = std::thread::Builder::new().name("clips-disco".into()).spawn(move || write_recording(journal, receive)).map_err(|error| error.to_string())?;
                                recording = Some(Recording { notes, since: now(), path, done, ending: None, writer: Some(writer) });
                                encoder.force_key();
                                Ok(())
                            })
                        }
                    };
                    let _ = started.send(result);
                }
                Ok(Order::Finish) => {
                    if let Some(recording) = &mut recording {
                        recording.ending.get_or_insert(now());
                    }
                }
                Ok(Order::Pause(on)) if on != paused => {
                    paused = on;
                    if !on {
                        // lo de antes de la pausa no se pega con lo de ahora
                        reel.clear();
                        encoder.force_key();
                        next = beat(now(), fps);
                    }
                }
                Ok(Order::Pause(_)) => {}
                Ok(Order::Seconds(seconds)) => reel.set_keep(i64::from(seconds) * SECOND),
                Ok(Order::Stop) | Err(TryRecvError::Disconnected) => return Ok(()),
                Err(TryRecvError::Empty) => break,
            }
        }
        let time = now();
        if capture.ended() {
            return Err("La ventana se cerró.".into());
        }

        // la imagen
        let current = beat(time, fps) - 1;
        if current > next {
            // el equipo durmio o se quedo parado y se empieza de nuevo
            if current - next > fps * 5 {
                return Err("El equipo estuvo suspendido.".into());
            }
            // se perdieron momentos (el equipo estaba ocupado)
            skipped += (current - next) as u64;
            next = current;
        }
        // primero se recogen los avisos para saber si el codificador quiere otra imagen
        encoder.collect(&mut coded)?;
        if !paused {
            if let Some(frame) = capture.newest()? {
                match scaler.convert(&frame) {
                    Ok(texture) => picture = Some(texture),
                    Err(why) if gpu.lost() => return Err(why),
                    Err(_) => {}
                }
            }
            match &picture {
                Some(picture) if encoder.ready() => {
                    encoder.submit(picture, moment(next, fps))?;
                    frames += 1;
                }
                Some(_) => skipped += 1,
                None if time - begun > BLIND => return Err("No llega imagen.".into()),
                None => {}
            }
        }
        encoder.collect(&mut coded)?;
        for sample in coded.drain(..) {
            if let Some(recording) = recording.as_ref().filter(|recording| sample.at < recording.until()) {
                let _ = recording.notes.send(Note::Sample(0, sample.clone()));
            }
            reel.push(0, sample);
        }

        // el sonido
        for (number, voice) in voices.iter_mut().enumerate() {
            loop {
                let from = {
                    let mut line = lock(&voice.line);
                    let from = line.position();
                    if from + BLOCK as i64 > frame_at(time - LATE) {
                        break;
                    }
                    line.take(&mut block);
                    from
                };
                if block.iter().any(|value| value.abs() > 0.0001) {
                    voice.heard = clips_core::ticks_at(from + BLOCK as i64);
                }
                voice.encoder.encode(from, &block, &mut coded)?;
                for sample in coded.drain(..) {
                    if let Some(recording) = &recording {
                        let _ = recording.notes.send(Note::Sample(number + 1, sample.clone()));
                    }
                    if !paused {
                        reel.push(number + 1, sample);
                    }
                }
            }
        }

        // la grabacion larga termina cuando el sonido llego hasta donde se pidio
        if recording.as_ref().is_some_and(|recording| time - LATE - SECOND / 10 > recording.until()) {
            recording = None;
        }

        // los clips pedidos (se espera a que el sonido llegue hasta ese momento)
        waiting.retain(|(path, asked, done)| {
            let late = time - asked > SECOND / 2;
            let whole = (1..=voices.len()).all(|track| reel.reaches(track).is_some_and(|end| end >= *asked)) && reel.reaches(0).is_some_and(|end| end >= *asked);
            if !whole && !late && !paused {
                return true;
            }
            let (Some(take), Some(formats)) = (reel.cut(*asked, i64::from(settings.seconds) * SECOND), formats(&encoder, &voices)) else {
                let _ = done.send(Err("Todavía no hay nada que guardar.".into()));
                return false;
            };
            // una pista que no sono en todo el clip no se guarda (la mezcla siempre va)
            let mut take = take;
            for (number, voice) in voices.iter().enumerate().skip(1) {
                if voice.heard < take.start {
                    take.tracks[number + 1].clear();
                }
            }
            let (path, asked, done) = (path.clone(), *asked, done.clone());
            let _ = std::thread::Builder::new().name("clips-guardar".into()).spawn(move || {
                let length = (take.end - take.start) as f64 / SECOND as f64;
                let result = write_take(&take, &formats, &path);
                let _ = done.send(match result {
                    Ok(bytes) => Ok(Saved { path, length, bytes, took: ((now() - asked) / 10_000) as u64 }),
                    Err(error) => Err(format!("No se pudo guardar el clip. {error}")),
                });
            });
            false
        });

        if time - told > SECOND / 4 {
            told = time;
            let mut status = lock(status);
            status.buffered = reel.length() as f64 / SECOND as f64;
            status.bytes = reel.bytes();
            (status.frames, status.skipped, status.paused) = (frames, skipped, paused);
            status.recording = recording.as_ref().map(|recording| (time - recording.since) as f64 / SECOND as f64);
        }
        // en pausa basta con atender ordenes de vez en cuando
        next = if paused { beat(time + SECOND / 10, fps) } else { next + 1 };
    }
}

fn formats(encoder: &VideoEncoder, voices: &[Voice]) -> Option<Vec<(Format, String)>> {
    let mut formats = vec![(encoder.format()?, "Video".to_string())];
    formats.extend(voices.iter().map(|voice| (voice.encoder.format(), voice.name.to_string())));
    Some(formats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beats_and_moments_agree() {
        for fps in [30, 60, 120] {
            for at in [0, 1, 166_666, 166_667, SECOND - 1, SECOND, 987_654_321_012] {
                let number = beat(at, fps);
                assert!(moment(number, fps) + 1 >= at && moment(number - 1, fps) < at, "{fps} {at}");
            }
            assert_eq!(moment(fps * 3600, fps), 3600 * SECOND);
        }
    }
}
