//! the page of Atlas Clips (the recorder itself is another program)

use clips_core::hotkey::Hotkey;
use clips_core::library::size_text;
use clips_core::remote::{Order, State};
use clips_core::settings::{self, FPS, LIMIT_GB, Mode, Quality, SECONDS, Settings, Sounds};
use gpui::*;
use rf_app::atlas_clips as recorder;
use rf_ui::FluentBuilder;

use super::{AtlasHome, Section, appearance::Colors};

/// programs whose voices get a track of their own
const CHATS: [(&str, &str); 4] = [("Discord", "Discord.exe"), ("TeamSpeak", "ts3client_win64.exe"), ("Steam", "steam.exe"), ("Ninguno", "")];

pub(super) struct Clips {
    pub settings: Settings,
    state: Option<State>,
    at_startup: bool,
    /// the shortcut being chosen (0 saves and 1 records)
    listening: Option<usize>,
    focus: FocusHandle,
    following: bool,
    saving: bool,
}

impl Clips {
    pub(super) fn new(cx: &mut Context<AtlasHome>) -> Self {
        Self { settings: Settings::default(), state: None, at_startup: false, listening: None, focus: cx.focus_handle(), following: false, saving: false }
    }
}

/// a key press as a shortcut (`None` while only modifiers are held)
fn pressed(stroke: &Keystroke) -> Option<Hotkey> {
    let mut parts = Vec::new();
    for (on, name) in [(stroke.modifiers.control, "Ctrl"), (stroke.modifiers.alt, "Alt"), (stroke.modifiers.shift, "Shift")] {
        if on {
            parts.push(name.to_string());
        }
    }
    parts.push(stroke.key.clone());
    Hotkey::parse(&parts.join("+"))
}

/// what will be heard in the clips in one sentence
fn sound_note(now: &Settings) -> String {
    let voice = if now.microphone { " y tu micrófono" } else { "" };
    let mut text = match now.sounds {
        Sounds::All => format!("Se oye todo lo que suena en el equipo{voice}: juego, Discord, música y avisos."),
        Sounds::Voices => format!("Se oyen el juego y las voces del chat{voice}. La música, el navegador y los avisos no entran."),
        Sounds::Game => format!("Se oye solo el juego{voice}. Discord, la música, el navegador y los avisos no entran."),
    };
    if now.sounds != Sounds::All && now.mode == Mode::Always {
        text.push_str(" Si no hay un juego abierto, el clip sale sin ese sonido.");
    }
    text
}

impl AtlasHome {
    /// reads the settings and asks the recorder how it is while the page is open
    pub(super) fn follow_clips(&mut self, cx: &mut Context<Self>) {
        self.clips.settings = settings::load();
        self.clips.at_startup = recorder::starts_with_windows();
        self.clips.listening = None;
        if std::mem::replace(&mut self.clips.following, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                let state = cx.background_executor().spawn(async { recorder::ask(Order::State) }).await;
                let open = this.update(cx, |view, cx| {
                    if view.clips.state != state {
                        view.clips.state = state;
                        cx.notify();
                    }
                    view.clips.following = view.section == Section::Clips;
                    view.clips.following
                });
                if !open.unwrap_or(false) {
                    break;
                }
                cx.background_executor().timer(std::time::Duration::from_millis(1200)).await;
            }
        })
        .detach();
    }

    fn change_clips(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        change(&mut self.clips.settings);
        self.clips.settings.clamp();
        if let Err(error) = settings::save(&self.clips.settings) {
            self.status = format!("No se pudo guardar. {error}");
        }
        cx.notify();
    }

    /// the same for a bar being dragged
    fn change_clips_soon(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        change(&mut self.clips.settings);
        cx.notify();
        if std::mem::replace(&mut self.clips.saving, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
            let _ = this.update(cx, |view, cx| {
                view.clips.saving = false;
                view.change_clips(cx, |_| {});
            });
        })
        .detach();
    }

    fn switch_clips(&mut self, cx: &mut Context<Self>) {
        let on = !self.clips.settings.enabled;
        // it ends by itself when the settings say so
        self.change_clips(cx, |settings| settings.enabled = on);
        self.status = if !on {
            "Atlas Clips apagado".into()
        } else {
            match recorder::start() {
                Ok(()) => "Atlas Clips encendido".into(),
                Err(error) => error,
            }
        };
        // off also takes it out of the startup
        if !on && self.clips.at_startup {
            let _ = recorder::set_start_with_windows(false);
            self.clips.at_startup = recorder::starts_with_windows();
        }
        cx.notify();
    }

    fn order_clips(&mut self, order: Order, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let state = cx.background_executor().spawn(async move { recorder::ask(order) }).await;
            let _ = this.update(cx, |view, cx| {
                if state.is_none() {
                    view.status = "El grabador no está abierto.".into();
                }
                view.clips.state = state;
                cx.notify();
            });
        })
        .detach();
    }

    fn choose_clips_folder(&mut self, cx: &mut Context<Self>) {
        let (tx, rx) = futures::channel::oneshot::channel();
        rf_win::sta::run(move |owner| {
            use rf_win::dialogs::{Pick, pick};
            let _ = tx.send(pick(owner, "Carpeta de los clips", Pick::Folder));
        });
        cx.spawn(async move |this, cx| {
            if let Some(folder) = rx.await.ok().flatten() {
                let _ = this.update(cx, |view, cx| {
                    view.change_clips(cx, |settings| settings.folder = Some(folder));
                    view.status = "Los clips nuevos van a esa carpeta. Los de antes se quedan donde estaban.".into();
                });
            }
        })
        .detach();
    }

    pub(super) fn clips_page(&self, c: Colors, cx: &mut Context<Self>) -> Div {
        let now = &self.clips.settings;
        let state = self.clips.state.as_ref();
        let card = |title: &'static str| div().flex().flex_col().gap_3().p_4().rounded(px(12.)).bg(rgb(c.surface))
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(title));
        let chip = |id: (&'static str, usize), label: SharedString, selected: bool| {
            div().id(id).role(Role::Button).aria_label(label.clone()).tab_index(0).cursor_pointer()
                .px_3().py(px(6.)).rounded(px(8.)).border_1().text_sm()
                .border_color(rgb(if selected { c.raw } else { c.line }))
                .when(selected, |d| d.bg(rgb(c.selected)).text_color(rgb(c.selected_text)))
                .hover(|s| s.border_color(rgb(c.accent)))
                .focus_visible(|s| s.border_color(rgb(c.text)))
                .child(label)
        };
        let row = || div().flex().flex_wrap().items_center().gap_2();
        let note = |text: String| div().text_xs().text_color(rgb(c.muted)).child(text);

        // what it is doing
        let recording = state.and_then(|state| state.recording);
        let (dot, title, detail) = match state {
            _ if !now.enabled => (c.muted, "Apagado".to_string(), "Guarda los últimos segundos de tus juegos con un atajo.".to_string()),
            None => (0xFBBF24, "El grabador no está abierto".into(), "Pulsa Abrir grabador.".into()),
            Some(state) if recording.is_some() => (0xFF5A5F, if state.game.is_empty() { "Grabando la pantalla".into() } else { format!("Grabando: {}", state.game) }, format!("Van {:.0} s. {} para terminar.", recording.unwrap_or(0.0), now.record_key)),
            Some(state) if state.capturing => (
                0x4ADE80,
                if state.game.is_empty() { "Listo: la pantalla".into() } else { format!("Listo: {}", state.game) },
                format!("{:.0} de {} s en memoria ({}). {}x{} con {}.", state.buffered, now.seconds, size_text(state.memory), state.width, state.height, state.encoder),
            ),
            Some(state) => (c.muted, if state.reason.is_empty() { "Preparándose".into() } else { state.reason.clone() }, "No se guarda nada mientras tanto.".into()),
        };
        let mut buttons = row().child(chip(("clips-on", 0), if now.enabled { "Apagar".into() } else { "Encender".into() }, !now.enabled)
            .on_click(cx.listener(|view, _, _, cx| view.switch_clips(cx))));
        if now.enabled && state.is_none() {
            buttons = buttons.child(chip(("clips-start", 0), "Abrir grabador".into(), false).on_click(cx.listener(|view, _, _, cx| {
                view.status = recorder::start().map_or_else(|error| error, |()| "Abriendo el grabador…".into());
                cx.notify();
            })));
        }
        if state.is_some() {
            buttons = buttons
                .child(chip(("clips-save", 0), format!("Guardar los últimos {} s", now.seconds).into(), false).on_click(cx.listener(|view, _, _, cx| view.order_clips(Order::Save, cx))))
                .child(chip(("clips-record", 0), if recording.is_some() { "Terminar grabación".into() } else { "Grabar".into() }, recording.is_some())
                    .on_click(cx.listener(|view, _, _, cx| view.order_clips(Order::Record, cx))));
        }
        buttons = buttons.child(chip(("clips-library", 0), "Abrir la biblioteca".into(), false).on_click(cx.listener(|view, _, _, cx| {
            view.status = recorder::open_library().map_or_else(|error| error, |()| "Abriendo la biblioteca…".into());
            cx.notify();
        })));
        let mut status = div().flex().flex_col().gap_3().p_4().rounded(px(12.)).bg(rgb(c.surface))
            .child(div().flex().items_center().gap_3()
                .children(recorder::logo().map(|logo| img(logo).size(px(40.)).flex_shrink_0()))
                .child(div().size(px(12.)).flex_shrink_0().rounded_full().bg(rgb(dot)))
                .child(div().flex().flex_col().min_w_0()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(note(detail))))
            .child(buttons);
        if let Some(state) = state {
            if !state.missing_keys.is_empty() {
                status = status.child(note(format!("Otro programa ya usa {}. Elige otro atajo.", state.missing_keys.join(" y "))));
            }
            if !state.notice.is_empty() {
                status = status.child(note(state.notice.clone()));
            }
            if let Some(took) = state.took {
                status = status.child(note(format!("El último clip se guardó en {:.2} s.", took as f64 / 1000.0)));
            }
        }

        // when and how much
        let mut modes = row();
        for (index, (mode, name)) in [(Mode::Game, "Solo con un juego delante"), (Mode::Always, "Siempre, toda la pantalla")].into_iter().enumerate() {
            modes = modes.child(chip(("clips-mode", index), name.into(), now.mode == mode).on_click(cx.listener(move |view, _, _, cx| view.change_clips(cx, |s| s.mode = mode))));
        }
        modes = modes
            .child(chip(("clips-battery", 0), "También con batería".into(), now.on_battery).on_click(cx.listener(|view, _, _, cx| view.change_clips(cx, |s| s.on_battery = !s.on_battery))))
            .child(chip(("clips-startup", 0), "Arrancar con Windows".into(), self.clips.at_startup).on_click(cx.listener(|view, _, _, cx| {
                view.status = match recorder::set_start_with_windows(!view.clips.at_startup) {
                    Ok(()) if view.clips.at_startup => "Ya no arranca con Windows".into(),
                    Ok(()) => "Arrancará con Windows".into(),
                    Err(error) => error,
                };
                view.clips.at_startup = recorder::starts_with_windows();
                cx.notify();
            })));
        let when = card("Cuándo")
            .child(modes)
            .child(self.slider("Duración", 40, now.seconds as i32, (*SECONDS.start() as i32, *SECONDS.end() as i32), format!("{} s", now.seconds), c, cx, |view, value, cx| {
                view.change_clips_soon(cx, |s| s.seconds = value.max(0) as u32);
            }))
            .child(note(match now.mode {
                Mode::Game => "Se captura la ventana del juego y no el resto de la pantalla. Si cambias de ventana sigue 30 s y luego espera.".into(),
                Mode::Always => "Quedan en memoria también chats y notificaciones que se vean en la pantalla.".into(),
            }));

        // the picture
        let mut qualities = row();
        for (index, (quality, name)) in Quality::SHOWN.into_iter().enumerate() {
            qualities = qualities.child(chip(("clips-quality", index), name.into(), now.quality == quality).on_click(cx.listener(move |view, _, _, cx| view.change_clips(cx, |s| s.quality = quality))));
        }
        let mut rates = row();
        for (index, fps) in FPS.into_iter().enumerate() {
            rates = rates.child(chip(("clips-fps", index), format!("{fps} fps").into(), now.fps == fps).on_click(cx.listener(move |view, _, _, cx| view.change_clips(cx, |s| s.fps = fps))));
        }
        rates = rates.child(chip(("clips-hevc", 0), "HEVC".into(), now.hevc).on_click(cx.listener(|view, _, _, cx| view.change_clips(cx, |s| s.hevc = !s.hevc))));
        let picture = card("Imagen").child(qualities).child(rates).child(note(format!(
            "Un clip de {} s pesa hasta {}, lo mismo que ocupa en memoria.{}",
            now.seconds,
            size_text(now.memory()),
            if now.hevc { " HEVC pesa menos pero no se abre en todas partes." } else { "" },
        )));

        // the sound
        let mut heard = row();
        for (index, (sounds, name)) in [(Sounds::Game, "Solo el juego"), (Sounds::Voices, "Juego y chat de voz"), (Sounds::All, "Todo lo que suena")].into_iter().enumerate() {
            heard = heard.child(chip(("clips-sounds", index), name.into(), now.sounds == sounds).on_click(cx.listener(move |view, _, _, cx| view.change_clips(cx, |s| {
                s.sounds = sounds;
                // only the game means that the voice of the person stays out too (it can be added back below)
                s.microphone &= sounds != Sounds::Game;
            }))));
        }
        let mut chats = row().child(note("Voces de".into()));
        for (index, (name, exe)) in CHATS.into_iter().enumerate() {
            chats = chats.child(chip(("clips-chat", index), name.into(), now.chat.eq_ignore_ascii_case(exe)).on_click(cx.listener(move |view, _, _, cx| view.change_clips(cx, |s| s.chat = exe.into()))));
        }
        // with a single source there is nothing to separate
        let several = now.sounds != Sounds::Game || now.microphone;
        let sound = card("Sonido")
            .child(heard)
            .child(row()
                .child(chip(("clips-mic", 0), if now.microphone { "Micrófono: se graba" } else { "Micrófono: no se graba" }.into(), now.microphone)
                    .on_click(cx.listener(|view, _, _, cx| view.change_clips(cx, |s| s.microphone = !s.microphone))))
                .when(several, |d| d.child(chip(("clips-tracks", 0), "Pistas separadas".into(), now.separate).on_click(cx.listener(|view, _, _, cx| view.change_clips(cx, |s| s.separate = !s.separate))))))
            .when(now.sounds == Sounds::Voices || (now.sounds == Sounds::All && now.separate), |d| d.child(chats))
            .child(note(sound_note(now)))
            .when(several && now.separate, |d| d.child(note("Cada clip lleva la mezcla y aparte cada sonido, para subirlo o bajarlo al exportar.".into())));

        // what friends see
        let discord = card("Discord")
            .child(row().child(chip(("clips-discord", 0), "Mostrar en Discord".into(), now.discord).on_click(cx.listener(|view, _, _, cx| view.change_clips(cx, |s| s.discord = !s.discord)))))
            .child(note("Mientras clipeas, tu perfil dice en qué juego estás con Atlas Clips. Lo ven tus amigos. Discord tiene que estar abierto.".into()));

        // the shortcuts
        let mut keys = row();
        for (index, (name, key)) in [("Guardar", &now.save_key), ("Grabar o terminar", &now.record_key)].into_iter().enumerate() {
            let waiting = self.clips.listening == Some(index);
            let label = if waiting { format!("{name}: pulsa las teclas…") } else { format!("{name}: {key}") };
            keys = keys.child(chip(("clips-key", index), label.into(), waiting).on_click(cx.listener(move |view, _, window, cx| {
                view.clips.listening = Some(index);
                window.focus(&view.clips.focus, cx);
                cx.notify();
            })));
        }
        let shortcuts = card("Atajos").child(keys)
            .child(row()
                .child(chip(("clips-sound", 0), "Sonido al guardar".into(), now.sound).on_click(cx.listener(|view, _, _, cx| view.change_clips(cx, |s| s.sound = !s.sound))))
                .child(chip(("clips-notice", 0), "Aviso en pantalla".into(), now.notice).on_click(cx.listener(|view, _, _, cx| view.change_clips(cx, |s| s.notice = !s.notice)))))
            .child(note("Usa Ctrl o Alt con otra tecla, o una tecla de función. Escape cancela.".into()));

        // where they go
        let folder = recorder::home(now);
        let place = card("Biblioteca")
            .child(div().text_sm().child(folder.display().to_string()))
            .child(row()
                .child(chip(("clips-folder", 0), "Cambiar carpeta".into(), false).on_click(cx.listener(|view, _, _, cx| view.choose_clips_folder(cx))))
                .when(now.folder.is_some(), |d| d.child(chip(("clips-folder", 1), "Volver a Videos".into(), false).on_click(cx.listener(|view, _, _, cx| view.change_clips(cx, |s| s.folder = None)))))
                .child(chip(("clips-delete", 0), "Quitar los más viejos al pasar el tope".into(), now.auto_delete).on_click(cx.listener(|view, _, _, cx| view.change_clips(cx, |s| s.auto_delete = !s.auto_delete)))))
            .child(self.slider("Tope", 41, now.limit_gb as i32, (*LIMIT_GB.start() as i32, 100), format!("{} GB", now.limit_gb), c, cx, |view, value, cx| {
                view.change_clips_soon(cx, |s| s.limit_gb = value.max(1) as u32);
            }))
            .child(note(if now.auto_delete { "Los más viejos van a la Papelera. Los favoritos no se tocan.".into() } else { "Al pasar el tope solo se avisa.".into() }));

        let listening = self.clips.listening;
        div().flex().flex_col().gap_4()
            .track_focus(&self.clips.focus)
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, _, cx| {
                let Some(index) = listening else { return };
                cx.stop_propagation();
                if event.keystroke.key == "escape" {
                    view.clips.listening = None;
                    cx.notify();
                    return;
                }
                if let Some(key) = pressed(&event.keystroke) {
                    view.clips.listening = None;
                    let text = key.text();
                    if text == if index == 0 { view.clips.settings.record_key.clone() } else { view.clips.settings.save_key.clone() } {
                        view.status = "Ese atajo ya se usa para lo otro.".into();
                        cx.notify();
                        return;
                    }
                    view.change_clips(cx, |s| if index == 0 { s.save_key = text } else { s.record_key = text });
                }
            }))
            .child(status).child(when).child(picture).child(sound).child(discord).child(shortcuts).child(place)
            .child(note("Atlas Clips solo usa la captura de Windows y no entra en los juegos, pero ningún programa puede asegurar cómo lo verá un antitrampas. Pruébalo primero donde no arriesgues tu cuenta.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::{pressed, sound_note};
    use clips_core::settings::{Mode, Settings, Sounds};
    use gpui::Keystroke;

    #[test]
    fn atlas_clips_says_what_will_be_heard() {
        let mut settings = Settings { sounds: Sounds::Game, ..Settings::default() };
        assert!(sound_note(&settings).starts_with("Se oye solo el juego. Discord"));
        settings.microphone = true;
        assert!(sound_note(&settings).contains("y tu micrófono"));
        settings.mode = Mode::Always;
        assert!(sound_note(&settings).contains("Si no hay un juego abierto"));
        settings.sounds = Sounds::All;
        assert!(!sound_note(&settings).contains("no entran") && !sound_note(&settings).contains("Si no hay"));
    }

    #[test]
    fn atlas_clips_shortcuts_come_from_the_keyboard() {
        let text = |keys: &'static str| pressed(&Keystroke::parse(keys).unwrap()).map(|key| key.text());
        assert_eq!(text("alt-f8").as_deref(), Some("Alt+F8"));
        assert_eq!(text("ctrl-shift-s").as_deref(), Some("Ctrl+Shift+S"));
        assert_eq!(text("s"), None);
        assert_eq!(text("f9").as_deref(), Some("F9"));
    }
}
