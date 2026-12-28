//! que hay que capturar ahora (sin tocar Windows para poder probarlo)

use clips_core::SECOND;
use clips_core::settings::Mode;

/// lo que tarda en pausarse un juego que quedo atras
const AWAY: i64 = 30 * SECOND;

/// el programa que la persona tiene delante
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Front {
    pub window: isize,
    pub process: u32,
    pub monitor: isize,
    /// nombre si es un juego
    pub game: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub name: String,
    pub process: u32,
    pub window: isize,
    pub monitor: isize,
    /// la ventana no se dejo capturar y se captura la pantalla
    pub whole: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    Nothing(&'static str),
    Screen(isize),
    Game(Game),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct World {
    pub now: i64,
    pub enabled: bool,
    pub battery: bool,
    pub locked: bool,
    /// el juego que se capturaba sigue abierto
    pub alive: bool,
    /// hay una grabacion larga (no se interrumpe por cambiar de ventana)
    pub recording: bool,
    /// la pantalla principal
    pub screen: isize,
}

#[derive(Default)]
pub struct Watcher {
    game: Option<Game>,
    /// desde cuando el juego no esta delante
    away: Option<i64>,
    /// juegos cuya ventana no se dejo capturar
    stubborn: Vec<u32>,
}

impl Watcher {
    /// la ventana de este juego no da imagen
    pub fn give_up_window(&mut self, process: u32) {
        if !self.stubborn.contains(&process) {
            self.stubborn.push(process);
        }
        if let Some(game) = self.game.as_mut().filter(|game| game.process == process) {
            game.whole = true;
        }
    }

    pub fn is_stubborn(&self, process: u32) -> bool {
        self.stubborn.contains(&process)
    }

    /// que capturar y si hay que estar en pausa
    pub fn decide(&mut self, mode: Mode, world: World, front: &Front) -> (Want, bool) {
        if !world.enabled {
            self.game = None;
            return (Want::Nothing("Apagado"), false);
        }
        if !world.alive {
            self.game = None;
            self.away = None;
        }
        if mode == Mode::Always {
            self.game = None;
            return (Want::Screen(world.screen), world.locked || (world.battery && !world.recording));
        }
        if let Some(name) = &front.game {
            // con una grabacion en marcha no se cambia de juego
            let other = self.game.as_ref().is_none_or(|game| game.process != front.process);
            if other && !(world.recording && self.game.is_some()) {
                self.game = Some(Game { name: name.clone(), process: front.process, window: front.window, monitor: front.monitor, whole: self.is_stubborn(front.process) });
            }
        }
        let Some(game) = &mut self.game else {
            return (Want::Nothing("Esperando un juego"), false);
        };
        let here = game.process == front.process;
        if here {
            self.away = None;
            // algunos juegos cambian de ventana al terminar de cargar
            if front.window != 0 && front.window != game.window && !world.recording && front.game.is_some() {
                game.window = front.window;
                game.monitor = front.monitor;
            }
        }
        let since = if here { world.now } else { *self.away.get_or_insert(world.now) };
        // la pantalla entera se pausa enseguida para no grabar otra cosa
        let left = !here && (game.whole || world.now - since > AWAY);
        let paused = world.locked || (!world.recording && (left || world.battery));
        (Want::Game(game.clone()), paused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORLD: World = World { now: 0, enabled: true, battery: false, locked: false, alive: true, recording: false, screen: 1 };

    fn game(process: u32) -> Front {
        Front { window: process as isize * 10, process, monitor: 1, game: Some(format!("Juego {process}")) }
    }

    fn desk() -> Front {
        Front { window: 5, process: 99, monitor: 1, game: None }
    }

    fn named(want: &Want) -> &str {
        match want {
            Want::Game(game) => &game.name,
            Want::Screen(_) => "pantalla",
            Want::Nothing(why) => why,
        }
    }

    #[test]
    fn it_waits_for_a_game_and_pauses_when_it_is_left() {
        let mut watcher = Watcher::default();
        assert_eq!(named(&watcher.decide(Mode::Game, WORLD, &desk()).0), "Esperando un juego");
        let (want, paused) = watcher.decide(Mode::Game, WORLD, &game(7));
        assert_eq!((named(&want), paused), ("Juego 7", false));
        // treinta segundos de gracia al cambiar de ventana
        let at = |seconds: i64| World { now: seconds * SECOND, ..WORLD };
        assert!(!watcher.decide(Mode::Game, at(1), &desk()).1);
        assert!(!watcher.decide(Mode::Game, at(30), &desk()).1);
        assert!(watcher.decide(Mode::Game, at(32), &desk()).1);
        assert!(!watcher.decide(Mode::Game, at(33), &game(7)).1);
        // al cerrarse ya no hay nada
        assert_eq!(named(&watcher.decide(Mode::Game, World { alive: false, ..at(34) }, &desk()).0), "Esperando un juego");
    }

    #[test]
    fn the_whole_screen_is_never_recorded_by_accident() {
        let mut watcher = Watcher::default();
        watcher.decide(Mode::Game, WORLD, &game(7));
        watcher.give_up_window(7);
        let (want, paused) = watcher.decide(Mode::Game, WORLD, &desk());
        assert!(paused && matches!(want, Want::Game(Game { whole: true, .. })));
    }

    #[test]
    fn a_long_recording_is_not_interrupted() {
        let mut watcher = Watcher::default();
        let busy = World { recording: true, battery: true, now: 100 * SECOND, ..WORLD };
        watcher.decide(Mode::Game, WORLD, &game(7));
        watcher.decide(Mode::Game, WORLD, &desk());
        let (want, paused) = watcher.decide(Mode::Game, busy, &game(8));
        assert_eq!((named(&want), paused), ("Juego 7", false));
    }

    #[test]
    fn battery_lock_and_switch_are_respected() {
        let mut watcher = Watcher::default();
        assert!(watcher.decide(Mode::Always, World { battery: true, ..WORLD }, &desk()).1);
        assert!(watcher.decide(Mode::Game, World { locked: true, ..WORLD }, &game(7)).1);
        assert_eq!(named(&watcher.decide(Mode::Always, WORLD, &desk()).0), "pantalla");
        assert_eq!(named(&watcher.decide(Mode::Always, World { enabled: false, ..WORLD }, &desk()).0), "Apagado");
    }
}
