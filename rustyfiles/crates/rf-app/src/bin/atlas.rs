#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use atlas_runtime::{FILES_PRODUCT, Module, PRODUCT, SYSTEM_PRODUCT};
use std::sync::Arc;
use std::mem::size_of;
use gpui::*;
use rf_ui::FluentBuilder;
use rf_ui::input::InputState;
#[path = "atlas/appearance.rs"]
mod appearance;
#[path = "atlas/decor_page.rs"]
mod decor_page;
#[path = "atlas/slider.rs"]
mod slider;
#[path = "atlas/uninstall_page.rs"]
mod uninstall_page;
#[path = "atlas/windows_page.rs"]
mod windows_page;
#[cfg(windows)]
#[path = "atlas/clips_page.rs"]
mod clips_page;
#[path = "atlas/notes_page.rs"]
mod notes_page;
#[path = "atlas/welcome_page.rs"]
mod welcome_page;
#[path = "atlas/tools_page.rs"]
mod tools_page;
#[cfg(windows)]
#[path = "atlas/overlay.rs"]
mod overlay;
use appearance::{Colors, colors, icon, preview};
#[cfg(windows)]
#[path = "atlas/config_bundle.rs"]
mod config_bundle;

/// otro rustyfiles (el suelto de antes de Atlas) que se quedo con las carpetas
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum StrayFiles {
    #[default]
    None,
    /// su programa sigue en el disco
    Installed,
    /// ya no esta y las carpetas apuntan a la nada
    Gone,
}

#[cfg(windows)]
fn stray_files(classes_root: &str) -> StrayFiles {
    use rf_win::default_fm_undo::{atlas_command, program_of, verb_command};
    let Some(command) = verb_command(classes_root, r"Folder\shell\open") else { return StrayFiles::None };
    if atlas_command(classes_root, &command) { return StrayFiles::None; }
    match program_of(&command) {
        Some(program) if program.file_name().is_some_and(|name| name.eq_ignore_ascii_case("rustyfiles.exe")) => {
            if program.is_file() { StrayFiles::Installed } else { StrayFiles::Gone }
        }
        _ => StrayFiles::None,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct IntegrationState {
    stray_files: StrayFiles,
    files_default: bool,
    files_startup: bool,
    task_manager_default: bool,
    system_service: bool,
    pawnio: bool,
    files_helper: bool,
    can_recover: bool,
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
        stray_files: stray_files(rf_win::default_fm::CLASSES),
        files_default: rf_win::default_fm::is_enabled(rf_win::default_fm::CLASSES),
        files_startup: rf_win::dialogs::starts_with_windows(),
        task_manager_default: expected.is_some_and(|path| taskmgr.eq_ignore_ascii_case(&format!("\"{}\" --task-manager", path.display()))),
        system_service: LOCAL_MACHINE.open(r"SYSTEM\CurrentControlSet\Services\AtlasSystemPrivileged").is_ok(),
        pawnio: LOCAL_MACHINE.open(r"SYSTEM\CurrentControlSet\Services\PawnIO").is_ok(),
        files_helper: files_helper_registered(),
        can_recover: LOCAL_MACHINE.open(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Atlas").and_then(|key| key.get_string("PreviousInstallLocation")).is_ok_and(|path| !path.is_empty()),
    }
}

#[cfg(windows)]
fn files_helper_registered() -> bool {
    use std::{sync::{Mutex, OnceLock}, time::{Duration, Instant}};
    static CACHE: OnceLock<Mutex<(Instant, bool)>> = OnceLock::new();
    let now = Instant::now();
    let mut cached = CACHE.get_or_init(|| Mutex::new((now - Duration::from_secs(60), false))).lock().unwrap();
    if cached.0.elapsed() >= Duration::from_secs(60) {
        cached.1 = rf_elevate::win::user_sid().is_some_and(|sid| rf_elevate::win::task_exists(&sid));
        cached.0 = now;
    }
    cached.1
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Section { #[default] Home, Appearance, Decor, Windows, Clips, Notes, Tools, Uninstall, Files, System, Features, Integrations, Security, Updates, Diagnostics, WhatsNew }
impl Section {
    const ALL: [(Self, &'static str, &'static str); 16] = [
        (Self::Home, "Inicio", "heroicons/home.svg"), (Self::Appearance, "Apariencia", "heroicons/swatch.svg"),
        (Self::Decor, "Adornos", "heroicons/face-smile.svg"),
        (Self::Windows, "Ventanas", "heroicons/window.svg"),
        (Self::Clips, "Clips", "heroicons/video-camera.svg"),
        (Self::Notes, "Notas", "heroicons/pencil-square.svg"),
        (Self::Tools, "Herramientas", "heroicons/wrench.svg"),
        (Self::Uninstall, "Desinstalar", "heroicons/trash.svg"),
        (Self::Files, "Atlas Files", "heroicons/folder.svg"), (Self::System, "Task Manager", "heroicons/cpu-chip.svg"),
        (Self::Features, "Funciones", "heroicons/squares-2x2.svg"), (Self::Integrations, "Integraciones", "heroicons/link.svg"),
        (Self::Security, "Seguridad", "heroicons/shield-check.svg"), (Self::Updates, "Actualizaciones", "heroicons/arrow-path.svg"),
        (Self::Diagnostics, "Diagnóstico", "heroicons/wrench-screwdriver.svg"), (Self::WhatsNew, "Novedades", "heroicons/sparkles.svg"),
    ];
    fn title(self) -> &'static str { Self::ALL.iter().find(|(section, _, _)| *section == self).unwrap().1 }
}

struct AtlasHome {
    status: String,
    launching: bool,
    checking_updates: bool,
    transferring_config: bool,
    cpu: Option<f32>,
    memory: Option<f32>,
    storage: Option<f32>,
    modules: Vec<(String, String)>,
    version: String,
    logo: Option<Arc<RenderImage>>,
    integration: IntegrationState,
    section: Section,
    history: Vec<String>,
    features: toml::Table,
    backup: String,
    look: atlas_runtime::theme::Theme,
    look_generation: Arc<std::sync::atomic::AtomicU64>,
    hex_input: Entity<InputState>,
    decor: rf_app::atlas_decor::Decor,
    selected_item: Option<u32>,
    save_waiting: bool,
    /// sin valor mientras se leen
    programs: Option<Vec<rf_app::atlas_uninstall::Program>>,
    program_search: Entity<InputState>,
    removing: Option<String>,
    leftover: Option<(String, std::path::PathBuf)>,
    note_list: Vec<(u32, String)>,
    note: Option<u32>,
    note_text: Entity<InputState>,
    photo: Option<tools_page::Photo>,
    #[cfg(windows)]
    clips: clips_page::Clips,
    /// la primera pantalla de una instalacion nueva
    welcome: bool,
    sampling: Arc<std::sync::atomic::AtomicBool>,
}

impl AtlasHome {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sampling = Arc::new(std::sync::atomic::AtomicBool::new(true));
        #[cfg(windows)]
        {
            use futures::StreamExt;
            let (mut tx, mut rx) = futures::channel::mpsc::channel(1);
            let active = sampling.clone();
            std::thread::spawn(move || {
                let mut previous = system_times();
                let mut process_samples = std::collections::HashMap::new();
                let mut last_sample = std::time::Instant::now();
                loop {
                    let interval = if active.load(std::sync::atomic::Ordering::Relaxed) { 5 } else { 15 };
                    std::thread::sleep(std::time::Duration::from_secs(interval));
                    let current = system_times();
                    let cpu = previous.zip(current).and_then(|(a, b)| cpu_usage(a, b));
                    previous = current;
                    let elapsed = last_sample.elapsed().as_secs_f64();
                    last_sample = std::time::Instant::now();
                    let (storage, modules) = if active.load(std::sync::atomic::Ordering::Relaxed) { (system_storage(), module_resources(&mut process_samples, elapsed)) } else { process_samples.clear(); (None, Vec::new()) };
                    if tx.try_send((cpu, memory_usage(), integration_state(), storage, modules)).is_err_and(|e| e.is_disconnected()) { break; }
                }
            });
            cx.spawn(async move |this, cx| {
                while let Some((cpu, memory, integration, storage, modules)) = rx.next().await {
                    if this.update(cx, |view, cx| {
                        if view.cpu != cpu || view.memory != memory || view.integration != integration || view.storage != storage || view.modules != modules {
                            view.cpu = cpu;
                            view.memory = memory;
                            view.integration = integration;
                            view.storage = storage;
                            view.modules = modules;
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
        let fresh = first_install(&version);
        let section = if first_open_after_update(&version) { Section::WhatsNew } else { Section::Home };
        // la bienvenida sale solo en una instalacion nueva (antes de anotar la version vista)
        let welcome = fresh;
        // la lista se filtra mientras se escribe
        let program_search = cx.new(|cx| InputState::new(window, cx).placeholder("Buscar un programa"));
        cx.observe(&program_search, |_, _, cx| cx.notify()).detach();
        let note_text = cx.new(|cx| InputState::new(window, cx).auto_grow(14, 22));
        cx.subscribe(&note_text, |view, _, event: &rf_ui::input::InputEvent, cx| {
            if matches!(event, rf_ui::input::InputEvent::Change) {
                view.keep_note(cx);
            }
        })
        .detach();
        Self { status: "Listo".into(), launching: false, checking_updates: false, transferring_config: false, cpu: None, memory, storage: None, modules: Vec::new(), version, logo, integration, section, history: Vec::new(), features: toml::Table::new(), backup: String::new(), look: appearance::current(), look_generation: Arc::default(), hex_input: cx.new(|cx| InputState::new(window, cx).placeholder("#FF66AA")), decor: Default::default(), selected_item: None, save_waiting: false, programs: None, program_search, removing: None, leftover: None, note_list: Vec::new(), note: None, note_text, photo: None, #[cfg(windows)] clips: clips_page::Clips::new(cx), welcome, sampling }
    }

    fn load_history(&mut self, cx: &mut Context<Self>) {
        self.history = vec!["Consultando historial…".into()];
        let updates = self.section == Section::Updates;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let values = cx.background_executor().spawn(async move { if updates { read_update_history() } else { read_audit_history() } }).await;
            let _ = this.update(cx, |view, cx| { view.history = values; cx.notify(); });
        }).detach();
    }

    /// se usa (o se deja de usar) un complemento como programa por defecto
    fn toggle_default(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if self.transferring_config { return; }
        self.transferring_config = true;
        let on = !rf_app::atlas_defaults::is_default(id);
        self.status = "Aplicando…".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move {
                rf_app::atlas_defaults::set_default(id, on)?;
                // atlas files tambien lo toma como su terminal
                if on && id == rf_app::atlas_defaults::TERMINAL {
                    let mut settings = match rf_settings::Settings::load_followed() {
                        Some((settings, file)) => { rf_settings::Settings::follow_file(file); settings }
                        None => rf_settings::Settings::default(),
                    };
                    settings.terminal_path = id.into();
                    settings.terminal_profile.clear();
                    settings.save();
                }
                Ok::<(), String>(())
            }).await;
            let _ = this.update(cx, |view, cx| {
                view.transferring_config = false;
                view.status = match result {
                    Ok(()) if on => "Ahora se usa por defecto".into(),
                    Ok(()) => "Se volvió a lo de Windows".into(),
                    Err(error) => error,
                };
                cx.notify();
            });
        }).detach();
    }

    /// el aviso de que un rustyfiles suelto tiene las carpetas
    fn stray_files_card(&self, c: Colors, cx: &mut Context<Self>) -> Option<Div> {
        let (title, detail, action) = match self.integration.stray_files {
            StrayFiles::None => return None,
            StrayFiles::Installed => (
                "Hay otro RustyFiles instalado aparte",
                "Tiene tus carpetas, así que no abren Atlas Files. Desinstálalo primero y después elige Atlas como predeterminado.",
                "Desinstalarlo",
            ),
            StrayFiles::Gone => (
                "Tus carpetas apuntan a un RustyFiles que ya no está",
                "Vuelve a elegir Atlas como predeterminado para arreglarlo.",
                "Elegir predeterminados",
            ),
        };
        let button = div().id("stray-files-action").role(Role::Button).aria_label(action).tab_index(0).cursor_pointer()
            .flex_shrink_0().px_3().py(px(6.)).rounded(px(8.)).border_1().border_color(rgb(c.line)).text_sm()
            .hover(|s| s.border_color(rgb(c.accent))).focus_visible(|s| s.border_color(rgb(c.text)))
            .child(action)
            .on_click(cx.listener(|view, _, window, cx| {
                if view.integration.stray_files == StrayFiles::Installed {
                    // la lista de programas queda filtrada en el que sobra
                    view.program_search.update(cx, |search, cx| search.set_value("rustyfiles", window, cx));
                    view.open_section(Section::Uninstall, window, cx);
                } else {
                    #[cfg(windows)]
                    if let Err(error) = open_default_applications() { view.status = error.to_string(); }
                    cx.notify();
                }
            }));
        Some(div().flex().items_center().gap_3().p_4().rounded(px(12.)).bg(rgb(c.surface)).border_1().border_color(rgb(c.raw))
            .child(div().flex().flex_col().flex_1().min_w_0().gap_1()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().text_xs().text_color(rgb(c.muted)).child(detail)))
            .child(button))
    }

    fn open_section(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        self.section = section;
        if section == Section::Notes { self.load_notes(window, cx); }
        if section == Section::Appearance { self.look = appearance::current(); }
        if section == Section::Uninstall { self.load_programs(cx); }
        #[cfg(windows)]
        if section == Section::Clips { self.follow_clips(cx); }
        if section == Section::Windows { self.decor = rf_app::atlas_decor::load(); self.look = appearance::current(); }
        if section == Section::Decor {
            self.decor = rf_app::atlas_decor::load();
            self.selected_item = self.decor.items.last().map(|item| item.id);
        }
        if matches!(section, Section::Security | Section::Updates) { self.load_history(cx); }
        // se leen al entrar (atlas files es quien los cambia)
        if section == Section::Features { self.features = files_settings(); }
        #[cfg(windows)]
        if section == Section::Diagnostics { self.backup = config_bundle::last_automatic(); }
        cx.notify();
    }

    #[cfg(windows)]
    fn run_backup(&mut self, action: Backup, cx: &mut Context<Self>) {
        if self.transferring_config { return; }
        self.transferring_config = true;
        self.status = "Preparando la copia de ajustes".into();
        cx.notify();
        let (tx, rx) = futures::channel::oneshot::channel();
        rf_win::sta::run(move |owner| {
            use rf_win::dialogs::{pick, Pick};
            let result = match action {
                Backup::Now => config_bundle::automatic(true).map(|_| "Copia de ajustes guardada."),
                Backup::Open => config_bundle::open_folder().map(|()| "Carpeta de copias abierta."),
                Backup::Change => match pick(owner, "Carpeta para las copias de ajustes", Pick::Folder) {
                    Some(folder) => config_bundle::set_folder(&folder).map(|()| "Carpeta de copias cambiada."),
                    None => Ok("Operación cancelada."),
                },
            };
            let _ = tx.send(result.map(str::to_owned).unwrap_or_else(|e| e.to_string()));
        });
        cx.spawn(async move |this, cx| {
            let status = rx.await.unwrap_or_else(|_| "No se pudo completar la copia.".into());
            let _ = this.update(cx, |view, cx| {
                view.transferring_config = false;
                view.status = status;
                view.backup = config_bundle::last_automatic();
                cx.notify();
            });
        }).detach();
    }

    #[cfg(windows)]
    fn check_updates(&mut self, cx: &mut Context<Self>) {
        if self.checking_updates { return; }
        self.checking_updates = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move {
                start_update_monitor().and_then(|mut child| child.wait())
            }).await;
            let _ = this.update(cx, |view, cx| {
                view.checking_updates = false;
                if let Err(error) = result {
                    view.status = format!("No se pudo buscar actualizaciones. {error}");
                }
                if view.section == Section::Updates { view.load_history(cx); }
                cx.notify();
            });
        }).detach();
    }

    #[cfg(windows)]
    fn transfer_config(&mut self, importing: bool, cx: &mut Context<Self>) {
        if self.transferring_config { return; }
        self.transferring_config = true;
        self.status = if importing { "Selecciona una copia de configuración".into() } else { "Selecciona el destino de la copia".into() };
        cx.notify();
        let (tx, rx) = futures::channel::oneshot::channel();
        rf_win::sta::run(move |owner| {
            use rf_win::dialogs::{pick, Pick};
            use windows::{core::w, Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_YESNO, MB_ICONQUESTION, MB_DEFBUTTON2, IDYES}};
            let filters = [("Configuración Atlas", "*.json")];
            let kind = if importing { Pick::File { filters: &filters } } else { Pick::Save { filters: &filters, default_name: "Atlas-configuracion.json" } };
            let path = pick(owner, if importing { "Importar configuración de Atlas" } else { "Exportar configuración de Atlas" }, kind);
            let path = path.filter(|_| !importing || unsafe { MessageBoxW(Some(owner), w!("Se restaurarán únicamente preferencias portátiles de ambos módulos. Cierra Files, Dock, DirectLook y Task Manager antes de continuar. ¿Importar?"), w!("Atlas"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) } == IDYES);
            let _ = tx.send(path);
        });
        cx.spawn(async move |this, cx| {
            let result = if let Ok(Some(path)) = rx.await {
                Some(cx.background_executor().spawn(async move { if importing { config_bundle::import(&path) } else { config_bundle::export(&path) } }).await)
            } else { None };
            let _ = this.update(cx, |view, cx| {
                view.transferring_config = false;
                view.status = match result {
                    Some(Ok(())) if importing => "Configuración importada. Abre los módulos para aplicar los cambios.".into(),
                    Some(Ok(())) => "Copia de configuración exportada.".into(),
                    Some(Err(e)) => e.to_string(),
                    None => "Operación cancelada.".into(),
                };
                cx.notify();
            });
        }).detach();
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
        self.sampling.store(matches!(self.section, Section::Home | Section::Diagnostics), std::sync::atomic::Ordering::Relaxed);
        #[cfg(windows)]
        let (system_dark, system_accent) = (rf_win::accent::system_is_dark(), rf_win::accent::color());
        #[cfg(not(windows))]
        let (system_dark, system_accent) = (true, 0x0078D4);
        let c: Colors = colors(&self.look, system_dark, system_accent);
        appearance::widgets(&c, cx);
        let surface = rgb(c.surface);
        let muted = rgb(c.muted);
        let line = rgb(c.line);
        let accent = rgb(c.accent);
        let yes = |value| if value { "Configurado" } else { "Sin configurar" };
        let metric = |label: &'static str, value: Option<f32>| div().flex().flex_col().gap_2().flex_1().min_w_0().p_4().bg(surface).rounded(px(12.))
            .child(div().text_sm().text_color(muted).child(label))
            .child(div().text_size(px(30.)).font_weight(FontWeight::SEMIBOLD).child(value.map_or_else(|| "—".into(), |v| format!("{v:.0}%"))))
            .child(div().h(px(5.)).rounded_full().bg(line).child(div().h_full().rounded_full().bg(rgb(c.raw)).w(relative(value.unwrap_or(0.) / 100.))));
        let button = |id: &'static str, title: &'static str, target: Module, cx: &mut Context<Self>| div().id(id).role(Role::Button).aria_label(title).tab_index(0).cursor_pointer().px_3().py_2().rounded(px(8.))
            .bg(surface).border_1().border_color(line).hover(|s| s.border_color(accent)).focus_visible(|s| s.border_color(accent)).text_sm().child(title)
            .on_click(cx.listener(move |view, _, _, cx| view.open(target, cx)));
        let row = |label: &'static str, value: String| div().flex().items_center().justify_between().gap_4().py_3().border_b_1().border_color(line)
            .child(div().text_sm().child(label)).child(div().text_sm().text_color(muted).child(value));
        let mut nav = div().id("atlas-menu").w(px(205.)).flex_shrink_0().min_h_0().overflow_y_scroll().bg(rgb(c.nav)).p_3().flex().flex_col().gap(px(1.));
        let mut brand = div().flex().items_center().gap_2().pb_4().pt_2().px_2();
        if let Some(logo) = &self.logo { brand = brand.child(img(logo.clone()).size(px(30.))); }
        nav = nav.child(brand.child(div().text_size(px(21.)).font_weight(FontWeight::BOLD).child(PRODUCT)));
        for (index, (section, title, symbol)) in Section::ALL.into_iter().enumerate() {
            let selected = self.section == section;
            let color = if selected { c.selected_text } else { c.muted };
            nav = nav.child(div().id(("atlas-nav", index)).role(Role::Button).aria_label(title).tab_index(0)
                .flex().items_center().flex_shrink_0().gap_2().px_3().py(px(5.)).rounded(px(8.)).cursor_pointer().text_sm().text_color(rgb(color))
                .border_1().border_color(rgb(if selected { c.selected } else { c.nav })).focus_visible(|s| s.border_color(accent))
                .when(selected, |d| d.bg(rgb(c.selected)).font_weight(FontWeight::SEMIBOLD))
                .when(!selected, |d| d.hover(|s| s.bg(surface)))
                .child(icon(symbol, 18., color))
                .child(title).on_click(cx.listener(move |view, _, window, cx| { view.welcome = false; view.open_section(section, window, cx) })));
        }
        nav = nav.child(div().mt_auto().px_2().text_xs().text_color(muted).child(format!("Atlas {}", self.version)));
        let integration_button = |cx: &mut Context<Self>| div().id("default-applications").role(Role::Button).aria_label("Cambiar aplicaciones predeterminadas")
            .px_3().py_2().rounded(px(8.)).bg(surface).border_1().border_color(line).cursor_pointer().tab_index(0).hover(|s| s.border_color(accent))
            .text_sm().child("Cambiar aplicaciones predeterminadas")
            .on_click(cx.listener(|view, _, _, cx| {
                #[cfg(windows)] { view.status = match open_default_applications() { Ok(()) => "Configuración abierta".into(), Err(error) => error.to_string() }; cx.notify(); }
            }));
        let checking = self.checking_updates;
        let update_button = |cx: &mut Context<Self>| div().id("check-updates").role(Role::Button).aria_label("Buscar actualizaciones").tab_index(0)
            .px_3().py_2().rounded(px(8.)).border_1().border_color(line).hover(|s| s.bg(surface)).text_sm()
            .flex().items_center().gap_2()
            .when(checking, |d| d.child(div().size(px(9.)).rounded_full().bg(accent)
                .with_animation("update-check-pulse", Animation::new(std::time::Duration::from_millis(850)).repeat().with_easing(pulsating_between(0.25, 1.0)), |el, t| el.opacity(t))))
            .child(if checking { "Buscando actualizaciones…" } else { "Buscar actualizaciones" })
            .when(!checking, |d| d.cursor_pointer().on_click(cx.listener(|view, _, _, cx| {
                #[cfg(windows)] view.check_updates(cx);
            })));
        let mut body = div().id("atlas-content").flex_1().min_w_0().min_h_0().overflow_y_scroll().flex().flex_col().gap_4().p_6()
            .child(div().text_size(px(28.)).font_weight(FontWeight::SEMIBOLD).child(if self.welcome { "Te damos la bienvenida a Atlas" } else { self.section.title() }));
        let history = |lines: &[String]| {
            let mut list = div().flex().flex_col().gap_1();
            for item in lines.iter().take(30) { list = list.child(div().py_2().border_b_1().border_color(line).text_xs().text_color(muted).child(item.clone())); }
            list
        };
        if self.welcome {
            body = body.child(self.welcome_page(c, cx));
        }
        match self.section {
            _ if self.welcome => {}
            Section::Home => {
                let tile = |id: &'static str, title: &'static str, about: String, symbol: &'static str, target: Module, cx: &mut Context<Self>| div()
                    .id(id).role(Role::Button).aria_label(title).tab_index(0).cursor_pointer().flex_1().min_w_0()
                    .flex().items_center().gap_3().p_4().rounded(px(12.)).bg(surface).border_1().border_color(line)
                    .hover(|s| s.border_color(accent)).focus_visible(|s| s.border_color(accent))
                    .child(icon(symbol, 24., c.accent))
                    .child(div().flex().flex_col().min_w_0()
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(div().text_xs().text_color(muted).child(about)))
                    .on_click(cx.listener(move |view, _, _, cx| view.open(target, cx)));
                let files = if self.integration.files_default { "Explorador predeterminado" } else { "Explorador opcional" };
                let manager = if self.integration.task_manager_default { "Administrador predeterminado" } else { "Administrador opcional" };
                body = body.children(self.stray_files_card(c, cx));
                body = body.child(preview(&self.look, &c).id("home-preview").role(Role::Button).aria_label("Cambiar la apariencia").tab_index(0).cursor_pointer()
                        .on_click(cx.listener(|view, _, window, cx| view.open_section(Section::Appearance, window, cx))))
                    .child(div().flex().gap_3()
                        .child(tile("home-files", FILES_PRODUCT, files.into(), "heroicons/folder.svg", Module::Files, cx))
                        .child(tile("home-system", SYSTEM_PRODUCT, manager.into(), "heroicons/cpu-chip.svg", Module::System, cx)))
                    .child(div().flex().gap_3().child(metric("Procesador", self.cpu)).child(metric("Memoria", self.memory)).child(metric("Disco", self.storage)));
            }
            Section::Appearance => {
                body = body.child(self.appearance_page(c, cx));
            }
            Section::Decor => {
                body = body.child(self.decor_page(c, cx));
            }
            Section::Notes => {
                body = body.child(self.notes_page(c, cx));
            }
            Section::Tools => {
                body = body.child(self.tools_page(c, cx));
            }
            Section::Windows => {
                body = body.child(self.windows_page(c, cx));
            }
            Section::Clips => {
                #[cfg(windows)] { body = body.child(self.clips_page(c, cx)); }
            }
            Section::Uninstall => {
                body = body.child(self.uninstall_page(c, cx));
            }
            Section::Files => {
                body = body.children(self.stray_files_card(c, cx));
                body = body.child(row("Explorador predeterminado", yes(self.integration.files_default).into()))
                    .child(row("Inicio con Windows", yes(self.integration.files_startup).into()))
                    .child(button("files-open", "Abrir explorador", Module::Files, cx))
                    .child(button("files-storage", "Analizador visual del disco del sistema", Module::StorageAnalyzer, cx))
                    .child(button("files-settings", "Configuración avanzada", Module::FilesPermissions, cx))
                    .child(button("files-dock", "Dock y escritorio", Module::DockSettings, cx))
                    .child(button("files-appearance", "Más opciones de apariencia", Module::FilesAppearance, cx));
            }
            Section::System => {
                body = body.child(row("Administrador predeterminado", yes(self.integration.task_manager_default).into()))
                    .child(row("Servicio privilegiado", yes(self.integration.system_service).into()))
                    .child(button("system-open", "Abrir administrador de tareas", Module::System, cx))
                    .child(button("system-startup", "Aplicaciones de inicio", Module::SystemStartup, cx))
                    .child(button("system-services", "Servicios de Windows", Module::SystemServices, cx))
                    .child(button("system-appearance", "Más opciones de apariencia", Module::SystemAppearance, cx))
                    .child(button("system-settings", "Configuración y perfiles", Module::SystemProfiles, cx));
            }
            Section::Features => {
                body = body.child(div().text_sm().text_color(muted).child("Funciones de Atlas Files. Cada botón abre su interruptor en los ajustes."));
                for feature in FEATURES {
                    let state = feature.key.map(|key| if self.features.get(key).and_then(toml::Value::as_bool).unwrap_or(feature.default) { "Activada" } else { "Desactivada" });
                    body = body.child(div().flex().items_center().justify_between().gap_4().py_3().border_b_1().border_color(line)
                        .child(div().flex().flex_col().flex_1().min_w_0()
                            .child(div().text_sm().child(feature.name))
                            .child(div().text_xs().text_color(muted).child(feature.about)))
                        .child(div().text_sm().text_color(muted).child(state.unwrap_or("Complemento")))
                        .child(button(feature.id, "Configurar", feature.target, cx)));
                }
                body = body.child(div().pt_3().text_sm().font_weight(FontWeight::SEMIBOLD).child("Usar por defecto"));
                for (index, (id, name, about)) in [
                    (rf_app::atlas_defaults::TERMINAL, "inalterm como terminal", "Responde al escribir cmd en Atlas Files y aparece en el clic derecho del Explorador."),
                    (rf_app::atlas_defaults::SNIP, "hypersnip en Impr Pant", "La tecla Impr Pant abre hypersnip en lugar de Recortes (puede pedir cerrar sesión)."),
                ].into_iter().enumerate() {
                    let used = rf_app::atlas_defaults::is_default(id);
                    body = body.child(div().flex().items_center().justify_between().gap_4().py_3().border_b_1().border_color(line)
                        .child(div().flex().flex_col().flex_1().min_w_0()
                            .child(div().text_sm().child(name))
                            .child(div().text_xs().text_color(muted).child(about)))
                        .child(div().id(("default", index)).role(Role::Button).aria_label(name).tab_index(0).cursor_pointer()
                            .px_3().py_2().rounded(px(8.)).bg(surface).border_1().border_color(if used { rgb(c.raw) } else { line })
                            .hover(|s| s.border_color(accent)).focus_visible(|s| s.border_color(accent)).text_sm()
                            .child(if used { "Dejar de usar" } else { "Usar por defecto" })
                            .on_click(cx.listener(move |view, _, _, cx| view.toggle_default(id, cx)))));
                }
            }
            Section::Integrations => {
                body = body.child(row("Atlas Files", yes(self.integration.files_default).into()))
                    .child(row("Atlas Task Manager", yes(self.integration.task_manager_default).into()))
                    .child(row("Inicio de Atlas Files", yes(self.integration.files_startup).into()))
                    .child(integration_button(cx)).child(button("integration-dock", "Configurar arranque y Dock", Module::DockSettings, cx))
                    .child(button("integration-system", "Configurar arranque del administrador", Module::SystemStartupSettings, cx));
            }
            Section::Security => {
                body = body.child(row("Auxiliar de Atlas Files", yes(self.integration.files_helper).into()))
                    .child(row("Servicio administrativo", yes(self.integration.system_service).into()))
                    .child(row("Registro de PawnIO", yes(self.integration.pawnio).into()))
                    .child(button("security-files", "Permisos de Atlas Files", Module::FilesPermissions, cx))
                    .child(button("security-system", "Permisos y sensores", Module::SystemPermissions, cx))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Operaciones privilegiadas recientes"))
                    .child(history(&self.history));
            }
            Section::Updates => {
                body = body.child(row("Versión instalada", self.version.clone())).child(update_button(cx))
                    .child(div().text_sm().text_color(muted).child("Las actualizaciones verifican la firma y conservan una versión de recuperación cuando está disponible."))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Historial de actualizaciones"))
                    .child(history(&self.history));
                if self.integration.can_recover {
                    body = body.child(div().text_sm().text_color(muted).child("Cierra los módulos antes de recuperar la versión anterior."));
                    #[cfg(windows)]
                    {
                        body = body.child(div().id("recover-previous").role(Role::Button).tab_index(0).cursor_pointer()
                            .px_3().py_2().rounded(px(8.)).border_1().border_color(line).child("Recuperar versión anterior")
                            .on_click(cx.listener(|view, _, _, cx| {
                                match request_recovery() {
                                    Ok(true) => cx.quit(),
                                    Ok(false) => {},
                                    Err(error) => { view.status = error.to_string(); cx.notify(); }
                                }
                            })));
                    }
                }
            }
            Section::WhatsNew => {
                let notes = release_notes();
                body = body.child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(format!("Atlas {}", self.version)));
                if let Some(current) = notes.get(&self.version) {
                    for note in current {
                        if let Some(module) = note.module() {
                            body = body.child(div().pt_2().font_weight(FontWeight::SEMIBOLD).text_color(accent).child(module.to_owned()));
                        }
                        for entry in note.lines() {
                            body = body.child(div().border_b_1().border_color(line).py_2().text_sm().child(entry.clone()));
                        }
                    }
                } else {
                    body = body.child(div().text_sm().text_color(muted).child("No hay notas disponibles para esta versión."));
                }
                body = body.child(div().id("see-welcome").role(Role::Button).tab_index(0).cursor_pointer()
                    .px_3().py_2().rounded(px(8.)).bg(surface).text_sm().child("Ver la bienvenida")
                    .on_click(cx.listener(|view, _, _, cx| { view.welcome = true; cx.notify(); })));
                body = body.child(div().id("close-whats-new").role(Role::Button).tab_index(0).cursor_pointer()
                    .px_3().py_2().rounded(px(8.)).bg(surface).text_sm().child("Ir a Inicio")
                    .on_click(cx.listener(|view, _, _, cx| { view.section = Section::Home; cx.notify(); })));
                for (version, changes) in notes.iter().rev().filter(|(version, _)| *version != &self.version) {
                    body = body.child(div().pt_2().font_weight(FontWeight::SEMIBOLD).child(format!("Atlas {version}")));
                    for note in changes {
                        if let Some(module) = note.module() {
                            body = body.child(div().pt_1().text_xs().font_weight(FontWeight::SEMIBOLD).child(module.to_owned()));
                        }
                        for entry in note.lines() {
                            body = body.child(div().text_xs().text_color(muted).child(entry.clone()));
                        }
                    }
                }
            }
            Section::Diagnostics => {
                body = body.child(div().font_weight(FontWeight::SEMIBOLD).child("Consumo de Atlas"));
                for (name, value) in &self.modules { body = body.child(div().flex().justify_between().gap_4().py_3().border_b_1().border_color(line).child(name.clone()).child(value.clone())); }
                #[cfg(windows)]
                {
                    body = body.child(div().font_weight(FontWeight::SEMIBOLD).child("Configuración conjunta"))
                        .child(div().text_sm().text_color(muted).child("Copia portátil de apariencia, preferencias y alertas. Cierra los módulos y el Dock antes de importar."));
                    body = body.child(row("Copia automática semanal", self.backup.clone()));
                    for (id, title, action) in [("backup-now", "Guardar copia ahora", Backup::Now), ("backup-open", "Abrir carpeta de copias", Backup::Open), ("backup-folder", "Cambiar carpeta de copias", Backup::Change)] {
                        body = body.child(div().id(id).role(Role::Button).tab_index(0).px_3().py_2().rounded(px(8.)).border_1().border_color(line)
                            .child(title).when(!self.transferring_config, |d| d.cursor_pointer().hover(|s| s.bg(surface)).on_click(cx.listener(move |view, _, _, cx| view.run_backup(action, cx)))));
                    }
                    for (id, title, importing) in [("export-bundle", "Exportar configuración de Atlas", false), ("import-bundle", "Importar configuración de Atlas", true)] {
                        body = body.child(div().id(id).role(Role::Button).tab_index(0).px_3().py_2().rounded(px(8.)).border_1().border_color(line)
                            .child(title).when(!self.transferring_config, |d| d.cursor_pointer().hover(|s| s.bg(surface)).on_click(cx.listener(move |view, _, _, cx| view.transfer_config(importing, cx)))));
                    }
                }
                body = body.child(row("Auxiliar de Atlas Files", yes(self.integration.files_helper).into()))
                    .child(row("Servicio de sistema", yes(self.integration.system_service).into()))
                    .child(row("PawnIO registrado", yes(self.integration.pawnio).into()))
                    .child(button("diagnostics-system", "Diagnóstico y reparación de servicio", Module::SystemPermissions, cx))
                    .child(button("diagnostics-files", "Diagnóstico y reparación de archivos", Module::FilesPermissions, cx))
                    .child(button("backup-files", "Exportar o importar ajustes de Atlas Files", Module::FilesTransfer, cx))
                    .child(button("backup-system", "Exportar o importar ajustes de Task Manager", Module::SystemTransfer, cx))
                    .child(integration_button(cx)).child(update_button(cx));
            }
        }
        body = body.child(div().mt_auto().pt_3().border_t_1().border_color(line).text_xs().text_color(muted).child(self.status.clone()));
        div().size_full().flex().bg(rgb(c.bg)).text_color(rgb(c.text)).child(nav).child(body)
    }
}

/// una linea suelta (versiones anteriores) o los cambios de un modulo
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Note {
    Line(String),
    Group { module: String, changes: Vec<String> },
}

impl Note {
    fn module(&self) -> Option<&str> {
        match self { Note::Line(_) => None, Note::Group { module, .. } => Some(module) }
    }
    fn lines(&self) -> &[String] {
        match self { Note::Line(line) => std::slice::from_ref(line), Note::Group { changes, .. } => changes }
    }
}

fn release_notes() -> std::collections::BTreeMap<String, Vec<Note>> {
    serde_json::from_str(include_str!("../../assets/atlas-release-notes.json")).unwrap_or_default()
}

struct Feature {
    id: &'static str,
    name: &'static str,
    about: &'static str,
    /// clave del interruptor en los ajustes de atlas files (None si es un complemento que se instala)
    key: Option<&'static str>,
    default: bool,
    target: Module,
}

const FEATURES: [Feature; 6] = [
    Feature { id: "feature-clipboard", name: "Historial del portapapeles", about: "Guarda en memoria lo que copias mientras Atlas está abierto.", key: Some("shell_clip_panel"), default: false, target: Module::FilesClipboard },
    Feature { id: "feature-emoji", name: "Panel de emojis", about: "Panel propio de emojis, símbolos y portapapeles.", key: Some("emoji_panel"), default: false, target: Module::FilesEmoji },
    Feature { id: "feature-island", name: "Isla del Dock", about: "Avisos flotantes sobre el Dock de lo que copias y reproduces.", key: Some("dock_hyperisland"), default: false, target: Module::FilesIsland },
    Feature { id: "feature-cloud", name: "Almacenamiento en la nube", about: "Tus nubes como carpetas dentro del explorador (necesita complemento).", key: Some("hyperdrive_enabled"), default: false, target: Module::FilesAddons },
    Feature { id: "feature-look", name: "Vista previa DirectLook", about: "Vista previa con la barra espaciadora. Apagarla ahorra memoria.", key: Some("directlook_enabled"), default: true, target: Module::FilesLook },
    Feature { id: "feature-snip", name: "hypersnip", about: "Recortes de pantalla con anotaciones. Experimental, se instala desde Complementos.", key: None, default: false, target: Module::FilesAddons },
];

/// ajustes de atlas files (solo lectura)
fn files_settings() -> toml::Table {
    std::env::var_os("APPDATA")
        .map(|root| std::path::PathBuf::from(root).join("Atlas/Files/settings.toml"))
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| text.parse::<toml::Table>().ok())
        .unwrap_or_default()
}

#[cfg(windows)]
#[derive(Clone, Copy)]
enum Backup { Now, Open, Change }

fn version_parts(version: &str) -> Option<(u32, u32, u32)> {
    let mut parts = version.split('.');
    let result = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    parts.next().is_none().then_some(result)
}

/// nunca se habia abierto el centro ni habia una version anterior
#[cfg(windows)]
fn first_install(version: &str) -> bool {
    use windows_registry::LOCAL_MACHINE;
    if version_parts(version).is_none() { return false; }
    let seen = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).map(|root| root.join("Atlas").join("last-seen-version.txt"));
    let previous = LOCAL_MACHINE.open(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Atlas").and_then(|key| key.get_string("PreviousDisplayVersion"));
    seen.is_some_and(|path| !path.exists()) && previous.map_or(true, |version| version.is_empty())
}
#[cfg(not(windows))]
fn first_install(_: &str) -> bool { false }

#[cfg(windows)]
fn first_open_after_update(version: &str) -> bool {
    use windows_registry::LOCAL_MACHINE;
    let Some(current) = version_parts(version) else { return false };
    let Some(folder) = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).map(|root| root.join("Atlas")) else { return false };
    let path = folder.join("last-seen-version.txt");
    let seen = std::fs::read_to_string(&path).ok().and_then(|text| version_parts(text.trim()));
    let previous = LOCAL_MACHINE.open(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Atlas")
        .and_then(|key| key.get_string("PreviousDisplayVersion")).ok().and_then(|text| version_parts(&text));
    let show = seen.or(previous).is_some_and(|old| old < current);
    if std::fs::create_dir_all(&folder).is_ok() {
        let _ = std::fs::write(path, version);
    }
    show
}
#[cfg(not(windows))]
fn first_open_after_update(_: &str) -> bool { false }

fn read_update_history() -> Vec<String> {
    let lines: Vec<_> = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from)
        .map(|root| root.join("Atlas/update-history.txt"))
        .filter(|path| std::fs::metadata(path).is_ok_and(|meta| meta.len() <= 128 * 1024))
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map(|text| text.lines().rev().take(30).map(str::to_owned).collect()).unwrap_or_default();
    if lines.is_empty() { vec!["No hay actualizaciones registradas.".into()] } else { lines }
}
#[cfg(windows)]
fn read_audit_history() -> Vec<String> {
    use std::{os::windows::process::CommandExt, path::PathBuf, process::Command};
    let Some(root) = std::env::var_os("SystemRoot").map(PathBuf::from) else { return vec!["No se puede consultar el historial".into()] };
    let command = r#"[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); Get-WinEvent -FilterHashtable @{LogName='Application'; ProviderName='Atlas Privileged'} -MaxEvents 30 -ErrorAction SilentlyContinue | ForEach-Object { [string]$_.TimeCreated + '  ' + [string]$_.Properties[0].Value }"#;
    let output = Command::new(root.join("System32/WindowsPowerShell/v1.0/powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", command]).creation_flags(0x08000000).output();
    let lines: Vec<_> = output.ok().map(|result| String::from_utf8_lossy(&result.stdout).lines().filter(|line| !line.trim().is_empty()).map(str::to_owned).collect()).unwrap_or_default();
    if lines.is_empty() { vec!["No hay operaciones registradas.".into()] } else { lines }
}
#[cfg(not(windows))]
fn read_audit_history() -> Vec<String> { vec!["Historial disponible en Windows.".into()] }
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
fn system_storage() -> Option<f32> {
    let drive = std::env::var("SystemDrive").ok()?;
    let (free, total) = rf_win::drives::space_of(&std::path::PathBuf::from(format!("{drive}\\")))?;
    (total > 0).then(|| (100.0 * (1.0 - free as f64 / total as f64)) as f32)
}

#[cfg(windows)]
fn module_resources(previous: &mut std::collections::HashMap<(u32, u64), u64>, seconds: f64) -> Vec<(String, String)> {
    use windows::Win32::{Foundation::{CloseHandle, FILETIME}, System::{Diagnostics::ToolHelp::*, ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS}, Threading::*}};
    let Ok(exe) = std::env::current_exe() else { return Vec::new() };
    let Some(root) = exe.parent() else { return Vec::new() };
    let dock = std::env::var_os("APPDATA").map(std::path::PathBuf::from).and_then(|p| rf_win::single_instance::server_pid_for_config("atlas-files-dock", &p.join("Atlas/Files")));
    let names = [if dock.is_some() { "Atlas Files" } else { "Atlas Files (Dock sin identificar)" }, "Dock", "Atlas Task Manager", "Centro Atlas", "DirectLook", "Auxiliar de Files", "Servicio de Task Manager", "Shell y actualizador", "Atlas Clips"];
    let current_session = rf_win::single_instance::session_id();
    let helper = rf_elevate::win::installed_exe();
    let service = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles")).map(std::path::PathBuf::from).map(|p| p.join(atlas_runtime::SYSTEM_DIRECTORY));
    let mut totals = [(0u64, 0usize, 0u32, 0u32); 9];
    let mut next = std::collections::HashMap::new();
    let ticks = |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return Vec::new() };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            let lower = name.to_ascii_lowercase();
            let index = match lower.as_str() {
                "rustyfiles.exe" => Some(if dock == Some(entry.th32ProcessID) { 1 } else { 0 }),
                "argus.exe" => Some(2), "atlas.exe" => Some(3), "directlook.exe" => Some(4),
                "rustyfiles-elevated.exe" => Some(5),
                "argus-service.exe" => Some(6),
                "rustyfiles-shellguard.exe" | "rustyfiles-launcher.exe" | "rustyfiles-open.exe" | "atlas-update.exe" => Some(7),
                "atlas-clips-recorder.exe" | "atlas-clips.exe" => Some(8),
                _ if lower.starts_with("argus-service-") && lower.ends_with(".exe") => Some(6),
                _ => None,
            };
            if let Some(index) = index {
                if index != 5 && index != 6 {
                    let mut session = 0;
                    if windows::Win32::System::RemoteDesktop::ProcessIdToSessionId(entry.th32ProcessID, &mut session).is_err() || session != current_session {
                        more = Process32NextW(snapshot, &mut entry).is_ok();
                        continue;
                    }
                }
                if let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, entry.th32ProcessID) {
                    let mut path = [0u16; 32768];
                    let mut len = path.len() as u32;
                    if QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, windows::core::PWSTR(path.as_mut_ptr()), &mut len).is_ok() {
                        let actual = std::path::PathBuf::from(String::from_utf16_lossy(&path[..len as usize]));
                        let matches = |expected: &std::path::Path| actual.to_string_lossy().eq_ignore_ascii_case(&expected.to_string_lossy());
                        let valid = matches(&root.join(&name)) || (index == 5 && helper.as_deref().is_some_and(matches)) || (index == 6 && service.as_ref().is_some_and(|dir| matches(&dir.join(&name))));
                        if !valid { let _ = CloseHandle(handle); more = Process32NextW(snapshot, &mut entry).is_ok(); continue; }
                        let (mut birth, mut exit, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
                        if GetProcessTimes(handle, &mut birth, &mut exit, &mut kernel, &mut user).is_ok() {
                            let key = (entry.th32ProcessID, ticks(birth));
                            let total = ticks(kernel) + ticks(user);
                            if let Some(old) = previous.get(&key) { totals[index].0 += total.saturating_sub(*old); totals[index].2 += 1; }
                            next.insert(key, total);
                        }
                        let mut memory = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
                        if GetProcessMemoryInfo(handle, &mut memory, size_of::<PROCESS_MEMORY_COUNTERS>() as u32).is_ok() { totals[index].1 += memory.WorkingSetSize; totals[index].3 += 1; }
                    }
                    let _ = CloseHandle(handle);
                }
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    *previous = next;
    let capacity = 10_000_000.0 * seconds * std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    names.iter().zip(totals).map(|(name, (cpu, memory, samples, memory_samples))| {
        let cpu = if samples == 0 { "—".into() } else { format!("{:.1}%", 100.0 * cpu as f64 / capacity) };
        let ram = if memory_samples == 0 { "—".into() } else { format!("{} MiB", memory / 1_048_576) };
        (name.to_string(), format!("CPU {cpu} · RAM {ram}"))
    }).collect()
}

#[cfg(windows)]
fn request_recovery() -> std::io::Result<bool> {
    use std::{os::windows::process::CommandExt, path::PathBuf, process::Command};
    use windows::{core::w, Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_YESNO, MB_ICONWARNING, MB_DEFBUTTON2, IDYES}};
    let exe = std::env::current_exe()?;
    let directory = exe.parent().ok_or_else(|| std::io::Error::other("Directorio de Atlas no disponible"))?;
    let script = directory.join("atlas-recovery.ps1");
    if !directory.join("atlas-version.txt").is_file() || !script.is_file() { return Err(std::io::Error::other("Recuperación no disponible")); }
    let confirmed = unsafe { MessageBoxW(None, w!("Cierra Atlas Files y Atlas Task Manager antes de continuar. Atlas solicitará permisos de administrador para recuperar la versión anterior. ¿Continuar?"), w!("Atlas"), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) } == IDYES;
    if !confirmed { return Ok(false); }
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).ok_or_else(|| std::io::Error::other("Windows no disponible"))?;
    Command::new(root.join("System32/WindowsPowerShell/v1.0/powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "RemoteSigned", "-File"]).arg(script).arg("-Apply").creation_flags(0x08000000).spawn()?;
    Ok(true)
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
fn start_update_monitor() -> std::io::Result<std::process::Child> {
    let executable = std::env::current_exe()?;
    let directory = executable.parent().ok_or_else(|| std::io::Error::other("Directorio de Atlas no disponible"))?;
    // el actualizador de la misma version respeta el canal elegido y cierra este centro si hace falta
    let updater = directory.join("atlas-updater.exe");
    if !directory.join("atlas-version.txt").is_file() || !updater.is_file() { return Err(std::io::Error::other("Actualizador no instalado")); }
    std::process::Command::new(updater).arg("check").spawn()
}
fn main() {
    if std::env::args().skip(1).eq(["--atlas-health-check"]) {
        use gpui::AssetSource as _;
        let valid = ["icons/folder.svg", "icons/search.svg", "icons/settings.svg", "icons/trash.svg", "heroicons/home.svg"].into_iter()
            .all(|path| appearance::Assets.load(path).ok().flatten().is_some_and(|data| !data.is_empty()));
        std::process::exit(if valid { 0 } else { 1 });
    }
    #[cfg(windows)]
    if let Err(error) = atlas_runtime::require_standard_token() {
        rf_win::single_instance::notice(PRODUCT, &format!("Abre Atlas con permisos normales de usuario. {error}"));
        return;
    }
    // la tarea de actualizaciones pide la copia semanal sin abrir ninguna ventana
    #[cfg(windows)]
    if std::env::args().skip(1).eq(["--atlas-backup"]) {
        std::process::exit(if config_bundle::automatic(false).is_ok() { 0 } else { 1 });
    }
    // los ajustes de atlas files se escriben desde aqui (antes de crear ningun hilo)
    #[cfg(windows)]
    let _ = atlas_runtime::configure_files_process();
    #[cfg(windows)]
    std::thread::spawn(|| { let _ = config_bundle::automatic(false); });
    #[cfg(windows)]
    let _ = atlas_runtime::request_background_updates();
    #[cfg(windows)]
    rf_win::window::set_app_id(atlas_runtime::CENTER_APP_ID);
    gpui_platform::application().with_assets(appearance::Assets).run(|cx| {
        rf_ui::init(cx, rf_ui::Interface::Workspace);
        let bounds = WindowBounds::centered(None, size(px(900.), px(700.)), cx);
        let options = WindowOptions {
            window_bounds: Some(bounds),
            window_min_size: Some(size(px(780.), px(665.))),
            titlebar: Some(TitlebarOptions { title: Some(PRODUCT.into()), ..Default::default() }),
            app_id: Some(atlas_runtime::CENTER_APP_ID.into()),
            ..Default::default()
        };
        if cx.open_window_sync(options, |window, cx| cx.new(|cx| AtlasHome::new(window, cx))).is_err() {
            cx.quit();
        }
    });
}

#[cfg(test)]
mod tests {
    use gpui::AssetSource as _;
        use rf_ui::IconAssets as AllAssets;
    use std::borrow::Cow;

    #[cfg(windows)]
    #[test]
    fn lightweight_cpu_sample_handles_idle_and_invalid_intervals() {
        assert_eq!(super::cpu_usage([0, 0, 0], [50, 70, 30]), Some(50.0));
        assert_eq!(super::cpu_usage([10, 10, 10], [10, 10, 10]), None);
        assert_eq!(super::cpu_usage([10, 20, 10], [9, 30, 20]), None);
    }

    // usa una raiz de pruebas (nunca las clases reales del usuario)
    #[cfg(windows)]
    #[test]
    fn atlas_stray_rustyfiles_is_told_apart() {
        use super::{StrayFiles, stray_files};
        use windows_registry::CURRENT_USER;
        let base_key = format!(r"Software\atlas-test-stray-{}", std::process::id());
        let root = format!(r"{base_key}\Classes");
        let folder = std::env::temp_dir().join(format!("atlas-test-stray-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("rustyfiles.exe");
        std::fs::write(&program, b"").unwrap();
        let _ = CURRENT_USER.remove_tree(&base_key);
        let set = |command: &str| CURRENT_USER.create(format!(r"{root}\Folder\shell\open\command")).unwrap().set_string("", command).unwrap();
        assert_eq!(stray_files(&root), StrayFiles::None);
        set(&format!("\"{}\" \"%1\"", program.display()));
        assert_eq!(stray_files(&root), StrayFiles::Installed);
        // el mismo programa anotado como el de atlas ya no cuenta
        let ours = CURRENT_USER.create(format!(r"{root}\Atlas.Files.Archive\shell\open\command")).unwrap();
        ours.set_string("", &format!("\"{}\" \"%1\"", program.display())).unwrap();
        assert_eq!(stray_files(&root), StrayFiles::None);
        let _ = CURRENT_USER.remove_tree(format!(r"{root}\Atlas.Files.Archive"));
        std::fs::remove_file(&program).unwrap();
        assert_eq!(stray_files(&root), StrayFiles::Gone);
        set(r#""C:\Tools\otro.exe" "%1""#);
        assert_eq!(stray_files(&root), StrayFiles::None);
        let _ = CURRENT_USER.remove_tree(&base_key);
        let _ = std::fs::remove_dir(&folder);
    }

    #[test]
    fn release_notes_use_numeric_versions() {
        assert!(super::version_parts("2.0.10") > super::version_parts("2.0.2"));
        assert!(super::version_parts("2.0.2-beta").is_none());
        assert!(super::release_notes().contains_key("2.0.2"));
    }

    #[test]
    fn desktop_icons_are_embedded_in_portable_debug_builds() {
        for path in ["icons/folder.svg", "icons/search.svg", "icons/settings.svg", "icons/arrow-left.svg", "icons/trash.svg"] {
            let data = AllAssets.load(path).expect("icon exists").expect("icon data");
            assert!(matches!(data, Cow::Borrowed(_)), "{path} depends on an external file");
            assert!(!data.is_empty(), "{path} is empty");
        }
    }
}
