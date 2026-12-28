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

/// lado del icono en puntos
const SIDE: usize = 32;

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

/// si un punto queda dentro de una figura
fn within(shape: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut inside = false;
    for (index, &(ax, ay)) in shape.iter().enumerate() {
        let (bx, by) = shape[(index + 1) % shape.len()];
        if (ay > y) != (by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax {
            inside = !inside;
        }
    }
    inside
}

/// el color de un punto de la claqueta (medidas de `branding/atlas-clips.svg` en su version pequena)
fn clapper(look: Look, x: f32, y: f32) -> Option<u32> {
    // las esquinas redondas del fondo
    let (far_x, far_y) = ((x - 640.0).abs() - 404.0, (y - 640.0).abs() - 404.0);
    if far_x > 0.0 && far_y > 0.0 && far_x.hypot(far_y) > 236.0 {
        return None;
    }
    let (body, stripe, last) = match look {
        Look::Idle => (0x8A_909B_u32, 0x8A_909B, 0x8A_909B),
        Look::Ready => (0xFF_FFFF, 0xFF_FFFF, 0xFF_4B4B),
        Look::Recording => (0xFF_4B4B, 0xFF_FFFF, 0xFF_4B4B),
    };
    if (200.0..1080.0).contains(&x) && (620.0..1050.0).contains(&y) {
        return Some(if within(&[(530.0, 700.0), (530.0, 970.0), (780.0, 835.0)], x, y) { 0 } else { body });
    }
    // la parte de arriba esta inclinada once grados desde su extremo izquierdo
    let (sin, cos) = 11.0_f32.to_radians().sin_cos();
    let (away, up) = (x - 200.0, y - 555.0);
    let (along, high) = (away * cos - up * sin + 200.0, away * sin + up * cos + 555.0);
    for index in 0..3_u8 {
        let left = 200.0 + f32::from(index) * 305.0;
        if within(&[(left + 70.0, 400.0), (left + 285.0, 400.0), (left + 215.0, 555.0), (left, 555.0)], along, high) {
            return Some(if index == 2 { last } else { stripe });
        }
    }
    Some(0)
}

/// los puntos del icono en azul verde rojo y opacidad
fn painted(look: Look) -> [u8; SIDE * SIDE * 4] {
    const FINE: usize = 4;
    let mut pixels = [0_u8; SIDE * SIDE * 4];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (mut sum, mut seen) = ([0_u32; 3], 0_u32);
        for part in 0..FINE * FINE {
            let place = |whole: usize, part: usize| (whole as f32 + (part as f32 + 0.5) / FINE as f32) * 1280.0 / SIDE as f32;
            if let Some(color) = clapper(look, place(index % SIDE, part % FINE), place(index / SIDE, part / FINE)) {
                for (sum, shift) in sum.iter_mut().zip([0, 8, 16]) {
                    *sum += color >> shift & 255;
                }
                seen += 1;
            }
        }
        if seen > 0 {
            *pixel = [(sum[0] / seen) as u8, (sum[1] / seen) as u8, (sum[2] / seen) as u8, (seen * 255 / (FINE * FINE) as u32) as u8];
        }
    }
    pixels
}

/// la claqueta (gris en espera y con el cuerpo rojo mientras graba)
fn draw(look: Look) -> Option<HICON> {
    let pixels = painted(look);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_says_what_it_is_doing() {
        let at = |look: Look, x: usize, y: usize| {
            let pixels = painted(look);
            let start = (y * SIDE + x) * 4;
            [pixels[start], pixels[start + 1], pixels[start + 2], pixels[start + 3]]
        };
        // el cuerpo cambia con lo que hace y el fondo no
        assert_eq!(at(Look::Ready, 8, 20), [255, 255, 255, 255]);
        assert_eq!(at(Look::Recording, 8, 20), [0x4B, 0x4B, 0xFF, 255]);
        assert_eq!(at(Look::Idle, 8, 20), [0x9B, 0x90, 0x8A, 255]);
        assert_eq!(at(Look::Ready, 16, 29), [0, 0, 0, 255]);
        assert_eq!(at(Look::Ready, 0, 0)[3], 0, "la esquina es redonda");
        // la ultima franja es la roja
        assert_eq!(at(Look::Ready, 24, 8), [0x4B, 0x4B, 0xFF, 255]);
    }
}
