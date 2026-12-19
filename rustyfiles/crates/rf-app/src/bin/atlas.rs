#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use atlas_runtime::{Module, PRODUCT};
use gpui_kit::*;

struct AtlasHome {
    status: String,
    launching: bool,
    cpu: Option<f32>,
    memory: Option<f32>,
    version: String,
}

impl AtlasHome {
    fn new(cx: &mut Context<Self>) -> Self {
        #[cfg(windows)]
        {
            use argus_core::{SystemSource, collector::WinSystemSource};
            use futures::StreamExt;
            let (mut tx, mut rx) = futures::channel::mpsc::channel(1);
            std::thread::spawn(move || {
                let mut source = WinSystemSource::new();
                let _ = source.sample();
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    let sample = source.sample();
                    if tx.try_send(sample).is_err_and(|e| e.is_disconnected()) { break; }
                }
            });
            cx.spawn(async move |this, cx| {
                while let Some(sample) = rx.next().await {
                    if this.update(cx, |view, cx| {
                        view.cpu = sample.cpu.is_finite().then_some(sample.cpu.clamp(0., 100.));
                        view.memory = (sample.mem_total > 0).then(|| (sample.mem_used as f64 / sample.mem_total as f64 * 100.).clamp(0., 100.) as f32);
                        cx.notify();
                    }).is_err() { break; }
                }
            }).detach();
        }
        let version = std::env::current_exe().ok()
            .and_then(|exe| exe.parent().map(|directory| directory.join("atlas-version.txt")))
            .and_then(|path| std::fs::read_to_string(path).ok())
            .map(|version| version.trim().to_owned())
            .unwrap_or_else(|| "Portátil".into());
        Self { status: "Selecciona un módulo".into(), launching: false, cpu: None, memory: None, version }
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
        let surface = rgb(0x1b2735);
        let text = rgb(0xe9eff5);
        let muted = rgb(0xa6b7ca);
        let accent = rgb(0x7ac8c5);
        let metric = |label: &'static str, value: Option<f32>| {
            div().flex().flex_col().gap_1().flex_1().min_w_0()
                .child(div().text_sm().text_color(muted).child(label))
                .child(div().text_size(px(22.)).child(value.map_or_else(|| "—".into(), |v| format!("{v:.0}%"))))
                .child(div().h(px(4.)).rounded_full().bg(rgb(0x35485a)).child(
                    div().h_full().rounded_full().bg(accent).w(relative(value.unwrap_or(0.) / 100.))))
        };
        let module = |id: &'static str, title: &'static str, description: &'static str, target: Module, cx: &mut Context<Self>| {
            div().id(id).flex().flex_col().flex_1().min_w_0().gap_3().p_5().rounded(px(12.))
                .bg(surface).border_1().border_color(rgb(0x35485a)).hover(|s| s.border_color(accent))
                .cursor_pointer().role(Role::Button).aria_label(title)
                .child(div().text_size(px(25.)).text_color(text).child(title))
                .child(div().text_sm().text_color(muted).child(description))
                .child(div().mt_4().text_sm().text_color(accent).child("Abrir"))
                .on_click(cx.listener(move |view, _, _, cx| view.open(target, cx)))
        };
        let shortcut = |id: &'static str, title: &'static str, target: Module, cx: &mut Context<Self>| {
            div().id(id).role(Role::Button).aria_label(title).px_3().py_2().rounded(px(6.))
                .border_1().border_color(rgb(0x35485a)).text_sm().text_color(accent).cursor_pointer()
                .hover(|s| s.bg(surface)).child(title)
                .on_click(cx.listener(move |view, _, _, cx| view.open(target, cx)))
        };
        div().size_full().flex().flex_col().bg(rgb(0x111b28)).text_color(text).p_8().gap_6()
            .child(div().flex().items_center().justify_between()
                .child(div().text_size(px(36.)).child(PRODUCT))
                .child(div().text_sm().text_color(muted).child(format!("Versión {}", self.version))))
            .child(div().text_size(px(17.)).text_color(muted).child("Archivos, escritorio y administración del sistema en un solo lugar."))
            .child(div().flex().gap_6().child(metric("Procesador", self.cpu)).child(metric("Memoria", self.memory)))
            .child(div().flex().gap_4()
                .child(module("files", "Archivos y escritorio", "Explorador, búsqueda, Dock, conversión y vista previa de archivos.", Module::Files, cx))
                .child(module("system", "Sistema", "Procesos, rendimiento, servicios, sensores y red.", Module::System, cx)))
            .child(div().flex().flex_col().gap_2().border_t_1().border_color(rgb(0x35485a)).pt_4()
                .child(div().text_sm().child("Seguridad y permisos"))
                .child(div().text_sm().text_color(muted).child("Las acciones administrativas están sujetas a los permisos y confirmaciones de cada módulo."))
                .child(div().flex().gap_2()
                    .child(shortcut("files-permissions", "Permisos de archivos", Module::FilesPermissions, cx))
                    .child(shortcut("system-permissions", "Permisos del sistema", Module::SystemPermissions, cx))
                    .child(shortcut("dock-settings", "Configurar Dock", Module::DockSettings, cx))))
            .child(div().mt_auto().text_sm().text_color(accent).child(self.status.clone()))
    }
}

#[cfg(windows)]
fn start_update_monitor() {
    use std::{os::windows::process::CommandExt, path::PathBuf, process::Command};
    let Ok(executable) = std::env::current_exe() else { return };
    let Some(directory) = executable.parent() else { return };
    let script = directory.join("atlas-check-updates.ps1");
    if !directory.join("atlas-version.txt").is_file() || !script.is_file() { return; }
    let Some(windows) = std::env::var_os("SystemRoot").map(PathBuf::from) else { return };
    let powershell = windows.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let _ = Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "RemoteSigned", "-File"])
        .arg(script)
        .args(["-Automatic", "-LauncherPid", &std::process::id().to_string()])
        .creation_flags(0x08000000)
        .spawn();
}
fn main() {
    #[cfg(windows)]
    if let Err(error) = atlas_runtime::require_standard_token() {
        rf_win::single_instance::notice(PRODUCT, &format!("Abre Atlas con permisos normales de usuario. {error}"));
        return;
    }
    #[cfg(windows)]
    start_update_monitor();
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(|cx| {
        gpui_kit::init(cx);
        let bounds = WindowBounds::centered(None, size(px(820.), px(610.)), cx);
        let options = WindowOptions {
            window_bounds: Some(bounds),
            window_min_size: Some(size(px(700.), px(580.))),
            titlebar: Some(TitlebarOptions { title: Some(PRODUCT.into()), ..Default::default() }),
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

    #[test]
    fn desktop_icons_are_embedded_in_portable_debug_builds() {
        for path in ["icons/folder.svg", "icons/search.svg", "icons/settings.svg", "icons/arrow-left.svg", "icons/trash.svg", "icons/recycle.svg"] {
            let data = AllAssets.load(path).expect("icon exists").expect("icon data");
            assert!(matches!(data, Cow::Borrowed(_)), "{path} depends on an external file");
            assert!(!data.is_empty(), "{path} is empty");
        }
    }
}
