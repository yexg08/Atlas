//! what the card asks Windows about its own window

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, POINT, RECT, WAIT_TIMEOUT};
use windows::Win32::Graphics::Dwm::{DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, MonitorFromRect};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GA_ROOT, GW_HWNDPREV, GWL_EXSTYLE, GetAncestor, GetClassNameW, GetCursorPos, GetSystemMetrics, GetWindow, GetWindowLongPtrW, GetWindowRect, HWND_NOTOPMOST, HWND_TOP,
    SM_SWAPBUTTON, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WindowFromPoint,
};
use windows::core::w;

use crate::atlas_decor::layer::desktop_cover;
use crate::atlas_decor::render::Rect;

fn handle(window: isize) -> HWND {
    HWND(window as *mut _)
}

fn rect(value: RECT) -> Rect {
    Rect { x: value.left, y: value.top, width: value.right - value.left, height: value.bottom - value.top }
}

/// no taskbar button and no focus when clicked (so it never comes in front of a program)
pub fn prepare(window: isize) {
    let window = handle(window);
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        let next = (style | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) & !WS_EX_APPWINDOW.0;
        SetWindowLongPtrW(window, GWL_EXSTYLE, next as isize);
        // the card draws its own round edge and the straight line of Windows would stick out of it
        for (attribute, value) in [(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND.0 as u32), (DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE), (DWMWA_NCRENDERING_POLICY, DWMNCRP_DISABLED.0 as u32)] {
            let _ = DwmSetWindowAttribute(window, attribute, (&raw const value).cast(), size_of::<u32>() as u32);
        }
        let _ = SetWindowPos(window, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

/// puts the window right above the desktop and under every program
pub fn settle(window: isize, dock: u32) {
    let window = handle(window);
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let primary = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    let cover = unsafe { GetMonitorInfoW(primary, &mut info) }.as_bool().then(|| desktop_cover(dock, rect(info.rcMonitor))).flatten();
    let Some(mut floor) = cover.or_else(|| unsafe { FindWindowW(w!("Progman"), None) }.ok()) else { return };
    let over = |below: HWND| unsafe { GetWindow(below, GW_HWNDPREV) }.ok().filter(|above| !above.is_invalid());
    // the old clock panel puts itself right above the desktop so this card stays over it instead of trading places
    while let Some(next) = over(floor).filter(|next| is_old_panel(*next)) {
        floor = next;
    }
    let above = over(floor);
    let after = match above {
        Some(above) if above == window => return,
        // under a window that is always on top there is no other program (the top of the ordinary ones is the same place)
        Some(above) if unsafe { GetWindowLongPtrW(above, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 == 0 => above,
        _ => HWND_TOP,
    };
    let _ = unsafe { SetWindowPos(window, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
}

/// a window of the decorations helper that is not always on top (the clock and status panel)
fn is_old_panel(window: HWND) -> bool {
    let mut name = [0_u16; 32];
    let length = unsafe { GetClassNameW(window, &mut name) }.clamp(0, 32) as usize;
    String::from_utf16_lossy(&name[..length]) == "AtlasDecor" && unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 == 0
}

/// whether any of the card can be seen (five points of it)
pub fn exposed(window: isize) -> bool {
    let area = bounds(window);
    let inset = area.height / 6;
    let points = [
        (area.x + area.width / 2, area.y + area.height / 2),
        (area.x + inset, area.y + inset),
        (area.x + area.width - inset, area.y + inset),
        (area.x + inset, area.y + area.height - inset),
        (area.x + area.width - inset, area.y + area.height - inset),
    ];
    points.into_iter().any(|(x, y)| {
        let hit = unsafe { WindowFromPoint(POINT { x, y }) };
        !hit.is_invalid() && unsafe { GetAncestor(hit, GA_ROOT) } == handle(window)
    })
}

pub fn bounds(window: isize) -> Rect {
    let mut area = RECT::default();
    let _ = unsafe { GetWindowRect(handle(window), &mut area) };
    rect(area)
}

/// the usable area of the screen nearest to a rectangle (of the main one for `None`)
pub fn work_area(near: Option<Rect>) -> Rect {
    let monitor = match near {
        Some(area) => {
            let area = RECT { left: area.x, top: area.y, right: area.x + area.width, bottom: area.y + area.height };
            unsafe { MonitorFromRect(&area, MONITOR_DEFAULTTONEAREST) }
        }
        None => unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) },
    };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() { rect(info.rcWork) } else { Rect { x: 0, y: 0, width: 1280, height: 720 } }
}

pub fn move_to(window: isize, at: (i32, i32)) {
    let _ = unsafe { SetWindowPos(handle(window), None, at.0, at.1, 0, 0, windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE) };
}

pub fn pointer() -> (i32, i32) {
    let mut point = POINT::default();
    let _ = unsafe { GetCursorPos(&mut point) };
    (point.x, point.y)
}

/// the main button is down (the right one for a left handed mouse)
pub fn pressed() -> bool {
    let button = if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 { VK_RBUTTON } else { VK_LBUTTON };
    (unsafe { GetAsyncKeyState(i32::from(button.0)) } as u16) & 0x8000 != 0
}

/// the process of the Dock (the card ends with it)
pub struct Parent(HANDLE);

impl Parent {
    pub fn open(process: u32) -> Option<Parent> {
        unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, process) }.ok().map(Parent)
    }

    pub fn alive(&self) -> bool {
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_TIMEOUT }
    }
}

impl Drop for Parent {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
