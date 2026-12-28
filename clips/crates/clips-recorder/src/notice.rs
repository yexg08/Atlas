//! el recuadro que avisa (no roba el foco ni recibe clics ni sale en los clips) y los sonidos

use std::cell::RefCell;
use std::sync::OnceLock;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

const WIDTH: i32 = 300;
const HEIGHT: i32 = 68;
/// lo que dura a la vista
const SHOWN: u32 = 2600;
const HIDE: usize = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Saved,
    Started,
    Trouble,
}

#[derive(Default)]
struct Text {
    title: String,
    detail: String,
    color: u32,
    scale: f32,
}

thread_local! {
    static TEXT: RefCell<Text> = RefCell::default();
}

pub struct Notice {
    window: HWND,
}

fn font(size: f32, heavy: bool, scale: f32) -> HFONT {
    let weight = if heavy { FW_SEMIBOLD.0 } else { FW_NORMAL.0 } as i32;
    unsafe { CreateFontW(-(size * scale) as i32, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI")) }
}

fn bgr(color: u32) -> COLORREF {
    COLORREF(((color & 0xFF) << 16) | (color & 0xFF00) | ((color >> 16) & 0xFF))
}

fn paint(window: HWND) {
    TEXT.with_borrow(|text| unsafe {
        let mut state = PAINTSTRUCT::default();
        let screen = BeginPaint(window, &mut state);
        let mut area = RECT::default();
        let _ = GetClientRect(window, &mut area);
        let px = |value: f32| (value * text.scale) as i32;
        let ground = CreateSolidBrush(bgr(0x1B_1D23));
        FillRect(screen, &area, ground);
        let mark = CreateSolidBrush(bgr(text.color));
        let old = SelectObject(screen, mark.into());
        let pen = SelectObject(screen, GetStockObject(NULL_PEN));
        let _ = Ellipse(screen, px(20.0), px(27.0), px(34.0), px(41.0));
        SelectObject(screen, pen);
        SelectObject(screen, old);
        SetBkMode(screen, TRANSPARENT);
        for (words, top, size, heavy, color) in [(&text.title, 12.0, 15.0, true, 0xF5_F6F8), (&text.detail, 35.0, 12.5, false, 0xB4_B9C4)] {
            // el sistema falla al dibujar un texto vacio
            if words.is_empty() {
                continue;
            }
            let font = font(size, heavy, text.scale);
            let old = SelectObject(screen, font.into());
            SetTextColor(screen, bgr(color));
            let mut line = RECT { left: px(50.0), top: px(top), right: area.right - px(16.0), bottom: px(top + 24.0) };
            let mut words: Vec<u16> = words.encode_utf16().collect();
            DrawTextW(screen, &mut words, &mut line, DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
            SelectObject(screen, old);
            let _ = DeleteObject(font.into());
        }
        let _ = DeleteObject(ground.into());
        let _ = DeleteObject(mark.into());
        let _ = EndPaint(window, &state);
    });
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_PAINT => {
            paint(window);
            LRESULT(0)
        }
        WM_TIMER if w.0 == HIDE => unsafe {
            let _ = KillTimer(Some(window), HIDE);
            let _ = ShowWindow(window, SW_HIDE);
            LRESULT(0)
        },
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }
}

impl Notice {
    pub fn new() -> Option<Notice> {
        let class = w!("AtlasClipsAviso");
        unsafe {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(procedure), lpszClassName: class, ..Default::default() });
            let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
            let window = CreateWindowExW(style, class, w!("Atlas Clips"), WS_POPUP, 0, 0, WIDTH, HEIGHT, None, None, None, None).ok()?;
            let _ = SetLayeredWindowAttributes(window, COLORREF(0), 245, LWA_ALPHA);
            let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
            let round = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), size_of_val(&round) as u32);
            Some(Notice { window })
        }
    }

    pub fn show(&self, monitor: isize, title: &str, detail: &str, color: u32) {
        let monitor = HMONITOR(monitor as *mut _);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dpi, mut same) = (96, 96);
        unsafe {
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return;
            }
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
            let scale = dpi.max(96) as f32 / 96.0;
            TEXT.set(Text { title: title.into(), detail: detail.into(), color, scale });
            let size = |value: i32| (value as f32 * scale) as i32;
            let (x, y) = (info.rcWork.right - size(WIDTH + 24), info.rcWork.top + size(24));
            let _ = SetWindowPos(self.window, Some(HWND_TOPMOST), x, y, size(WIDTH), size(HEIGHT), SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let _ = InvalidateRect(Some(self.window), None, true);
            SetTimer(Some(self.window), HIDE, SHOWN, None);
        }
    }
}

/// dos notas suaves como archivo de sonido
fn wave(notes: [f32; 2]) -> Vec<u8> {
    const RATE: u32 = 44_100;
    let count = RATE as usize / 5;
    let mut out = Vec::with_capacity(44 + count * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + count as u32 * 2).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(b"\x02\0\x10\0data");
    out.extend_from_slice(&(count as u32 * 2).to_le_bytes());
    for index in 0..count {
        let half = count / 2;
        let (note, place) = if index < half { (notes[0], index) } else { (notes[1], index - half) };
        // cada nota sube rapido y se apaga
        let part = place as f32 / half as f32;
        let shape = (part * 20.0).min(1.0) * (1.0 - part).powf(1.5);
        let value = (index as f32 * note * std::f32::consts::TAU / RATE as f32).sin() * shape * 0.22;
        out.extend_from_slice(&((value * 32767.0) as i16).to_le_bytes());
    }
    out
}

pub fn play(tone: Tone) {
    static WAVES: OnceLock<[Vec<u8>; 3]> = OnceLock::new();
    let waves = WAVES.get_or_init(|| [wave([880.0, 1318.5]), wave([659.3, 659.3]), wave([330.0, 247.0])]);
    let wave = &waves[tone as usize];
    // los datos viven mientras viva el programa
    let _ = unsafe { PlaySoundW(PCWSTR(wave.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sound_is_a_whole_file() {
        let wave = wave([880.0, 1318.5]);
        assert_eq!(wave.len(), 44 + u32::from_le_bytes(wave[40..44].try_into().unwrap()) as usize);
        assert_eq!(&wave[36..40], b"data");
        assert_eq!(u32::from_le_bytes(wave[4..8].try_into().unwrap()) as usize, wave.len() - 8);
    }
}
