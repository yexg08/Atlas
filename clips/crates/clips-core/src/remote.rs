//! ordenes al grabador desde el centro o la biblioteca (una linea de ida y otra de vuelta)

use std::io::{BufRead, BufReader, Read, Write};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    State,
    Save,
    /// empieza o termina la grabacion larga
    Record,
    Quit,
}

impl Order {
    pub const ALL: [(Order, &'static str); 4] = [(Order::State, "estado"), (Order::Save, "guardar"), (Order::Record, "grabar"), (Order::Quit, "salir")];

    pub fn word(self) -> &'static str {
        Self::ALL.iter().find(|(order, _)| *order == self).map_or("estado", |(_, word)| word)
    }

    pub fn parse(line: &str) -> Option<Order> {
        Self::ALL.iter().find(|(_, word)| *word == line.trim()).map(|(order, _)| *order)
    }
}

/// lo que cuenta el grabador
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// esta guardando los ultimos segundos
    pub capturing: bool,
    /// por que no (o que falta)
    pub reason: String,
    pub game: String,
    pub encoder: String,
    pub width: u32,
    pub height: u32,
    pub buffered: f64,
    pub memory: u64,
    pub frames: u64,
    pub skipped: u64,
    /// segundos de la grabacion larga
    pub recording: Option<f64>,
    /// atajos que otro programa ya tenia
    pub missing_keys: Vec<String>,
    pub notice: String,
    pub last: String,
    /// milisegundos que tardo el ultimo clip
    pub took: Option<u64>,
}

/// el nombre de la tuberia (distinto para cada persona del equipo)
pub fn pipe() -> String {
    let home = crate::settings::folder().map(|folder| folder.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mark = home.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    format!(r"\\.\pipe\Atlas.Clips.{mark:016x}")
}

/// manda una orden y espera la respuesta (`None` si el grabador no esta)
pub fn send(order: Order) -> Option<State> {
    // si esta atendiendo a otro (el error 231 de Windows) se espera un momento
    let open = || std::fs::OpenOptions::new().read(true).write(true).open(pipe());
    let busy = |result: &std::io::Result<std::fs::File>| result.as_ref().is_err_and(|error| error.raw_os_error() == Some(231));
    let mut pipe = (0..10)
        .find_map(|_| {
            let result = open();
            if busy(&result) {
                std::thread::sleep(std::time::Duration::from_millis(30));
                return None;
            }
            Some(result.ok())
        })
        .flatten()?;
    writeln!(pipe, "{}", order.word()).ok()?;
    let mut line = String::new();
    BufReader::new(pipe.take(64 * 1024)).read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_have_their_word() {
        for (order, word) in Order::ALL {
            assert_eq!(Order::parse(&format!("{word}\r\n")), Some(order));
            assert_eq!(order.word(), word);
        }
        assert_eq!(Order::parse("borrar todo"), None);
        // una version futura puede contar mas cosas
        let state: State = serde_json::from_str(r#"{"capturing":true,"otra":1}"#).unwrap();
        assert!(state.capturing && state.recording.is_none());
    }
}
