//! the process that draws the decorations over the islands of the Dock
//!
//! it finds the islands from outside (their visible region) and never touches them
//! clicks pass through and the windows are destroyed while something covers the screen

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

use windows::Win32::Foundation::{COLORREF, FILETIME, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, DEFAULT_CHARSET, FW_NORMAL, FW_SEMIBOLD, GdiFlush, GetTextExtentPoint32W, MONITOR_DEFAULTTOPRIMARY,
    MonitorFromPoint, OUT_DEFAULT_PRECIS, SetBkMode, SetTextColor, TRANSPARENT, TextOutW, AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, CreateRectRgn,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, GetRgnBox, GetWindowRgn, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow, ReleaseDC, SelectObject,
};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetLastInputInfo, LASTINPUTINFO, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, OpenInputDesktop};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Shell::{QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows, GW_HWNDPREV, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, HWND_BOTTOM, HWND_TOP, HWND_TOPMOST, IsWindowVisible, IsZoomed, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW,
    QS_ALLINPUT, SW_RESTORE, SWP_ASYNCWINDOWPOS, SWP_NOZORDER, WM_HOTKEY,
    RegisterClassW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, ShowWindow, TranslateMessage, ULW_ALPHA,
    UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_CAPTION, WS_POPUP,
};
use windows::core::{BOOL, w};

use atlas_runtime::theme::Paint;

use super::render::{self, Canvas, Frame, Pose, Rect, Sprite};
use super::{Anchor, Behavior, Decor, art, motion, profiles, widgets, zones};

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
pub(crate) fn saving_power() -> bool {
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
fn create(topmost: bool) -> Option<HWND> {
    let class = w!("AtlasDecor");
    let definition = WNDCLASSW { lpfnWndProc: Some(procedure), lpszClassName: class, ..Default::default() };
    // a second registration fails and that is fine
    unsafe { RegisterClassW(&definition) };
    let mut style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    if topmost {
        style |= WS_EX_TOPMOST;
    }
    unsafe { CreateWindowExW(style, class, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, None, None) }.ok()
}

/// the bitmap a window is painted from (kept while the size does not change)
struct Bitmap {
    memory: HDC,
    handle: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
    size: (i32, i32),
}

impl Bitmap {
    fn new(width: i32, height: i32) -> windows::core::Result<Bitmap> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // negative so the first row is the top one
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let screen = GetDC(None);
            let mut bits = std::ptr::null_mut();
            let created = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0);
            let memory = CreateCompatibleDC(Some(screen));
            ReleaseDC(None, screen);
            match created {
                Ok(handle) => {
                    let previous = SelectObject(memory, handle.into());
                    Ok(Bitmap { memory, handle, previous, bits: bits.cast(), size: (width, height) })
                }
                Err(error) => {
                    let _ = DeleteDC(memory);
                    Err(error)
                }
            }
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.memory, self.previous);
            let _ = DeleteObject(self.handle.into());
            let _ = DeleteDC(self.memory);
        }
    }
}

fn paint(window: HWND, canvas: &Canvas, kept: &mut Option<Bitmap>) -> windows::core::Result<()> {
    let area = canvas.area;
    let bitmap = match kept.take().filter(|bitmap| bitmap.size == (area.width, area.height)) {
        Some(bitmap) => bitmap,
        None => Bitmap::new(area.width, area.height)?,
    };
    let result = unsafe {
        // SAFETY (the section holds width by height pixels of four bytes as the canvas does)
        std::ptr::copy_nonoverlapping(canvas.pixels.as_ptr(), bitmap.bits, canvas.pixels.len());
        let screen = GetDC(None);
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let updated = UpdateLayeredWindow(
            window,
            Some(screen),
            Some(&POINT { x: area.x, y: area.y }),
            Some(&SIZE { cx: area.width, cy: area.height }),
            Some(bitmap.memory),
            Some(&POINT { x: 0, y: 0 }),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        ReleaseDC(None, screen);
        updated
    };
    *kept = Some(bitmap);
    result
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
    bitmap: Option<Bitmap>,
    /// what is painted now (to paint only when something changed)
    painted: Option<(Rect, Vec<(u32, u64, Pose)>)>,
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
    /// mascot frames by name and pose and size of a dot
    mascots: HashMap<(String, art::Pose, u32), Frame>,
    /// particle frames by size in pixels
    particles: HashMap<u32, Frame>,
}

impl Loaded {
    fn refresh(&mut self) -> bool {
        let stamp = super::config_path().and_then(|path| std::fs::metadata(path).ok()).and_then(|meta| meta.modified().ok());
        if stamp == self.stamp {
            return false;
        }
        self.stamp = stamp;
        let next = super::load();
        if next.particles != self.decor.particles {
            self.particles.clear();
        }
        self.decor = next;
        let used: Vec<String> = self.decor.items.iter().map(|item| item.file.clone()).filter(|file| !file.starts_with("mascot.")).collect();
        self.sprites.retain(|file, sprite| sprite.is_some() && used.contains(file));
        if self.mascots.len() > 96 {
            self.mascots.clear();
        }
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

/// what the moment looks like for everything that moves
#[derive(Clone, Copy)]
struct Moment {
    elapsed: u64,
    /// battery saver (nothing moves)
    frozen: bool,
    /// seconds since the keyboard or the mouse was used
    idle: u64,
    pointer: POINT,
}

/// particles over one island go from this high down to just under its top edge
const PARTICLE_HEIGHT: f32 = 90.0;

fn particle_box(island: &Island) -> Rect {
    let above = (PARTICLE_HEIGHT * island.scale) as i32;
    Rect { x: island.area.x, y: island.area.y - above, width: island.area.width, height: above + (6.0 * island.scale) as i32 }
}

/// draws every anchor of every screen that needs it and says whether something is moving
fn draw(dock: u32, loaded: &mut Loaded, surfaces: &mut HashMap<(isize, Anchor), Surface>, mut now: Moment) -> bool {
    let found = islands(dock);
    let hidden = covered(dock);
    let mut monitors: Vec<isize> = found.iter().map(|island| island.monitor).collect();
    monitors.sort_unstable();
    monitors.dedup();
    let mut wanted = Vec::new();
    // the pointer makes the islands grow so they are followed closely then
    let mut moving = pointer_near(&found);
    if now.frozen {
        now.elapsed = 0;
        now.idle = 0;
    }
    let Loaded { decor, sprites, mascots, particles, .. } = loaded;
    let falling = decor.particles;
    for monitor in monitors {
        if hidden == Some(monitor) {
            continue;
        }
        let here: Vec<Island> = found.iter().copied().filter(|island| island.monitor == monitor).collect();
        for (anchor, island) in [Anchor::Left, Anchor::Middle, Anchor::Right].into_iter().zip(assign(&here)) {
            let Some(island) = island else { continue };
            // what each item looks like now
            let mut scene: Vec<(u32, u64, Pose, Option<(String, art::Pose, u32)>, String, usize)> = Vec::new();
            for item in decor.items.iter().filter(|item| item.anchor == anchor) {
                let step = motion::motion(item, island.area.width as f32 / island.scale, now.elapsed, now.idle);
                let mut shown = item.clone();
                shown.x = step.x;
                shown.flip ^= step.backwards;
                let mut pose = Pose::of(&shown, island.area, island.scale);
                pose.y -= step.lift * island.scale;
                let bounds = pose.bounds();
                // the pointer over a mascot makes it hop
                let touched = (bounds.x..bounds.x + bounds.width).contains(&now.pointer.x) && (bounds.y..bounds.y + bounds.height).contains(&now.pointer.y);
                if touched && item.behavior != Behavior::Still && !now.frozen {
                    pose.y -= (now.elapsed as f32 / 90.0).sin().abs() * 8.0 * island.scale;
                    moving = true;
                }
                if let Some(name) = item.file.strip_prefix("mascot.") {
                    let dot = ((pose.width / 16.0).round() as u32).clamp(1, 16);
                    let key = (name.to_string(), step.pose, dot);
                    mascots.entry(key.clone()).or_insert_with(|| art::mascot(name, step.pose, dot));
                    moving |= !item.paused && !now.frozen;
                    scene.push((item.id, step.pose as u64, pose, Some(key), String::new(), 0));
                } else {
                    let Some(Some(sprite)) = sprites.get(&item.file) else { continue };
                    let still = item.paused || now.frozen;
                    let frame = if still { 0 } else { sprite.frame_at(now.elapsed, item.speed) };
                    moving |= !still && (sprite.is_animated() || matches!(item.behavior, Behavior::Walk | Behavior::Lively));
                    scene.push((item.id, frame as u64, pose, None, item.file.clone(), frame));
                }
            }
            let rain = (falling.kind != art::Kind::None).then(|| particle_box(&island));
            let area = scene.iter().map(|(_, _, pose, ..)| pose.bounds()).chain(rain).reduce(Rect::union);
            let Some(area) = area else { continue };
            let key = (monitor, anchor);
            let surface = match surfaces.entry(key) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let Some(window) = create(true) else { continue };
                    entry.insert(Surface { window, bitmap: None, painted: None })
                }
            };
            wanted.push(key);
            let mut state: Vec<(u32, u64, Pose)> = scene.iter().map(|(id, frame, pose, ..)| (*id, *frame, *pose)).collect();
            if rain.is_some() {
                moving |= !now.frozen;
                // the particles change with time
                let empty = Pose { x: 0.0, y: 0.0, width: 0.0, height: 0.0, rotation: 0.0, flip: false, opacity: 0.0 };
                state.push((0, (now.elapsed / 30) ^ (u64::from(falling.amount) << 32) ^ ((falling.kind as u64) << 48), empty));
            }
            let next = Some((area, state));
            if surface.painted != next {
                // a change of place is followed closely for a moment
                moving |= surface.painted.as_ref().map(|(area, _)| *area) != Some(area);
                let Some(mut canvas) = Canvas::new(area) else { continue };
                if let Some(rain) = rain {
                    let count = ((falling.amount as f32 * rain.width as f32 / island.scale / 900.0).ceil() as u32).clamp(1, 90);
                    let color = falling.color.unwrap_or(falling.kind.color());
                    for index in 0..count {
                        // three sizes so they do not all look the same
                        let side = ((8.0 + 3.0 * (index % 3) as f32) * island.scale * falling.size as f32 / 100.0).round() as u32;
                        let frame = particles.entry(side).or_insert_with(|| art::particle(falling.kind, side, color));
                        let (x, y, strength) = art::drift(falling.kind, index, now.elapsed as f32 / 1000.0, rain.width as f32, rain.height as f32);
                        canvas.stamp(frame, rain.x + x as i32, rain.y + y as i32, strength);
                    }
                }
                for (_, _, pose, mascot, file, index) in &scene {
                    let frame = match mascot {
                        Some(key) => mascots.get(key),
                        None => sprites.get(file).and_then(Option::as_ref).and_then(|sprite| sprite.frames.get(*index)),
                    };
                    if let Some(frame) = frame {
                        canvas.draw(frame, pose);
                    }
                }
                if paint(surface.window, &canvas, &mut surface.bitmap).is_ok() {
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

/// white text as a frame (drawn by Windows and turned into transparency)
fn text_frame(text: &str, pixels: i32, bold: bool) -> Option<Frame> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let memory = CreateCompatibleDC(None);
        let weight = if bold { FW_SEMIBOLD.0 } else { FW_NORMAL.0 } as i32;
        let font = CreateFontW(-pixels, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Segoe UI"));
        let old_font = SelectObject(memory, font.into());
        let mut size = SIZE::default();
        let measured = GetTextExtentPoint32W(memory, &wide, &mut size).as_bool();
        let drawn = (measured && (1..2000).contains(&size.cx) && (1..400).contains(&size.cy))
            .then(|| Bitmap::new(size.cx, size.cy).ok())
            .flatten()
            .map(|mut bitmap| {
                // the text goes into the bitmap of this frame
                let previous = SelectObject(bitmap.memory, font.into());
                SetBkMode(bitmap.memory, TRANSPARENT);
                SetTextColor(bitmap.memory, COLORREF(0x00FF_FFFF));
                let _ = TextOutW(bitmap.memory, 0, 0, &wide);
                let _ = GdiFlush();
                let length = (size.cx * size.cy * 4) as usize;
                // SAFETY (the section holds width by height pixels of four bytes)
                let painted = std::slice::from_raw_parts(bitmap.bits, length);
                let mut frame = Vec::with_capacity(length);
                for pixel in painted.chunks_exact(4) {
                    frame.extend_from_slice(&[pixel[1]; 4]);
                }
                SelectObject(bitmap.memory, previous);
                bitmap.size = (size.cx, size.cy);
                Frame { width: size.cx as u32, height: size.cy as u32, pixels: frame, delay_ms: 0 }
            });
        SelectObject(memory, old_font);
        let _ = DeleteObject(font.into());
        let _ = DeleteDC(memory);
        drawn
    }
}

/// the desktop picture of Atlas Files when it covers the screen (the widgets go right above it)
pub(crate) fn desktop_cover(dock: u32, screen: Rect) -> Option<HWND> {
    struct Wanted {
        dock: u32,
        screen: Rect,
        found: Option<HWND>,
    }
    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY (`data` is the struct passed below and lives for the whole enumeration)
        let wanted = unsafe { &mut *(data.0 as *mut Wanted) };
        let topmost = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0;
        let mut area = RECT::default();
        if !topmost && process_of(window) == wanted.dock && unsafe { IsWindowVisible(window) }.as_bool() && unsafe { GetWindowRect(window, &mut area) }.is_ok() {
            let area = rect(area);
            if area.width >= wanted.screen.width && area.height >= wanted.screen.height - 2 {
                wanted.found = Some(window);
                return false.into();
            }
        }
        true.into()
    }
    let mut wanted = Wanted { dock, screen, found: None };
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut wanted as *mut Wanted as isize)) };
    wanted.found
}

/// the text frames are white and this gives them another color
fn inked(mut frame: Frame, ink: u32) -> Frame {
    let channels = [ink & 255, (ink >> 8) & 255, (ink >> 16) & 255];
    for pixel in frame.pixels.chunks_exact_mut(4) {
        for (value, channel) in pixel.iter_mut().zip(channels) {
            *value = (u32::from(*value) * channel / 255) as u8;
        }
    }
    frame
}

/// the widgets panel with what is painted on it
#[derive(Default)]
struct Board {
    surface: Option<Surface>,
    /// what was painted last (lines and choices and screen)
    painted: Option<(Vec<widgets::Line>, widgets::Widgets, Rect, Option<Paint>)>,
    paint: Option<Paint>,
    read: Option<Instant>,
    processor: Option<(u64, u64)>,
    readings: widgets::Readings,
}

impl Board {
    /// reads the clock and the load every two seconds
    fn refresh(&mut self) {
        if self.read.is_some_and(|at| at.elapsed() < Duration::from_secs(2)) {
            return;
        }
        self.read = Some(Instant::now());
        self.paint = atlas_runtime::theme::load().and_then(|theme| theme.paint());
        let now = unsafe { GetLocalTime() };
        let readings = &mut self.readings;
        (readings.hour, readings.minute, readings.day, readings.month, readings.weekday) = (now.wHour, now.wMinute, now.wDay, now.wMonth, now.wDayOfWeek);
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_ok() {
            let ticks = |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
            // the kernel time includes the idle time
            let (rest, all) = (ticks(idle), ticks(kernel) + ticks(user));
            if let Some((old_rest, old_all)) = self.processor.replace((rest, all)) {
                let (rest, all) = (rest.saturating_sub(old_rest), all.saturating_sub(old_all));
                readings.processor = (all > 0).then(|| (100 * all.saturating_sub(rest) / all) as u32);
            }
        }
        let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if unsafe { GlobalMemoryStatusEx(&mut memory) }.is_ok() {
            readings.memory = memory.dwMemoryLoad.min(100);
        }
        let mut power = SYSTEM_POWER_STATUS::default();
        readings.battery = (unsafe { GetSystemPowerStatus(&mut power) }.is_ok() && power.BatteryFlag & 128 == 0 && power.BatteryLifePercent <= 100)
            .then(|| u32::from(power.BatteryLifePercent));
    }

    fn draw(&mut self, dock: u32, setup: &widgets::Widgets) {
        if !setup.any() {
            *self = Board::default();
            return;
        }
        self.refresh();
        let monitor = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            return;
        }
        if self.surface.is_none() {
            self.surface = create(false).map(|window| Surface { window, bitmap: None, painted: None });
        }
        let Some(surface) = self.surface.as_mut() else { return };
        let scale = (unsafe { GetDpiForWindow(surface.window) }.max(96)) as f32 / 96.0;
        let lines = widgets::lines(setup, &self.readings);
        let colors = self.paint;
        let key = Some((lines.clone(), *setup, rect(info.rcWork), colors));
        // the text is drawn again only when something changes
        if self.painted != key {
        let ink = colors.map_or(0xFF_FFFF, |colors| colors.ink);
        let frames: Vec<Frame> = lines.iter().filter_map(|line| text_frame(&line.text, (line.size as f32 * scale) as i32, line.bold)).map(|frame| inked(frame, ink)).collect();
        let pad = (18.0 * scale) as i32;
        let gap = (4.0 * scale) as i32;
        let width = frames.iter().map(|frame| frame.width as i32).max().unwrap_or(1) + pad * 2;
        let height = frames.iter().map(|frame| frame.height as i32 + gap).sum::<i32>() - gap + pad * 2;
        let area = widgets::place(setup, rect(info.rcWork), (width, height), scale);
            let Some(mut canvas) = Canvas::new(area) else { return };
            canvas.stamp(&widgets::panel(width, height, 16.0 * scale, setup.opacity, colors), area.x, area.y, 1.0);
            let mut top = area.y + pad;
            for frame in &frames {
                canvas.stamp(frame, area.x + pad, top, 1.0);
                top += frame.height as i32 + gap;
            }
            if paint(surface.window, &canvas, &mut surface.bitmap).is_ok() {
                let _ = unsafe { ShowWindow(surface.window, SW_SHOWNOACTIVATE) };
                self.painted = key;
            }
        }
        // over the desktop picture and under every program
        let after = match desktop_cover(dock, rect(info.rcMonitor)) {
            Some(cover) => match unsafe { GetWindow(cover, GW_HWNDPREV) }.ok().filter(|above| !above.is_invalid()) {
                Some(above) if above == surface.window => return,
                Some(above) => above,
                None => HWND_TOP,
            },
            None => HWND_BOTTOM,
        };
        let _ = unsafe { SetWindowPos(surface.window, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }
}

/// zone shortcuts are 1 to 9 and profile shortcuts start here
const PROFILE_KEYS: i32 = 100;
const VK_F1_CODE: u32 = 0x70;

/// the shortcuts registered right now (released when dropped)
#[derive(Default)]
struct Keys {
    held: Vec<i32>,
    wanted: Vec<i32>,
}

impl Keys {
    fn hold(&mut self, zones_active: bool, profiles_active: bool, decor: &Decor) {
        let mut wanted = Vec::new();
        if zones_active && decor.zones.enabled {
            wanted.extend(1..=decor.zones.layout.parts().len() as i32);
        }
        // profiles also work in game mode (chosen by hand) so there is a way out of it
        if profiles_active {
            wanted.extend((0..profiles::NAMES.len()).filter(|&slot| profiles::exists(slot)).map(|slot| PROFILE_KEYS + slot as i32));
        }
        if wanted == self.wanted {
            return;
        }
        self.release();
        let modifiers = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT;
        for &id in &wanted {
            let key = if id >= PROFILE_KEYS { VK_F1_CODE + (id - PROFILE_KEYS) as u32 } else { u32::from(b'0') + id as u32 };
            // another program may own it and then that one stays without shortcut
            if unsafe { RegisterHotKey(None, id, modifiers, key) }.is_ok() {
                self.held.push(id);
            }
        }
        self.wanted = wanted;
    }

    fn release(&mut self) {
        for id in self.held.drain(..) {
            let _ = unsafe { UnregisterHotKey(None, id) };
        }
        self.wanted.clear();
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        self.release();
    }
}

fn shortcut(id: i32, dock: u32, decor: &Decor) {
    if id >= PROFILE_KEYS {
        let _ = profiles::apply((id - PROFILE_KEYS) as usize);
    } else {
        send_to_zone((id - 1).max(0) as usize, dock, decor);
    }
}

/// moves the window in front to a zone of its screen (windows of administrators do not move)
fn send_to_zone(index: usize, dock: u32, decor: &Decor) {
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() || process_of(window) == dock || matches!(class_of(window).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
        return;
    }
    if unsafe { IsZoomed(window) }.as_bool() {
        let _ = unsafe { ShowWindow(window, SW_RESTORE) };
    }
    let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return;
    }
    let scale = (unsafe { GetDpiForWindow(window) }.max(96)) as f32 / 96.0;
    let gap = (decor.zones.gap as f32 * scale).round() as u32;
    let Some(zone) = zones::rects(decor.zones.layout, rect(info.rcWork), gap).get(index).copied() else { return };
    let mut outer = RECT::default();
    if unsafe { GetWindowRect(window, &mut outer) }.is_err() {
        return;
    }
    let mut seen = RECT::default();
    let measured = unsafe { DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut seen).cast(), size_of::<RECT>() as u32) };
    let seen = if measured.is_ok() { rect(seen) } else { rect(outer) };
    let target = zones::with_border(zone, rect(outer), seen);
    let _ = unsafe { SetWindowPos(window, None, target.x, target.y, target.width, target.height, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
}

/// seconds since the last key or mouse move of the person
fn idle_seconds() -> u64 {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if !unsafe { GetLastInputInfo(&mut last) }.as_bool() {
        return 0;
    }
    u64::from(unsafe { GetTickCount() }.wrapping_sub(last.dwTime)) / 1000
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
    let mut keys = Keys::default();
    let mut board = Board::default();
    // waits on the Dock itself (it ends this) and on messages (a shortcut answers at once)
    while unsafe { MsgWaitForMultipleObjects(Some(&[parent]), false, wait, QS_ALLINPUT) } != WAIT_OBJECT_0 {
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            if message.message == WM_HOTKEY {
                shortcut(message.wParam.0 as i32, dock, &loaded.decor);
                looked = None;
                continue;
            }
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        if looked.is_none_or(|at| at.elapsed() >= Duration::from_millis(120)) {
            looked = Some(Instant::now());
            loaded.refresh();
        }
        // nothing to do means no reason to stay (the Dock starts another when there is)
        if !super::wanted(&loaded.decor) {
            break;
        }
        let mut pointer = POINT::default();
        let _ = unsafe { GetCursorPos(&mut pointer) };
        let now = Moment { elapsed: started.elapsed().as_millis() as u64, frozen: saving_power(), idle: idle_seconds(), pointer };
        // game mode by hand or a full screen program releases the shortcuts and clears the screen
        let resting = resting();
        let away = loaded.decor.game || resting;
        keys.hold(!away, !resting, &loaded.decor);
        if away {
            board = Board::default();
        } else {
            board.draw(dock, &loaded.decor.widgets);
        }
        wait = if away || !super::decorated(&loaded.decor) {
            surfaces.clear();
            if away { 1000 } else { 400 }
        } else if draw(dock, &mut loaded, &mut surfaces, now) {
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

    #[test]
    fn atlas_decor_writes_text_for_the_widgets() {
        let frame = text_frame("12:05", 40, true).expect("text drawn by Windows");
        assert!(frame.width > 40 && frame.height > 30);
        assert!(frame.pixels.chunks_exact(4).any(|p| p[3] > 200));
        assert!(frame.pixels.chunks_exact(4).any(|p| p[3] == 0));
    }

    /// the window is painted without ever being shown
    #[test]
    fn atlas_decor_can_paint_a_window() {
        let window = create(true).expect("a layered window");
        let mut canvas = Canvas::new(Rect { x: 10, y: 10, width: 16, height: 8 }).unwrap();
        canvas.pixels.fill(128);
        let mut kept = None;
        paint(window, &canvas, &mut kept).expect("painted");
        // the same bitmap serves the next frame
        paint(window, &canvas, &mut kept).expect("painted again");
        assert!(!unsafe { IsWindowVisible(window) }.as_bool());
        let _ = unsafe { DestroyWindow(window) };
    }
}
