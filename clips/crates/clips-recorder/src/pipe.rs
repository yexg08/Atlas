//! recibe las ordenes del centro y de la biblioteca

use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::FromRawHandle;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use clips_core::remote::{self, Order, State};
use windows::Win32::Foundation::{ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE, LPARAM, WPARAM};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT};
use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};
use windows::core::HSTRING;

/// hay una orden esperando
pub const ORDERED: u32 = WM_APP + 3;

pub type Asked = (Order, Sender<State>);

/// atiende una orden a la vez hasta que el programa termina
pub fn serve(main: u32, asked: Sender<Asked>) {
    let _ = std::thread::Builder::new().name("clips-ordenes".into()).spawn(move || {
        let name = HSTRING::from(remote::pipe());
        // solo este equipo y solo la misma persona (los permisos normales de Windows)
        let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        let pipe = unsafe { CreateNamedPipeW(&name, PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE, mode, 1, 64 * 1024, 4096, 0, None) };
        if pipe == INVALID_HANDLE_VALUE {
            return;
        }
        // SAFETY (la tuberia es nuestra y se cierra al soltar el archivo)
        let mut file = unsafe { std::fs::File::from_raw_handle(pipe.0) };
        loop {
            let connected = unsafe { ConnectNamedPipe(pipe, None) };
            if connected.is_err_and(|error| error.code() != ERROR_PIPE_CONNECTED.to_hresult()) {
                std::thread::sleep(Duration::from_millis(200));
                let _ = unsafe { DisconnectNamedPipe(pipe) };
                continue;
            }
            let mut line = String::new();
            let read = BufReader::new((&file).take(256)).read_line(&mut line);
            if let Some(order) = read.ok().and_then(|_| Order::parse(&line)) {
                let (answer, wait) = channel();
                if asked.send((order, answer)).is_err() {
                    return;
                }
                let _ = unsafe { PostThreadMessageW(main, ORDERED, WPARAM(0), LPARAM(0)) };
                if let Ok(state) = wait.recv_timeout(Duration::from_secs(3))
                    && let Ok(text) = serde_json::to_string(&state)
                {
                    let _ = writeln!(file, "{text}");
                    let _ = file.sync_all();
                }
            }
            let _ = unsafe { DisconnectNamedPipe(pipe) };
        }
    });
}
