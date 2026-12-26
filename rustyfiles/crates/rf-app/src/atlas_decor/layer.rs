//! the process that draws the decorations over the islands of the Dock
//!
//! it finds the islands from outside (their visible region) and never touches them
//! clicks pass through and the windows are destroyed while something covers the screen

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

use windows::Win32::Foundation::{COLORREF, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, CreateRectRgn,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, GetRgnBox, GetWindowRgn, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow, ReleaseDC, SelectObject,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, OpenInputDesktop};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Shell::{QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows, GW_HWNDPREV, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, HWND_TOPMOST, IsWindowVisible, IsZoomed, MSG, PM_REMOVE, PeekMessageW,
    RegisterClassW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, ShowWindow, TranslateMessage, ULW_ALPHA,
    UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_CAPTION, WS_POPUP,
};
use windows::core::{BOOL, w};

use super::render::{self, Canvas, Pose, Rect, Sprite};
use super::{Anchor, Decor};

/// a window of the Dock that is visible along the bottom of a screen
#[derive(Clone, Copy, Debug, PartialEq)]
struct Island {
    window: isize,
    area: Rect,
    monitor: isize,
    screen: Rect,
    scale: f32,
}

/// the island of each anchor on one screen (a missing one hides its items instead of moving them)
fn assign(islands: &[Island]) -> [Option<Island>; 3] {
    let mut list: Vec<Island> = islands.to_vec();
    // a band as wide as the screen is the backdrop of the one bar style and not an island
    if list.len() > 1 {
        list.retain(|island| island.area.width < island.screen.width * 9 / 10);
    }
    let centre = |screen: Rect| screen.x + screen.width / 2;
    let end = |area: Rect| area.x + area.width;
    let left = list.iter().copied().filter(|i| end(i.area) < centre(i.screen)).min_by_key(|i| i.area.x);
    let middle = list.iter().copied().find(|i| i.area.x <= centre(i.screen) && end(i.area) >= centre(i.screen));
    let right = list.iter().copied().filter(|i| i.area.x > centre(i.screen)).max_by_key(|i| end(i.area));
    [left, middle, right]
}

/// an island of a Dock at the bottom (short and touching the lower edge of its screen)
fn is_island(area: Rect, screen: Rect, scale: f32) -> bool {
    let gap = screen.y + screen.height - (area.y + area.height);
    area.width > 0 && area.height > 0 && (area.height as f32) <= 180.0 * scale && gap >= -4 && (gap as f32) <= 40.0 * scale
}

fn rect(value: RECT) -> Rect {
    Rect { x: value.left, y: value.top, width: value.right - value.left, height: value.bottom - value.top }
}

fn screen_of(window: HWND) -> Option<(HMONITOR, Rect)> {
    let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool().then(|| (monitor, rect(info.rcMonitor)))
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

fn class_of(window: HWND) -> String {
    let mut name = [0_u16; 64];
    let length = unsafe { GetClassNameW(window, &mut name) }.clamp(0, 64) as usize;
    String::from_utf16_lossy(&name[..length])
}

struct Search {
    dock: u32,
    found: Vec<Island>,
}

unsafe extern "system" fn look(window: HWND, data: LPARAM) -> BOOL {
    // SAFETY (`data` is the search `islands` passes and lives for the whole enumeration)
    let search = unsafe { &mut *(data.0 as *mut Search) };
    if process_of(window) != search.dock || !unsafe { IsWindowVisible(window) }.as_bool() {
        return true.into();
    }
    let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32;
    let wanted = WS_EX_TOPMOST.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0;
    if style & wanted != wanted || class_of(window) != "GPUI::Window" {
        return true.into();
    }
    let mut outer = RECT::default();
    let mut visible = RECT::default();
    if unsafe { GetWindowRect(window, &mut outer) }.is_err() {
        return true.into();
    }
    // the window is larger than the island so its visible region is what counts
    let region = unsafe { CreateRectRgn(0, 0, 0, 0) };
    let kind = unsafe { GetWindowRgn(window, region) };
    let boxed = unsafe { GetRgnBox(region, &mut visible) };
    let _ = unsafe { DeleteObject(region.into()) };
    if kind.0 <= 1 || boxed.0 <= 1 {
        return true.into();
    }
    let area = Rect { x: outer.left + visible.left, y: outer.top + visible.top, width: visible.right - visible.left, height: visible.bottom - visible.top };
    if let Some((monitor, screen)) = screen_of(window) {
        let scale = (unsafe { GetDpiForWindow(window) }.max(96)) as f32 / 96.0;
        if is_island(area, screen, scale) {
            search.found.push(Island { window: window.0 as isize, area, monitor: monitor.0 as isize, screen, scale });
        }
    }
    true.into()
}

fn islands(dock: u32) -> Vec<Island> {
    let mut search = Search { dock, found: Vec::new() };
    let _ = unsafe { EnumWindows(Some(look), LPARAM(&mut search as *mut Search as isize)) };
    search.found
}

/// reasons to take every decoration away (nothing should sit over a game or a locked screen)
fn resting() -> bool {
    let full = [QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, QUNS_PRESENTATION_MODE];
    if unsafe { SHQueryUserNotificationState() }.is_ok_and(|state| full.contains(&state)) {
        return true;
    }
    match unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) } {
        Ok(desktop) => {
            let _ = unsafe { CloseDesktop(desktop) };
            false
        }
        Err(_) => true,
    }
}

/// battery saver keeps the decorations but stops their animation
fn saving_power() -> bool {
    let mut power = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut power) }.is_ok() && power.SystemStatusFlag == 1
}

fn pointer_near(islands: &[Island]) -> bool {
    let mut point = POINT::default();
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        return false;
    }
    islands.iter().any(|island| {
        let (area, reach) = (island.area, (120.0 * island.scale) as i32);
        (area.x - reach..area.x + area.width + reach).contains(&point.x) && (area.y - reach..area.y + area.height + reach).contains(&point.y)
    })
}

/// the screen a full screen program in front is covering
fn covered(dock: u32) -> Option<isize> {
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() || process_of(window) == dock {
        return None;
    }
    // a maximized window with a title bar is not full screen (a borderless game that says so is)
    let titled = unsafe { GetWindowLongPtrW(window, GWL_STYLE) } as u32 & WS_CAPTION.0 == WS_CAPTION.0;
    if titled && unsafe { IsZoomed(window) }.as_bool() {
        return None;
    }
    if matches!(class_of(window).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
        return None;
    }
    let mut outer = RECT::default();
    unsafe { GetWindowRect(window, &mut outer) }.ok()?;
    let (monitor, screen) = screen_of(window)?;
    let covers = outer.left <= screen.x && outer.top <= screen.y && outer.right >= screen.x + screen.width && outer.bottom >= screen.y + screen.height;
    covers.then_some(monitor.0 as isize)
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(window, message, w, l) }
}

/// a transparent window that lets every click through (hidden until shown)
fn create() -> Option<HWND> {
    let class = w!("AtlasDecor");
    let definition = WNDCLASSW { lpfnWndProc: Some(procedure), lpszClassName: class, ..Default::default() };
    // a second registration fails and that is fine
    unsafe { RegisterClassW(&definition) };
    let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
    unsafe { CreateWindowExW(style, class, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, None, None) }.ok()
}

fn paint(window: HWND, canvas: &Canvas) -> windows::core::Result<()> {
    let area = canvas.area;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: area.width,
            // negative so the first row is the top one
            biHeight: -area.height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        let result = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0).and_then(|bitmap| {
            // SAFETY (the section holds width by height pixels of four bytes as the canvas does)
            std::ptr::copy_nonoverlapping(canvas.pixels.as_ptr(), bits.cast::<u8>(), canvas.pixels.len());
            let previous = SelectObject(memory, bitmap.into());
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let updated = UpdateLayeredWindow(
                window,
                Some(screen),
                Some(&POINT { x: area.x, y: area.y }),
                Some(&SIZE { cx: area.width, cy: area.height }),
                Some(memory),
                Some(&POINT { x: 0, y: 0 }),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(memory, previous);
            let _ = DeleteObject(bitmap.into());
            updated
        });
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        result
    }
}

/// keeps the window right above its island and under whatever the island is under
fn place(window: HWND, island: isize) {
    let island = HWND(island as *mut _);
    let above = unsafe { GetWindow(island, GW_HWNDPREV) }.ok().filter(|above| !above.is_invalid());
    if above == Some(window) {
        return;
    }
    let after = above.unwrap_or(HWND_TOPMOST);
    let _ = unsafe { SetWindowPos(window, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
}

struct Surface {
    window: HWND,
    /// what is painted now (to paint only when something changed)
    painted: Option<(Rect, Vec<(u32, usize, Pose)>)>,
}

impl Drop for Surface {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

#[derive(Default)]
struct Loaded {
    decor: Decor,
    stamp: Option<SystemTime>,
    /// `None` for a picture that could not be read (not tried again until the file list changes)
    sprites: HashMap<String, Option<Sprite>>,
}

impl Loaded {
    fn refresh(&mut self) -> bool {
        let stamp = super::config_path().and_then(|path| std::fs::metadata(path).ok()).and_then(|meta| meta.modified().ok());
        if stamp == self.stamp {
            return false;
        }
        self.stamp = stamp;
        self.decor = super::load();
        let used: Vec<String> = self.decor.items.iter().map(|item| item.file.clone()).collect();
        self.sprites.retain(|file, sprite| sprite.is_some() && used.contains(file));
        if let Some(folder) = super::pictures() {
            for file in used {
                self.sprites.entry(file).or_insert_with_key(|file| {
                    render::read_limited(&folder.join(file)).and_then(|bytes| render::decode(&bytes)).ok()
                });
            }
        }
        true
    }
}

/// draws every anchor of every screen that needs it and says whether something is moving
fn draw(dock: u32, loaded: &Loaded, surfaces: &mut HashMap<(isize, Anchor), Surface>, elapsed: u64) -> bool {
    let found = islands(dock);
    let hidden = covered(dock);
    let frozen = saving_power();
    let mut monitors: Vec<isize> = found.iter().map(|island| island.monitor).collect();
    monitors.sort_unstable();
    monitors.dedup();
    let mut wanted = Vec::new();
    // the pointer makes the islands grow so they are followed closely then
    let mut moving = pointer_near(&found);
    for monitor in monitors {
        if hidden == Some(monitor) {
            continue;
        }
        let here: Vec<Island> = found.iter().copied().filter(|island| island.monitor == monitor).collect();
        for (anchor, island) in [Anchor::Left, Anchor::Middle, Anchor::Right].into_iter().zip(assign(&here)) {
            let Some(island) = island else { continue };
            let mut scene = Vec::new();
            for item in loaded.decor.items.iter().filter(|item| item.anchor == anchor) {
                let Some(Some(sprite)) = loaded.sprites.get(&item.file) else { continue };
                let still = item.paused || frozen;
                let frame = if still { 0 } else { sprite.frame_at(elapsed, item.speed) };
                moving |= sprite.is_animated() && !still;
                scene.push((item.id, frame, Pose::of(item, island.area, island.scale), sprite));
            }
            let Some(area) = scene.iter().map(|(_, _, pose, _)| pose.bounds()).reduce(Rect::union) else { continue };
            let key = (monitor, anchor);
            let surface = match surfaces.entry(key) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let Some(window) = create() else { continue };
                    entry.insert(Surface { window, painted: None })
                }
            };
            wanted.push(key);
            let state: Vec<(u32, usize, Pose)> = scene.iter().map(|(id, frame, pose, _)| (*id, *frame, *pose)).collect();
            let next = Some((area, state));
            if surface.painted != next {
                // a change of place is followed closely for a moment
                moving |= surface.painted.as_ref().map(|(area, _)| *area) != Some(area);
                let Some(mut canvas) = Canvas::new(area) else { continue };
                for (_, frame, pose, sprite) in &scene {
                    if let Some(frame) = sprite.frames.get(*frame) {
                        canvas.draw(frame, pose);
                    }
                }
                if paint(surface.window, &canvas).is_ok() {
                    let _ = unsafe { ShowWindow(surface.window, SW_SHOWNOACTIVATE) };
                    surface.painted = next;
                }
            }
            place(surface.window, island.window);
        }
    }
    surfaces.retain(|key, _| wanted.contains(key));
    moving
}

pub(super) fn run(dock: u32) {
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    // ends with the Dock that started it
    let Ok(parent): windows::core::Result<HANDLE> = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, dock) }) else { return };
    let started = Instant::now();
    let mut loaded = Loaded::default();
    let mut surfaces = HashMap::new();
    let mut looked: Option<Instant> = None;
    let mut wait = 0;
    // waiting on the Dock itself ends this as soon as it does
    while unsafe { WaitForSingleObject(parent, wait) } != WAIT_OBJECT_0 {
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        if looked.is_none_or(|at| at.elapsed() >= Duration::from_millis(120)) {
            looked = Some(Instant::now());
            loaded.refresh();
        }
        // nothing to draw means no reason to stay (the Dock starts another when there is)
        if !super::wanted(&loaded.decor) {
            break;
        }
        wait = if resting() {
            surfaces.clear();
            1000
        } else if draw(dock, &loaded, &mut surfaces, started.elapsed().as_millis() as u64) {
            33
        } else {
            200
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn island(x: i32, width: i32) -> Island {
        let screen = Rect { x: 0, y: 0, width: 1920, height: 1080 };
        Island { window: x as isize, area: Rect { x, y: 1024, width, height: 53 }, monitor: 1, screen, scale: 1.0 }
    }

    #[test]
    fn atlas_decor_tells_the_islands_apart() {
        let found = [island(1557, 351), island(658, 620), island(12, 295)];
        let x = |islands: &[Island]| assign(islands).map(|island| island.map(|island| island.area.x));
        assert_eq!(x(&found), [Some(12), Some(658), Some(1557)]);
        assert_eq!(x(&[island(658, 620)]), [None, Some(658), None]);
        assert_eq!(x(&[island(12, 295), island(1557, 351)]), [Some(12), None, Some(1557)]);
        assert_eq!(x(&[island(0, 1920), island(12, 295)]), [Some(12), None, None]);
        assert_eq!(x(&[]), [None, None, None]);
    }

    #[test]
    fn atlas_decor_ignores_panels_above_the_dock() {
        let screen = Rect { x: 0, y: 0, width: 1920, height: 1080 };
        assert!(is_island(Rect { x: 658, y: 1023, width: 620, height: 57 }, screen, 1.0));
        assert!(!is_island(Rect { x: 600, y: 400, width: 700, height: 600 }, screen, 1.0));
        assert!(!is_island(Rect { x: 700, y: 900, width: 200, height: 60 }, screen, 1.0));
    }

    /// the window is painted without ever being shown
    #[test]
    fn atlas_decor_can_paint_a_window() {
        let window = create().expect("a layered window");
        let mut canvas = Canvas::new(Rect { x: 10, y: 10, width: 16, height: 8 }).unwrap();
        canvas.pixels.fill(128);
        paint(window, &canvas).expect("painted");
        assert!(!unsafe { IsWindowVisible(window) }.as_bool());
        let _ = unsafe { DestroyWindow(window) };
    }
}
