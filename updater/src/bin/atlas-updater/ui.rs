//! the questions and notices and the progress window

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use windows_sys::Win32::Foundation::{HWND, LPARAM, S_OK, WPARAM};
use windows_sys::Win32::UI::Controls::{
    TASKDIALOGCONFIG, TDF_CALLBACK_TIMER, TDF_SHOW_PROGRESS_BAR, TDM_CLICK_BUTTON, TDM_ENABLE_BUTTON,
    TDM_SET_PROGRESS_BAR_POS, TDN_CREATED, TDN_TIMER, TaskDialogIndirect,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDOK, IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_SETFOREGROUND, MB_YESNO, MessageBoxW, SendMessageW,
};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn message(text: &str, style: u32) -> i32 {
    let text = wide(text);
    let title = wide("Atlas");
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), style | MB_SETFOREGROUND) }
}

pub fn notify(text: &str) {
    message(text, MB_OK | MB_ICONINFORMATION);
}

pub fn ask(text: &str) -> bool {
    message(text, MB_YESNO | MB_ICONQUESTION) == IDYES
}

#[derive(Default)]
struct State {
    percent: AtomicU32,
    done: AtomicBool,
}

/// a window with a bar on a thread of its own (closed when dropped)
pub struct Progress {
    state: Arc<State>,
    thread: Option<std::thread::JoinHandle<()>>,
}

unsafe extern "system" fn callback(window: HWND, event: u32, _: WPARAM, _: LPARAM, data: isize) -> i32 {
    // SAFETY (`data` is the state the dialog thread keeps alive while the dialog exists)
    let state = unsafe { &*(data as *const State) };
    unsafe {
        if event == TDN_CREATED as u32 {
            SendMessageW(window, TDM_ENABLE_BUTTON as u32, IDOK as WPARAM, 0);
        } else if event == TDN_TIMER as u32 {
            SendMessageW(window, TDM_SET_PROGRESS_BAR_POS as u32, state.percent.load(Ordering::Relaxed) as WPARAM, 0);
            if state.done.load(Ordering::Relaxed) {
                SendMessageW(window, TDM_ENABLE_BUTTON as u32, IDOK as WPARAM, 1);
                SendMessageW(window, TDM_CLICK_BUTTON as u32, IDOK as WPARAM, 0);
            }
        }
    }
    S_OK
}

impl Progress {
    pub fn show(text: &str) -> Progress {
        let state = Arc::new(State::default());
        let shared = state.clone();
        let text = wide(text);
        let thread = std::thread::spawn(move || {
            let title = wide("Actualizaciones de Atlas");
            // SAFETY (an all zero config is valid and every pointer set below outlives the call)
            let mut config: TASKDIALOGCONFIG = unsafe { std::mem::zeroed() };
            config.cbSize = size_of::<TASKDIALOGCONFIG>() as u32;
            config.dwFlags = TDF_SHOW_PROGRESS_BAR | TDF_CALLBACK_TIMER;
            config.pszWindowTitle = title.as_ptr();
            config.pszContent = text.as_ptr();
            config.pfCallback = Some(callback);
            config.lpCallbackData = Arc::as_ptr(&shared) as isize;
            config.cxWidth = 260;
            unsafe {
                TaskDialogIndirect(&config, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            }
        });
        Progress { state, thread: Some(thread) }
    }

    pub fn set(&self, percent: u32) {
        self.state.percent.store(percent.min(100), Ordering::Relaxed);
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        self.state.done.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
