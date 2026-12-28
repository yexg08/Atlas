//! junta el mundo el motor y los avisos

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::SystemTime;

use clips_core::games::Catalog;
use clips_core::hotkey::Hotkey;
use clips_core::library::{self, size_text};
use clips_core::remote::{Order, State};
use clips_core::settings::{self, Settings};
use clips_core::{SECOND, journal};
use clips_media::capture::Target;
use clips_media::engine::{Engine, Plan, Saved, Status};
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Threading::{
    ABOVE_NORMAL_PRIORITY_CLASS, CreateMutexW, GetCurrentProcess, GetCurrentThreadId, OpenProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE, PROCESS_SYNCHRONIZE, ProcessPowerThrottling, SetPriorityClass, SetProcessInformation, WaitForSingleObject,
};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, MSG, SetTimer, TranslateMessage, WM_HOTKEY, WM_TIMER};

use crate::discord::{Activity, Presence};
use crate::notice::{Notice, Tone, play};
use crate::pipe::{self, Asked};
use crate::tray::{self, Look, Tray};
use crate::watch::{Want, Watcher, World};
use crate::world;

const SAVE: i32 = 1;
const RECORD: i32 = 2;
const RED: u32 = 0xFF_5A5F;
const GREEN: u32 = 0x4A_DE80;
const AMBER: u32 = 0xFB_BF24;
/// con menos que esto se avisa y la grabacion larga termina sola
const LITTLE: u64 = 1024 * 1024 * 1024;

struct Running {
    engine: Engine,
    want: Want,
    paused: bool,
}

struct Long {
    started: Receiver<Result<(), String>>,
    end: Receiver<Result<Saved, String>>,
    said: bool,
}

struct App {
    settings: Settings,
    stamp: Option<SystemTime>,
    catalog: Catalog,
    listed: i64,
    watcher: Watcher,
    running: Option<Running>,
    saves: Vec<Receiver<Result<Saved, String>>>,
    long: Option<Long>,
    /// se pidio grabar sin nada en marcha (el motor existe solo para eso)
    solo: Option<isize>,
    solo_waits: bool,
    failures: u32,
    retry: i64,
    trouble: String,
    keys: Vec<i32>,
    missing: Vec<String>,
    last: String,
    took: Option<u64>,
    monitor: isize,
    reason: &'static str,
    /// el juego que suena cuando se graba la pantalla
    playing: std::sync::Arc<AtomicU32>,
    playing_name: String,
    discord: Presence,
    /// lo que se muestra en Discord (juego y si graba) y desde cuando
    shown_since: Option<(String, bool, u64)>,
    notice: Option<Notice>,
    tray: Option<Tray>,
    accent: u32,
    quit: bool,
}

fn stamp() -> Option<SystemTime> {
    settings::path().and_then(|path| std::fs::metadata(path).ok()).and_then(|meta| meta.modified().ok())
}

/// anota algo que paso (solo al guardar o cuando algo falla)
fn note(text: &str) {
    let Some(path) = settings::folder().map(|folder| folder.join("clips.log")) else { return };
    if std::fs::metadata(&path).is_ok_and(|meta| meta.len() > 256 * 1024) {
        let _ = std::fs::rename(&path, path.with_extension("log.old"));
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = std::io::Write::write_all(&mut file, format!("{} {text}\r\n", world::moment().name()).as_bytes());
    }
}

fn alive(process: u32) -> bool {
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, process) }) else {
        // un juego con permisos de administrador no se deja mirar pero sigue en la lista
        return clips_media::process::all().iter().any(|(id, _, _)| *id == process);
    };
    let waiting = unsafe { WaitForSingleObject(handle, 0) } == windows::Win32::Foundation::WAIT_TIMEOUT;
    let _ = unsafe { CloseHandle(handle) };
    waiting
}

/// lo que obliga a empezar el motor de nuevo
fn same_engine(a: &Settings, b: &Settings) -> bool {
    a.quality == b.quality && a.fps == b.fps && a.hevc == b.hevc && a.microphone == b.microphone && a.separate == b.separate && a.sounds == b.sounds && a.chat == b.chat && a.seconds == b.seconds
}

fn length_text(seconds: f64) -> String {
    let seconds = seconds.round() as u64;
    if seconds < 60 { format!("{seconds} s") } else { format!("{}:{:02} min", seconds / 60, seconds % 60) }
}

impl App {
    fn home(&self) -> PathBuf {
        self.settings.home(&world::videos())
    }

    fn say(&self, tone: Tone, color: u32, title: &str, detail: &str) {
        if self.settings.sound {
            play(tone);
        }
        if self.settings.notice
            && let Some(notice) = &self.notice
        {
            notice.show(if self.monitor == 0 { world::screen() } else { self.monitor }, title, detail, color);
        }
    }

    fn game(&self) -> &str {
        match self.running.as_ref().map(|running| &running.want) {
            Some(Want::Game(game)) => &game.name,
            _ => "",
        }
    }

    fn target(&self) -> PathBuf {
        let folder = library::safe_name(self.game());
        let folder = self.home().join(if folder.is_empty() { library::OTHER } else { &folder });
        library::free_path(&folder, &world::moment().name(), "mp4")
    }

    fn save(&mut self) {
        let Some(running) = &self.running else {
            self.say(Tone::Trouble, AMBER, "No hay nada que guardar", if self.trouble.is_empty() { self.reason } else { &self.trouble });
            return;
        };
        let status = running.engine.status();
        let path = self.target();
        if world::free_space(&path).is_some_and(|free| free < status.bytes as u64 * 2) {
            self.say(Tone::Trouble, RED, "Clip sin guardar", "No queda espacio en el disco");
            return;
        }
        self.saves.push(running.engine.save(path));
    }

    fn record(&mut self) {
        if self.long.is_some() {
            if let Some(running) = &self.running {
                running.engine.finish();
            }
            return;
        }
        if world::free_space(&self.home()).is_some_and(|free| free < LITTLE * 2) {
            self.say(Tone::Trouble, RED, "No se puede grabar", "Queda muy poco espacio en el disco");
            return;
        }
        match &self.running {
            Some(running) if !running.engine.ended() => {
                if running.paused {
                    running.engine.pause(false);
                }
                let (started, end) = running.engine.record(self.target());
                self.long = Some(Long { started, end, said: false });
            }
            // sin nada en marcha se graba la pantalla donde esta la persona
            _ => {
                self.solo = Some(world::front(&self.catalog).monitor).filter(|monitor| *monitor != 0).or_else(|| Some(world::screen()));
                self.solo_waits = true;
                self.retry = 0;
            }
        }
        self.tick();
    }

    fn keep_keys(&mut self) {
        for id in self.keys.drain(..) {
            let _ = unsafe { UnregisterHotKey(None, id) };
        }
        self.missing.clear();
        for (id, text) in [(SAVE, &self.settings.save_key), (RECORD, &self.settings.record_key)] {
            let Some(key) = Hotkey::parse(text) else { continue };
            let mut with = MOD_NOREPEAT;
            for (on, part) in [(key.alt, MOD_ALT), (key.control, MOD_CONTROL), (key.shift, MOD_SHIFT)] {
                if on {
                    with |= part;
                }
            }
            if unsafe { RegisterHotKey(None, id, with, u32::from(key.key)) }.is_ok() {
                self.keys.push(id);
            } else {
                self.missing.push(text.clone());
            }
        }
        if !self.missing.is_empty() {
            let keys = self.missing.join(" y ");
            note(&format!("otro programa ya usa {keys}"));
            self.say(Tone::Trouble, AMBER, "Atajo ocupado", &format!("Otro programa ya usa {keys}"));
        }
    }

    fn reread(&mut self) {
        let now = stamp();
        if now == self.stamp {
            return;
        }
        self.stamp = now;
        let next = settings::load();
        let keys = next.save_key != self.settings.save_key || next.record_key != self.settings.record_key;
        let other = !same_engine(&next, &self.settings);
        self.catalog.set_own(next.games.clone());
        self.settings = next;
        self.accent = accent();
        if keys {
            self.keep_keys();
        }
        // una grabacion larga termina con los ajustes con los que empezo
        if other && self.long.is_none() {
            self.running = None;
        }
    }

    fn start(&mut self, want: Want) {
        let (target, monitor, game) = match &want {
            Want::Nothing(_) => return,
            Want::Screen(monitor) => (Target::Monitor(*monitor), *monitor, self.playing.clone()),
            Want::Game(game) => (if game.whole { Target::Monitor(game.monitor) } else { Target::Window(game.window) }, game.monitor, std::sync::Arc::new(game.process.into())),
        };
        let chat = self.settings.chat.clone();
        let find: Option<clips_media::engine::Finder> = (!chat.is_empty()).then(|| Box::new(move || clips_media::process::root_of(&chat)) as _);
        self.monitor = monitor;
        self.running = Some(Running { engine: Engine::start(Plan { target, monitor, settings: self.settings.clone(), game, chat: find }), want, paused: false });
    }

    /// el motor se detuvo solo
    fn stopped(&mut self, why: &str) {
        let Some(running) = self.running.take() else { return };
        if let Want::Game(game) = &running.want
            && alive(game.process)
            && !game.whole
            && running.engine.status().frames == 0
        {
            // hay juegos que no dejan capturar su ventana
            note(&format!("{} no dio imagen y se captura la pantalla ({why})", game.name));
            self.watcher.give_up_window(game.process);
            return;
        }
        self.failures += 1;
        self.trouble = why.to_string();
        note(&format!("la captura se detuvo ({why})"));
        self.retry = clips_media::now() + SECOND * i64::from((2 * self.failures).min(30));
        if self.solo_waits {
            self.solo = None;
            self.solo_waits = false;
            self.say(Tone::Trouble, RED, "No se pudo grabar", why);
        }
    }

    fn results(&mut self) {
        let mut finished = Vec::new();
        self.saves.retain(|wait| match wait.try_recv() {
            Ok(result) => {
                finished.push(result);
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => {
                finished.push(Err("La captura se detuvo antes de guardar.".into()));
                false
            }
        });
        for result in finished {
            self.told("Clip guardado", result);
        }
        let Some(long) = &mut self.long else { return };
        if !long.said {
            match long.started.try_recv() {
                Ok(Ok(())) => {
                    long.said = true;
                    self.say(Tone::Started, RED, "Grabando", &format!("{} para terminar", self.settings.record_key));
                }
                Ok(Err(why)) => {
                    self.long = None;
                    self.solo = None;
                    self.say(Tone::Trouble, RED, "No se pudo grabar", &why);
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.long = None,
            }
        }
        if let Some(long) = &self.long {
            match long.end.try_recv() {
                Ok(result) => {
                    self.long = None;
                    self.solo = None;
                    self.told("Grabación guardada", result);
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) if long.said => self.long = None,
                Err(TryRecvError::Disconnected) => {}
            }
        }
    }

    fn told(&mut self, title: &str, result: Result<Saved, String>) {
        match result {
            Ok(saved) => {
                let game = saved.path.parent().and_then(|folder| folder.file_name()).map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                note(&format!("{title} {} ({}, {} en {} ms)", saved.path.display(), length_text(saved.length), size_text(saved.bytes), saved.took));
                self.last = saved.path.to_string_lossy().into_owned();
                self.took = Some(saved.took);
                let detail = self.room().unwrap_or_else(|| format!("{} · {game}", length_text(saved.length)));
                self.say(Tone::Saved, if self.accent == 0 { GREEN } else { self.accent }, title, &detail);
            }
            Err(why) => {
                note(&why);
                self.say(Tone::Trouble, RED, "No se guardó", &why);
            }
        }
    }

    /// cuida el tamano de la biblioteca y dice si hay algo que avisar
    fn room(&self) -> Option<String> {
        let home = self.home();
        let clips = library::scan(&home);
        let limit = u64::from(self.settings.limit_gb) * 1024 * 1024 * 1024;
        if self.settings.auto_delete {
            for clip in library::too_many(&clips, limit) {
                if world::recycle(&clip.path) {
                    note(&format!("a la papelera por espacio {}", clip.path.display()));
                }
            }
        } else if library::total(&clips) > limit {
            return Some(format!("La biblioteca pasó de {} GB", self.settings.limit_gb));
        }
        world::free_space(&home).filter(|free| *free < LITTLE * 5).map(|free| format!("Quedan {} libres en el disco", size_text(free)))
    }

    /// lo que toca mostrar en Discord (solo mientras se captura un juego)
    fn presence(&mut self) -> Option<Activity> {
        let game = self.running.as_ref().filter(|running| self.settings.discord && !running.paused && !running.engine.ended() && running.engine.status().frames > 0).and_then(|running| match &running.want {
            Want::Game(game) => Some(game.name.clone()),
            Want::Screen(_) => Some(self.playing_name.clone()).filter(|_| self.playing.load(Ordering::Relaxed) != 0),
            Want::Nothing(_) => None,
        });
        let Some(game) = game else {
            self.shown_since = None;
            return None;
        };
        let recording = self.long.is_some();
        let since = match &self.shown_since {
            Some((same, was, since)) if *same == game && *was == recording => *since,
            _ => SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |time| time.as_secs()),
        };
        self.shown_since = Some((game.clone(), recording, since));
        Some(Activity { game, recording, seconds: self.settings.seconds, since })
    }

    fn tick(&mut self) {
        self.reread();
        if !self.settings.enabled && self.long.is_none() && self.solo.is_none() {
            self.quit = true;
            return;
        }
        let now = clips_media::now();
        // los juegos recien instalados aparecen solos
        if self.running.is_none() && now - self.listed > 600 * SECOND {
            self.listed = now;
            self.catalog = world::catalog(self.settings.games.clone());
        }
        let ended = self.running.as_ref().filter(|running| running.engine.ended()).and_then(|running| running.engine.status().ended);
        self.results();
        if let Some(why) = ended {
            self.stopped(&why);
        }
        let front = world::front(&self.catalog);
        // al grabar la pantalla se oye el ultimo juego que estuvo delante mientras siga abierto
        if let Some(name) = &front.game {
            self.playing_name.clone_from(name);
            self.playing.store(front.process, Ordering::Relaxed);
        } else if Some(self.playing.load(Ordering::Relaxed)).is_some_and(|game| game != 0 && !alive(game)) {
            self.playing.store(0, Ordering::Relaxed);
        }
        let game = match self.running.as_ref().map(|running| &running.want) {
            Some(Want::Game(game)) => Some(game.process),
            _ => None,
        };
        let state = World {
            now,
            enabled: self.settings.enabled || self.long.is_some(),
            battery: !self.settings.on_battery && world::on_battery(),
            locked: world::locked(),
            alive: game.is_none_or(alive),
            recording: self.long.is_some(),
            screen: world::screen(),
        };
        let (mut want, mut paused) = self.watcher.decide(self.settings.mode, state, &front);
        if let Some(monitor) = self.solo {
            (want, paused) = (Want::Screen(monitor), state.locked);
        }
        if let Want::Nothing(why) = want {
            self.reason = why;
            // un juego que se cierra termina la grabacion y el motor se encarga de cerrar el archivo
            self.running = None;
            self.results();
        } else {
            let same = self.running.as_ref().is_some_and(|running| running.want == want);
            if !same && (self.long.is_none() || self.running.is_none()) {
                self.running = None;
                if now >= self.retry {
                    self.start(want);
                }
            }
        }
        if let Some(running) = &mut self.running {
            if running.paused != paused {
                running.paused = paused;
                running.engine.pause(paused);
            }
            let status = running.engine.status();
            if status.frames > 300 {
                self.failures = 0;
                self.trouble.clear();
            }
            // el motor de una grabacion suelta ya tiene imagen
            if self.solo_waits && status.buffered > 0.0 {
                self.solo_waits = false;
                let path = self.target();
                if let Some(running) = &self.running {
                    let (started, end) = running.engine.record(path);
                    self.long = Some(Long { started, end, said: false });
                }
            }
        }
        if self.long.is_some() && world::free_space(&self.home()).is_some_and(|free| free < LITTLE)
            && let Some(running) = &self.running
        {
            running.engine.finish();
        }
        self.icon();
        let activity = self.presence();
        self.discord.show(activity);
    }

    fn icon(&mut self) {
        let (look, tip) = if self.long.is_some() {
            (Look::Recording, "Atlas Clips: grabando".to_string())
        } else if let Some(running) = &self.running {
            let what = if self.game().is_empty() { "la pantalla" } else { self.game() };
            if running.paused { (Look::Idle, format!("Atlas Clips: en pausa ({what})")) } else { (Look::Ready, format!("Atlas Clips: listo ({what})")) }
        } else {
            (Look::Idle, format!("Atlas Clips: {}", if self.trouble.is_empty() { self.reason } else { &self.trouble }))
        };
        if let Some(tray) = &mut self.tray {
            tray.show(look, &tip);
        }
    }

    fn menu(&mut self) {
        let items = [
            (1, format!("Guardar los últimos {} s\t{}", self.settings.seconds, self.settings.save_key)),
            (2, format!("{}\t{}", if self.long.is_some() { "Terminar la grabación" } else { "Grabar" }, self.settings.record_key)),
            (0, String::new()),
            (3, "Abrir la biblioteca".into()),
            (0, String::new()),
            (4, "Cerrar hasta el próximo inicio".into()),
        ];
        match self.tray.as_ref().map_or(0, |tray| tray.menu(&items)) {
            1 => self.save(),
            2 => self.record(),
            3 => {
                let library = std::env::current_exe().ok().map(|exe| exe.with_file_name("atlas-clips.exe"));
                if library.is_none_or(|library| std::process::Command::new(library).spawn().is_err()) {
                    self.say(Tone::Trouble, AMBER, "No se pudo abrir", "La biblioteca no está instalada");
                }
            }
            4 => self.quit = true,
            _ => {}
        }
    }

    fn state(&self) -> State {
        let status: Status = self.running.as_ref().map(|running| running.engine.status()).unwrap_or_default();
        let paused = self.running.as_ref().is_some_and(|running| running.paused);
        State {
            capturing: self.running.is_some() && !paused,
            reason: if paused { "En pausa".into() } else if !self.trouble.is_empty() { self.trouble.clone() } else if self.running.is_some() { String::new() } else { self.reason.into() },
            game: self.game().into(),
            encoder: status.encoder,
            width: status.size.0,
            height: status.size.1,
            buffered: status.buffered.min(f64::from(self.settings.seconds)),
            memory: status.bytes as u64,
            frames: status.frames,
            skipped: status.skipped,
            recording: status.recording,
            missing_keys: self.missing.clone(),
            notice: status.notices.iter().map(|(what, why)| format!("{what}: {why}.")).collect::<Vec<_>>().join(" "),
            last: self.last.clone(),
            took: self.took,
        }
    }
}

fn accent() -> u32 {
    atlas_runtime::theme::load().and_then(|theme| theme.accent).unwrap_or(0)
}

/// que Windows no lo frene por no tener ventanas
fn stay_awake() {
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        StateMask: 0,
    };
    unsafe {
        let _ = SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, (&raw const state).cast(), size_of_val(&state) as u32);
        let _ = SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
    }
}

/// termina las grabaciones que un cierre inesperado dejo a medias
fn rescue(home: &std::path::Path) -> usize {
    let folders = std::fs::read_dir(home).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| path.is_dir());
    let mut saved = 0;
    for part in folders.chain([home.to_path_buf()]).flat_map(|folder| journal::unfinished(&folder)) {
        let name = part.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let target = library::free_path(part.parent().unwrap_or(home), &name, "mp4");
        match journal::recover(&part, &target) {
            Ok(()) => {
                saved += 1;
                note(&format!("grabacion recuperada {}", target.display()));
            }
            Err(error) => note(&format!("no se pudo recuperar {} ({error})", part.display())),
        }
    }
    saved
}

pub fn run() {
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    // uno por persona (el nombre sigue a la carpeta de ajustes igual que la tuberia)
    let name = windows::core::HSTRING::from(clips_core::remote::pipe().rsplit('\\').next().unwrap_or("Atlas.Clips"));
    let Ok(_single) = (unsafe { CreateMutexW(None, false, &name) }) else { return };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return;
    }
    if clips_media::prepare().is_err() {
        note("Windows no tiene Media Foundation (en las ediciones N hay que instalar el paquete multimedia)");
        return;
    }
    stay_awake();
    let settings = settings::load();
    let mut app = App {
        catalog: world::catalog(settings.games.clone()),
        settings,
        stamp: stamp(),
        listed: clips_media::now(),
        watcher: Watcher::default(),
        running: None,
        saves: Vec::new(),
        long: None,
        solo: None,
        solo_waits: false,
        failures: 0,
        retry: 0,
        trouble: String::new(),
        keys: Vec::new(),
        missing: Vec::new(),
        last: String::new(),
        took: None,
        monitor: 0,
        reason: "Esperando un juego",
        playing: std::sync::Arc::default(),
        playing_name: String::new(),
        discord: Presence::new(),
        shown_since: None,
        notice: Notice::new(),
        tray: Tray::new(),
        accent: accent(),
        quit: false,
    };
    app.keep_keys();
    let rescued = rescue(&app.home());
    if rescued > 0 {
        app.say(Tone::Saved, GREEN, "Grabación recuperada", "Se terminó la que quedó a medias");
    }
    let (asked, orders) = channel::<Asked>();
    pipe::serve(unsafe { GetCurrentThreadId() }, asked);
    unsafe { SetTimer(None, 0, 250, None) };
    app.tick();
    let mut message = MSG::default();
    while !app.quit && unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        match message.message {
            WM_HOTKEY if message.wParam.0 as i32 == SAVE => app.save(),
            WM_HOTKEY => app.record(),
            WM_TIMER if message.hwnd.is_invalid() => app.tick(),
            tray::CLICKED => app.menu(),
            tray::RETURNED => {
                if let Some(tray) = &mut app.tray {
                    tray.forget();
                }
            }
            pipe::ORDERED => {}
            _ => unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            },
        }
        while let Ok((order, answer)) = orders.try_recv() {
            match order {
                Order::State => {}
                Order::Save => app.save(),
                Order::Record => app.record(),
                Order::Quit => app.quit = true,
            }
            let _ = answer.send(app.state());
        }
    }
    // el motor cierra la grabacion que hubiera antes de salir
    app.running = None;
}
