//! HTTPS over WinHTTP (system proxy and redirects included) with a size cap while streaming

use std::io;
use std::time::{Duration, Instant};
use windows_sys::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
};

pub const HOST: &str = "github.com";

/// tiempo maximo de una descarga completa
const DEADLINE: Duration = Duration::from_secs(10 * 60);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

struct Handle(*mut core::ffi::c_void);

impl Handle {
    fn new(handle: *mut core::ffi::c_void) -> io::Result<Handle> {
        if handle.is_null() { Err(io::Error::last_os_error()) } else { Ok(Handle(handle)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn check(result: i32) -> io::Result<()> {
    if result == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// writes the body of `path` into `sink` (`false` means the server answers 404)
pub fn get(path: &str, limit: u64, sink: &mut dyn io::Write, progress: &mut dyn FnMut(u64)) -> io::Result<bool> {
    let started = Instant::now();
    let agent = wide("Atlas-updater");
    let host = wide(HOST);
    let path = wide(path);
    let verb = wide("GET");
    unsafe {
        let session = Handle::new(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0))?;
        check(WinHttpSetTimeouts(session.0, 30_000, 30_000, 30_000, 30_000))?;
        let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            path.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        check(WinHttpSendRequest(request.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0))?;
        check(WinHttpReceiveResponse(request.0, std::ptr::null_mut()))?;

        let mut status = 0u32;
        let mut length = size_of::<u32>() as u32;
        check(WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut length,
            std::ptr::null_mut(),
        ))?;
        if status == 404 {
            return Ok(false);
        }
        if status != 200 {
            return Err(io::Error::other(format!("el servidor respondió {status}")));
        }

        let mut buffer = vec![0u8; 64 * 1024];
        let mut received = 0u64;
        loop {
            let mut count = 0u32;
            check(WinHttpReadData(request.0, buffer.as_mut_ptr().cast(), buffer.len() as u32, &mut count))?;
            if count == 0 {
                return Ok(true);
            }
            received += u64::from(count);
            if received > limit {
                return Err(io::Error::other("el archivo supera el límite permitido"));
            }
            if started.elapsed() > DEADLINE {
                return Err(io::Error::other("la descarga tardó demasiado"));
            }
            sink.write_all(&buffer[..count as usize])?;
            progress(received);
        }
    }
}
