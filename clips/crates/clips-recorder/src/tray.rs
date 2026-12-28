//! el icono junto al reloj (para que siempre se sepa si algo esta grabando)

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

/// clic en el icono
pub const CLICKED: u32 = WM_APP + 1;
/// la barra de tareas empezo de nuevo y hay que volver a poner el icono
pub const RETURNED: u32 = WM_APP + 2;
const FROM_ICON: u32 = WM_APP + 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Idle,
    Ready,
    Recording,
}

pub struct Tray {
    window: HWND,
    shown: Option<(Look, String)>,
    icon: Option<HICON>,
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    static RETURN: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let back = *RETURN.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    let thread = unsafe { GetCurrentThreadId() };
    if message == FROM_ICON && matches!(l.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP | WM_CONTEXTMENU) {
        let _ = unsafe { PostThreadMessageW(thread, CLICKED, WPARAM(0), LPARAM(0)) };
        return LRESULT(0);
    }
    if message == back {
        let _ = unsafe { PostThreadMessageW(thread, RETURNED, WPARAM(0), LPARAM(0)) };
    }
    // cerrar la sesion termina el programa con calma
    if message == WM_ENDSESSION && w.0 != 0 {
        unsafe { PostQuitMessage(0) };
    }
    unsafe { DefWindowProcW(window, message, w, l) }
}

/// un anillo con un punto en medio
fn draw(look: Look) -> Option<HICON> {
    const SIDE: usize = 32;
    let (ring, dot) = match look {
        Look::Idle => (0x9A_A0AC_u32, None),
        Look::Ready => (0xF2_F3F5, Some(0xF2_F3F5_u32)),
        Look::Recording => (0xFF_5A5F, Some(0xFF_5A5F)),
    };
    let mut pixels = [0_u8; SIDE * SIDE * 4];
    for y in 0..SIDE {
        for x in 0..SIDE {
            let far = (x as f32 - 15.5).hypot(y as f32 - 15.5);
            let edge = (1.8 - (far - 12.0).abs() + 0.5).clamp(0.0, 1.0);
            let middle = (6.0 - far + 0.5).clamp(0.0, 1.0);
            let (color, alpha) = match dot {
                Some(dot) if middle > edge => (dot, middle),
                _ => (ring, edge),
            };
            let at = (y * SIDE + x) * 4;
            pixels[at..at + 4].copy_from_slice(&[color as u8, (color >> 8) as u8, (color >> 16) as u8, (alpha * 255.0) as u8]);
        }
    }
    unsafe {
        let color = CreateBitmap(SIDE as i32, SIDE as i32, 1, 32, Some(pixels.as_ptr().cast()));
        let mask = CreateBitmap(SIDE as i32, SIDE as i32, 1, 1, Some([0_u8; SIDE * SIDE / 8].as_ptr().cast()));
        let icon = CreateIconIndirect(&ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: color, ..Default::default() }).ok();
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

impl Tray {
    pub fn new() -> Option<Tray> {
        let class = w!("AtlasClipsIcono");
        unsafe { RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(procedure), lpszClassName: class, ..Default::default() }) };
        let window = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW, class, w!("Atlas Clips"), WS_POPUP, 0, 0, 0, 0, None, None, None, None) }.ok()?;
        Some(Tray { window, shown: None, icon: None })
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.window, uID: 1, ..Default::default() }
    }

    pub fn show(&mut self, look: Look, tip: &str) {
        let next = Some((look, tip.to_string()));
        if self.shown == next {
            return;
        }
        if self.shown.as_ref().map(|(look, _)| *look) != Some(look) {
            if let Some(old) = self.icon.take() {
                let _ = unsafe { DestroyIcon(old) };
            }
            self.icon = draw(look);
        }
        let mut data = self.data();
        data.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
        data.uCallbackMessage = FROM_ICON;
        data.hIcon = self.icon.unwrap_or_default();
        for (to, from) in data.szTip.iter_mut().zip(tip.encode_utf16().take(120)) {
            *to = from;
        }
        let known = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool();
        if known || unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool() {
            self.shown = next;
        }
    }

    /// la barra de tareas ya no lo tiene
    pub fn forget(&mut self) {
        self.shown = None;
    }

    /// muestra las opciones y devuelve la elegida
    pub fn menu(&self, items: &[(u32, String)]) -> u32 {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return 0 };
            for (number, text) in items {
                let _ = if *number == 0 { AppendMenuW(menu, MF_SEPARATOR, 0, None) } else { AppendMenuW(menu, MF_STRING, *number as usize, &HSTRING::from(text)) };
            }
            let mut at = POINT::default();
            let _ = GetCursorPos(&mut at);
            // sin esto el menu no se cierra al pulsar fuera
            let _ = SetForegroundWindow(self.window);
            let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, None, self.window, None);
            let _ = DestroyMenu(menu);
            chosen.0 as u32
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &self.data()) };
    }
}
