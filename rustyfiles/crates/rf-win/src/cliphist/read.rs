//! Reading ONE clipboard change for the history: which formats are on it, the privacy decision from that list alone, and only then the
//! data (files, else text, else a picture). The clipboard is open for as short a time as possible and closed before returning.

use std::path::PathBuf;

use rf_core::cliphist::privacy::{self, FORMAT_CAN_INCLUDE, Present, SkipReason, Verdict};
use rf_core::cliphist::Kept;
use windows::Win32::Foundation::{ERROR_SUCCESS, GetLastError, HANDLE, HGLOBAL, HWND, SetLastError};
use windows::Win32::System::DataExchange::{
    EnumClipboardFormats, GetClipboardData, GetClipboardFormatNameW, IsClipboardFormatAvailable, RegisterClipboardFormatW,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::core::w;

use crate::clipboard::{open, png_format};

/// Most paths one entry keeps.
const MAX_PATHS: usize = 500;
/// A block bigger than this is never copied out of the other program's memory (the store would refuse it anyway).
const MAX_BLOCK: usize = 8 << 20;

/// What one look at the clipboard found.
pub enum Outcome {
    /// Privacy said no (the reason is only for a log line that names no content).
    Skipped(SkipReason),
    /// Nothing we keep (an empty clipboard, or only formats we do not record).
    Nothing,
    Item(Kept),
}

unsafe fn block(h: HANDLE) -> Option<Vec<u8>> {
    unsafe {
        let hg = HGLOBAL(h.0);
        let n = GlobalSize(hg);
        if n == 0 || n > MAX_BLOCK {
            return None;
        }
        let p = GlobalLock(hg) as *const u8;
        if p.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(p, n).to_vec();
        let _ = GlobalUnlock(hg);
        Some(v)
    }
}

/// The registered formats on the clipboard (names), with the clipboard open.
unsafe fn registered_names() -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut f = 0u32;
    // (a hard cap: a program that lists thousands of formats is not worth the loop)
    for _ in 0..512 {
        unsafe { SetLastError(ERROR_SUCCESS) };
        f = unsafe { EnumClipboardFormats(f) };
        if f == 0 {
            return (unsafe { GetLastError() } == ERROR_SUCCESS).then_some(out);
        }
        if f < 0xc000 { continue; }
        let mut buf = [0u16; 256];
        let n = unsafe { GetClipboardFormatNameW(f, &mut buf) };
        if n <= 0 || n as usize >= buf.len() - 1 { return None; }
        out.push(String::from_utf16_lossy(&buf[..n as usize]));
    }
    None
}

/// Looks at the clipboard now. `own_write`: the change is our own paste (the listener knows). The decision about privacy is made from
/// the list of formats before any data is read. Fails (and the event is dropped) when the clipboard cannot be opened.
pub fn snapshot(owner: HWND, own_write: bool) -> anyhow::Result<Outcome> {
    let _g = open(owner)?;
    unsafe {
        let Some(names) = registered_names() else { return Ok(Outcome::Nothing) };
        let can_include = if names.iter().any(|n| n.eq_ignore_ascii_case(FORMAT_CAN_INCLUDE)) {
            let fmt = RegisterClipboardFormatW(windows::core::PCWSTR(crate::wide::wide(FORMAT_CAN_INCLUDE).as_ptr()));
            GetClipboardData(fmt).ok().and_then(|h| block(h)).and_then(|b| b.get(..4).map(|d| u32::from_le_bytes([d[0], d[1], d[2], d[3]])))
        } else {
            None
        };
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        if let Verdict::Skip(why) = privacy::decide(&Present { names: &refs, can_include_dword: can_include }, own_write) {
            return Ok(Outcome::Skipped(why));
        }

        // files first
        if IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok()
            && let Ok(h) = GetClipboardData(CF_HDROP.0 as u32)
        {
            let hdrop = HDROP(h.0);
            let n = DragQueryFileW(hdrop, u32::MAX, None) as usize;
            if n > MAX_PATHS { return Ok(Outcome::Nothing); }
            let mut paths = Vec::with_capacity(n);
            let mut total_bytes = 0;
            for i in 0..n {
                let len = DragQueryFileW(hdrop, i as u32, None) as usize;
                if len == 0 || len > 32767 { return Ok(Outcome::Nothing); }
                total_bytes += len * 2;
                if total_bytes > MAX_BLOCK { return Ok(Outcome::Nothing); }
                let mut buf = vec![0u16; len + 1];
                if DragQueryFileW(hdrop, i as u32, Some(&mut buf)) as usize != len { return Ok(Outcome::Nothing); }
                paths.push(PathBuf::from(String::from_utf16_lossy(&buf[..len])));
            }
            let fmt = RegisterClipboardFormatW(w!("Preferred DropEffect"));
            let move_ = GetClipboardData(fmt).ok().and_then(|h| block(h)).is_some_and(|b| b.len() >= 4 && u32::from_le_bytes([b[0], b[1], b[2], b[3]]) & 2 != 0);
            if !paths.is_empty() {
                return Ok(Outcome::Item(Kept::Files { paths, move_ }));
            }
        }
        // then text (it wins over a picture: Word and Excel put a picture next to the text they copy)
        if IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).is_ok()
            && let Ok(h) = GetClipboardData(CF_UNICODETEXT.0 as u32)
            && let Some(b) = block(h)
        {
            let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
            let text = String::from_utf16_lossy(&units);
            if !text.trim().is_empty() {
                return Ok(Outcome::Item(Kept::Text(text)));
            }
        }
        // then a picture: PNG when there is one (keeps transparency), else the bitmap (Windows makes a CF_DIB from the other bitmap formats)
        if IsClipboardFormatAvailable(png_format()).is_ok()
            && let Ok(h) = GetClipboardData(png_format())
            && let Some(png) = block(h)
        {
            return Ok(Outcome::Item(Kept::Image { png_or_dib: png, is_png: true }));
        }
        if IsClipboardFormatAvailable(CF_DIB.0 as u32).is_ok()
            && let Ok(h) = GetClipboardData(CF_DIB.0 as u32)
            && let Some(dib) = block(h)
        {
            return Ok(Outcome::Item(Kept::Image { png_or_dib: dib, is_png: false }));
        }
    }
    Ok(Outcome::Nothing)
}
