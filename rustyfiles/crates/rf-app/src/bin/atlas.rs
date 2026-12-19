#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use atlas_runtime::{FILES_PRODUCT, Module, PRODUCT, SYSTEM_PRODUCT};
use std::sync::Arc;
use std::mem::size_of;
use gpui_kit::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct IntegrationState {
    files_default: bool,
    files_startup: bool,
    task_manager_default: bool,
    system_service: bool,
}

#[cfg(windows)]
fn integration_state() -> IntegrationState {
    use windows_registry::LOCAL_MACHINE;
    let taskmgr = LOCAL_MACHINE.open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe")
        .and_then(|key| key.get_string("Debugger")).unwrap_or_default();
    let expected = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles"))
        .map(std::path::PathBuf::from)
        .map(|path| path.join("Atlas System Privileged").join("argus-taskmgr-launcher.exe"));
    IntegrationState {
        files_default: rf_win::default_fm::is_enabled(rf_win::default_fm::CLASSES),
        files_startup: rf_win::dialogs::starts_with_windows(),
        task_manager_default: expected.is_some_and(|path| taskmgr.eq_ignore_ascii_case(&format!("\"{}\" --task-manager", path.display()))),
        system_service: LOCAL_MACHINE.open(r"SYSTEM\CurrentControlSet\Services\AtlasSystemPrivileged").is_ok(),
    }
}

struct AtlasHome {
    status: String,
    launching: bool,
    cpu: Option<f32>,
    memory: Option<f32>,
    version: String,
    logo: Option<Arc<RenderImage>>,
    integration: IntegrationState,
}

impl AtlasHome {
    fn new(cx: &mut Context<Self>) -> Self {
        #[cfg(windows)]
        {
            use futures::StreamExt;
            let (mut tx, mut rx) = futures::channel::mpsc::channel(1);
            std::thread::spawn(move || {
                let mut previous = system_times();
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    let current = system_times();
                    let cpu = previous.zip(current).and_then(|(a, b)| cpu_usage(a, b));
                    previous = current;
                    if tx.try_send((cpu, memory_usage(), integration_state())).is_err_and(|e| e.is_disconnected()) { break; }
                }
            });
            cx.spawn(async move |this, cx| {
                while let Some((cpu, memory, integration)) = rx.next().await {
                    if this.update(cx, |view, cx| {
                        if view.cpu != cpu || view.memory != memory || view.integration != integration {
                            view.cpu = cpu;
                            view.memory = memory;
                            view.integration = integration;
                            cx.notify();
                        }
                    }).is_err() { break; }
                }
            }).detach();
        }
        let version = std::env::current_exe().ok()
            .and_then(|exe| exe.parent().map(|directory| directory.join("atlas-version.txt")))
            .and_then(|path| std::fs::read_to_string(path).ok())
            .map(|version| version.trim().to_owned())
            .unwrap_or_else(|| "Portátil".into());
        let logo = image::load_from_memory(include_bytes!("../../../../../branding/atlas-logo.png")).ok()
            .map(|image| {
                let mut pixels = image.resize_exact(96, 96, image::imageops::FilterType::Lanczos3).into_rgba8();
                for pixel in pixels.pixels_mut() { pixel.0.swap(0, 2); }
                Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
            });
        #[cfg(windows)]
        let memory = memory_usage();
        #[cfg(not(windows))]
        let memory = None;
        #[cfg(windows)]
        let integration = integration_state();
        #[cfg(not(windows))]
        let integration = IntegrationState::default();
        Self { status: "Listo".into(), launching: false, cpu: None, memory, version, logo, integration }
    }

    fn open(&mut self, module: Module, cx: &mut Context<Self>) {
        if self.launching { return; }
        self.launching = true;
        self.status = "Abriendo módulo…".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { atlas_runtime::launch(module).map(|_| ()) }).await;
            let _ = this.update(cx, |view, cx| {
                view.launching = false;
                view.status = match result {
                    Ok(()) => "Módulo iniciado".into(),
                    Err(error) => format!("No se pudo abrir el módulo. {error}"),
                };
                cx.notify();
            });
        }).detach();
    }
}

impl Render for AtlasHome {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let surface = rgb(0x202020);
        let text = rgb(0xf4f4f4);
        let muted = rgb(0xb9b9b9);
        let line = rgb(0x414141);
        let metric = |label: &'static str, value: Option<f32>| {
            div().flex().flex_col().gap_2().flex_1().min_w_0()
                .child(div().text_sm().text_color(muted).child(label))
                .child(div().text_size(px(30.)).font_weight(FontWeight::SEMIBOLD)
                    .child(value.map_or_else(|| "—".into(), |v| format!("{v:.0}%"))))
                .child(div().h(px(6.)).rounded_full().bg(line).child(
                    div().h_full().rounded_full().bg(text).w(relative(value.unwrap_or(0.) / 100.))))
        };
        let module = |id: &'static str, title: &'static str, description: &'static str, integration: String, target: Module, cx: &mut Context<Self>| {
            div().id(id).flex().flex_col().flex_1().min_w_0().gap_3().p_5().rounded(px(12.))
                .bg(surface).border_1().border_color(line).hover(|s| s.border_color(text))
                .cursor_pointer().role(Role::Button).aria_label(title).tab_index(0)
                .child(div().text_size(px(25.)).font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().text_sm().text_color(muted).child(description))
                .child(div().text_xs().text_color(muted).child(integration))
                .child(div().mt_auto().pt_3().text_sm().font_weight(FontWeight::SEMIBOLD).child("Abrir módulo"))
                .on_click(cx.listener(move |view, _, _, cx| view.open(target, cx)))
        };
        let shortcut = |id: &'static str, title: &'static str, target: Module, cx: &mut Context<Self>| {
            div().id(id).role(Role::Button).aria_label(title).px_3().py_2().rounded(px(6.))
                .border_1().border_color(line).text_sm().cursor_pointer().tab_index(0)
                .hover(|s| s.bg(surface)).child(title)
                .on_click(cx.listener(move |view, _, _, cx| view.open(target, cx)))
        };
        let mut header = div().flex().items_center().gap_3();
        if let Some(logo) = &self.logo {
            header = header.child(img(logo.clone()).size(px(56.)).flex_shrink_0());
        }
        div().size_full().flex().flex_col().bg(rgb(0x111111)).text_color(text).p_8().gap_5()
            .child(div().flex().items_center().justify_between()
                .child(header.child(div().text_size(px(34.)).font_weight(FontWeight::BOLD).child(PRODUCT)))
                .child(div().text_sm().text_color(muted).child(format!("Versión {}", self.version))))
            .child(div().flex().flex_col().gap_2()
                .child(div().text_size(px(23.)).font_weight(FontWeight::SEMIBOLD).child("Estado del equipo"))
                .child(div().flex().gap_6().p_5().rounded(px(10.)).border_1().border_color(line)
                    .child(metric("Procesador", self.cpu)).child(metric("Memoria", self.memory))))
            .child(div().flex().gap_4()
                .child(module("files", FILES_PRODUCT, "Explorador, búsqueda, Dock y vista previa de archivos.", format!("{} / {}", if self.integration.files_default { "Explorador principal" } else { "Explorador opcional" }, if self.integration.files_startup { "Inicio activado" } else { "Inicio manual" }), Module::Files, cx))
                .child(module("system", SYSTEM_PRODUCT, "Procesos, rendimiento, servicios, sensores y red.", format!("{} / {}", if self.integration.task_manager_default { "Administrador principal" } else { "Administrador opcional" }, if self.integration.system_service { "Servicio configurado" } else { "Servicio sin configurar" }), Module::System, cx)))
            .child(div().flex().flex_col().gap_2().border_t_1().border_color(line).pt_4()
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Configuración y permisos"))
                .child(div().text_sm().text_color(muted).child("Gestiona las funciones administrativas y la integración con Windows."))
                .child(div().flex().gap_2()
                    .child(shortcut("files-permissions", "Atlas Files", Module::FilesPermissions, cx))
                    .child(shortcut("system-permissions", "Atlas Task Manager", Module::SystemPermissions, cx))
                    .child(shortcut("dock-settings", "Dock y escritorio", Module::DockSettings, cx))
                    .child(div().id("default-applications").role(Role::Button).aria_label("Aplicaciones predeterminadas")
                        .px_3().py_2().rounded(px(6.)).border_1().border_color(line).text_sm().cursor_pointer().tab_index(0)
                        .hover(|s| s.bg(surface)).child("Predeterminadas")
                        .on_click(cx.listener(|view, _, _, cx| {
                            #[cfg(windows)]
                            {
                                view.status = match open_default_applications() {
                                    Ok(()) => "Configuración de aplicaciones abierta".into(),
                                    Err(error) => format!("No se pudo abrir la configuración. {error}"),
                                };
                                cx.notify();
                            }
                        })))))
            .child(div().mt_auto().flex().items_center().justify_between().border_t_1().border_color(line).pt_3()
                .child(div().text_sm().text_color(muted).child(self.status.clone()))
                .child(div().id("check-updates").role(Role::Button).aria_label("Buscar actualizaciones")
                    .tab_index(0).cursor_pointer().text_sm().px_3().py_2().rounded(px(6.))
                    .hover(|s| s.bg(surface)).child("Buscar actualizaciones")
                    .on_click(|_, _, _| {
                        #[cfg(windows)]
                        start_update_monitor(false);
                    })))
    }
}

#[cfg(windows)]
fn system_times() -> Option<[u64; 3]> {
    use windows::Win32::{Foundation::FILETIME, System::Threading::GetSystemTimes};
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()?; }
    let ticks = |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    Some([ticks(idle), ticks(kernel), ticks(user)])
}

#[cfg(windows)]
fn cpu_usage(previous: [u64; 3], current: [u64; 3]) -> Option<f32> {
    let idle = current[0].checked_sub(previous[0])?;
    let total = current[1].checked_sub(previous[1])?.checked_add(current[2].checked_sub(previous[2])?)?;
    (total > 0).then(|| ((1.0 - idle as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32)
}

#[cfg(windows)]
fn memory_usage() -> Option<f32> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut memory).ok()?; }
    Some(memory.dwMemoryLoad.min(100) as f32)
}

#[cfg(windows)]
fn open_default_applications() -> std::io::Result<()> {
    use std::{os::windows::process::CommandExt, path::PathBuf, process::Command};
    let exe = std::env::current_exe()?;
    let directory = exe.parent().ok_or_else(|| std::io::Error::other("Atlas directory unavailable"))?;
    let script = directory.join("atlas-integrations.ps1");
    if !directory.join("atlas-version.txt").is_file() || !script.is_file() {
        return Err(std::io::Error::other("Esta configuración requiere Atlas instalado"));
    }
    let windows = std::env::var_os("SystemRoot").map(PathBuf::from)
        .ok_or_else(|| std::io::Error::other("Windows directory unavailable"))?;
    Command::new(windows.join("System32/WindowsPowerShell/v1.0/powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "RemoteSigned", "-File"])
        .arg(script).creation_flags(0x08000000).spawn()?;
    Ok(())
}
#[cfg(windows)]
fn start_update_monitor(automatic: bool) {
    use std::{os::windows::process::CommandExt, path::PathBuf, process::Command};
    let Ok(executable) = std::env::current_exe() else { return };
    let Some(directory) = executable.parent() else { return };
    let script = directory.join("atlas-check-updates.ps1");
    if !directory.join("atlas-version.txt").is_file() || !script.is_file() { return; }
    let Some(windows) = std::env::var_os("SystemRoot").map(PathBuf::from) else { return };
    let powershell = windows.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut command = Command::new(powershell);
    command.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "RemoteSigned", "-File"])
        .arg(script).args(["-LauncherPid", &std::process::id().to_string()]);
    if automatic { command.args(["-Automatic", "-SingleCheck"]); }
    let _ = command.creation_flags(0x08000000).spawn();
}
fn main() {
    #[cfg(windows)]
    if let Err(error) = atlas_runtime::require_standard_token() {
        rf_win::single_instance::notice(PRODUCT, &format!("Abre Atlas con permisos normales de usuario. {error}"));
        return;
    }
    #[cfg(windows)]
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(3));
        loop {
            start_update_monitor(true);
            std::thread::sleep(std::time::Duration::from_secs(1800));
        }
    });
    #[cfg(windows)]
    rf_win::window::set_app_id(atlas_runtime::CENTER_APP_ID);
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(|cx| {
        gpui_kit::init(cx);
        let bounds = WindowBounds::centered(None, size(px(900.), px(700.)), cx);
        let options = WindowOptions {
            window_bounds: Some(bounds),
            window_min_size: Some(size(px(780.), px(665.))),
            titlebar: Some(TitlebarOptions { title: Some(PRODUCT.into()), ..Default::default() }),
            app_id: Some(atlas_runtime::CENTER_APP_ID.into()),
            ..Default::default()
        };
        if cx.open_window_sync(options, |_, cx| cx.new(AtlasHome::new)).is_err() {
            cx.quit();
        }
    });
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AssetSource, assets::AllAssets};
    use std::borrow::Cow;

    #[cfg(windows)]
    #[test]
    fn lightweight_cpu_sample_handles_idle_and_invalid_intervals() {
        assert_eq!(super::cpu_usage([0, 0, 0], [50, 70, 30]), Some(50.0));
        assert_eq!(super::cpu_usage([10, 10, 10], [10, 10, 10]), None);
        assert_eq!(super::cpu_usage([10, 20, 10], [9, 30, 20]), None);
    }

    #[test]
    fn desktop_icons_are_embedded_in_portable_debug_builds() {
        for path in ["icons/folder.svg", "icons/search.svg", "icons/settings.svg", "icons/arrow-left.svg", "icons/trash.svg", "icons/recycle.svg"] {
            let data = AllAssets.load(path).expect("icon exists").expect("icon data");
            assert!(matches!(data, Cow::Borrowed(_)), "{path} depends on an external file");
            assert!(!data.is_empty(), "{path} is empty");
        }
    }
}
