//! lo que Discord muestra mientras se clipea (se habla con el programa de Discord de este equipo)

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use serde_json::{Value, json};

/// el numero publico de Atlas Clips en Discord (no es un secreto)
const APP: &str = "1587008988883583120";
const IMAGE: &str = "https://raw.githubusercontent.com/yexg08/Atlas/main/branding/atlas-clips-discord.png";

const HELLO: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;
/// cada cuanto se repite (asi vuelve a salir si Discord se abre despues o se reinicia)
const AGAIN: Duration = Duration::from_secs(15);
/// Discord ignora los cambios muy seguidos
const APART: Duration = Duration::from_secs(4);

#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub game: String,
    /// hay una grabacion larga
    pub recording: bool,
    pub seconds: u32,
    /// desde cuando (segundos de reloj)
    pub since: u64,
}

pub struct Presence {
    wants: Sender<Option<Activity>>,
    last: Option<Activity>,
}

impl Presence {
    pub fn new() -> Presence {
        let (wants, receive) = channel();
        // en su propio hilo para que Discord nunca frene al grabador
        let _ = std::thread::Builder::new().name("clips-discord".into()).spawn(move || run(&receive));
        Presence { wants, last: None }
    }

    /// `None` quita lo que se estuviera mostrando
    pub fn show(&mut self, next: Option<Activity>) {
        if next != self.last {
            self.last.clone_from(&next);
            let _ = self.wants.send(next);
        }
    }
}

fn frame(code: u32, body: &Value) -> Vec<u8> {
    let data = body.to_string().into_bytes();
    [&code.to_le_bytes()[..], &(data.len() as u32).to_le_bytes(), &data].concat()
}

fn read_frame(pipe: &mut impl Read) -> io::Result<(u32, Value)> {
    let mut head = [0_u8; 8];
    pipe.read_exact(&mut head)?;
    let [a, b, c, d, e, f, g, h] = head;
    let size = u32::from_le_bytes([e, f, g, h]) as usize;
    if size > 1 << 20 {
        return Err(io::Error::other("respuesta demasiado grande"));
    }
    let mut data = vec![0; size];
    pipe.read_exact(&mut data)?;
    Ok((u32::from_le_bytes([a, b, c, d]), serde_json::from_slice(&data).map_err(io::Error::other)?))
}

/// manda un mensaje y espera la respuesta
fn ask(pipe: &mut (impl Read + Write), code: u32, body: &Value) -> io::Result<Value> {
    // todo de una vez porque un mensaje a medias rompe la conexion
    pipe.write_all(&frame(code, body))?;
    loop {
        match read_frame(pipe)? {
            (FRAME, reply) => return Ok(reply),
            (PING, beat) => pipe.write_all(&frame(PONG, &beat))?,
            (CLOSE, why) => return Err(io::Error::other(why.to_string())),
            _ => {}
        }
    }
}

fn connect() -> Option<File> {
    (0..10).find_map(|number| {
        let mut pipe = OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{number}")).ok()?;
        let reply = ask(&mut pipe, HELLO, &json!({ "v": 1, "client_id": APP })).ok()?;
        (reply["evt"] == "READY").then_some(pipe)
    })
}

/// lo que se ve en el perfil
fn body(now: &Activity) -> Value {
    let verb = if now.recording { "Grabando" } else { "Clipeando" };
    let details: String = format!("{verb} en {}", now.game).chars().take(128).collect();
    let state = if now.recording { "Grabación en curso".to_string() } else { format!("Listo para guardar los últimos {} s", now.seconds) };
    json!({
        "details": details,
        "state": state,
        "timestamps": { "start": now.since },
        "assets": { "large_image": IMAGE, "large_text": "Atlas Clips" },
    })
}

fn request(activity: Value, number: u64) -> Value {
    json!({ "cmd": "SET_ACTIVITY", "args": { "pid": std::process::id(), "activity": activity }, "nonce": number.to_string() })
}

fn send(pipe: &mut File, now: &Activity, number: u64) -> io::Result<()> {
    let mut activity = body(now);
    // en la lista de miembros se lee el juego en vez del nombre del programa
    activity["status_display_type"] = json!(2);
    if ask(pipe, FRAME, &request(activity, number))?["evt"] == "ERROR" {
        // un Discord que no entienda ese dato se queda sin el
        ask(pipe, FRAME, &request(body(now), number))?;
    }
    Ok(())
}

fn run(wants: &Receiver<Option<Activity>>) {
    let mut pipe = None;
    let mut wanted: Option<Activity> = None;
    let mut number = 0;
    loop {
        match wants.recv_timeout(AGAIN) {
            Ok(next) => wanted = wants.try_iter().last().unwrap_or(next),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let Some(now) = &wanted else {
            // al cerrar la conexion Discord borra lo que mostraba
            pipe = None;
            continue;
        };
        if pipe.is_none() {
            pipe = connect();
        }
        let Some(open) = &mut pipe else { continue };
        number += 1;
        if send(open, now, number).is_err() {
            pipe = None;
        }
        std::thread::sleep(APART);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// un Discord de mentira que ya tiene sus respuestas
    struct Fake {
        replies: io::Cursor<Vec<u8>>,
        heard: Vec<u8>,
    }

    impl Read for Fake {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            self.replies.read(into)
        }
    }

    impl Write for Fake {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.heard.extend_from_slice(data);
            Ok(data.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_ping_is_answered_and_the_reply_is_read() {
        let replies = [frame(PING, &json!({ "n": 1 })), frame(FRAME, &json!({ "evt": "READY" }))].concat();
        let mut discord = Fake { replies: io::Cursor::new(replies), heard: Vec::new() };
        assert_eq!(ask(&mut discord, HELLO, &json!({ "v": 1 })).unwrap()["evt"], "READY");
        let mut heard = io::Cursor::new(discord.heard);
        assert_eq!(read_frame(&mut heard).unwrap(), (HELLO, json!({ "v": 1 })));
        assert_eq!(read_frame(&mut heard).unwrap(), (PONG, json!({ "n": 1 })));
        let closed = frame(CLOSE, &json!({ "code": 4000 }));
        assert!(ask(&mut Fake { replies: io::Cursor::new(closed), heard: Vec::new() }, FRAME, &json!({})).is_err());
    }

    #[test]
    fn it_says_the_game_and_what_it_is_doing() {
        let mut now = Activity { game: "Fortnite".into(), recording: false, seconds: 30, since: 7 };
        let shown = body(&now);
        assert_eq!((shown["details"].as_str(), shown["state"].as_str()), (Some("Clipeando en Fortnite"), Some("Listo para guardar los últimos 30 s")));
        assert_eq!(shown["timestamps"]["start"], 7);
        now.recording = true;
        assert_eq!(body(&now)["details"], "Grabando en Fortnite");
        now.game = "x".repeat(400);
        assert_eq!(body(&now)["details"].as_str().map(|text| text.chars().count()), Some(128));
    }
}
