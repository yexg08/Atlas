//! one clip with its player and the strip where it is cut

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use atlas_runtime::theme::Theme;
use clips_core::SECOND;
use clips_core::library::{self, Clip, size_text};
use clips_core::mp4::Movie;
use clips_core::trim;
use clips_media::export::{Order, Progress, export};
use clips_media::play::Player;
use gpui::*;
use rf_app::atlas_clips as recorder;
use rf_app::atlas_look::{Colors, colors};
use rf_ui::FluentBuilder;
use rf_ui::input::{Input, InputEvent, InputState};

use super::film::{self, moment_text};
use super::library::{icon, no_menu};

/// the person went back (with something to say)
pub struct Closed(pub String);

/// what is being dragged over the strip
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grip {
    From,
    Until,
    Here,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum After {
    Nothing,
    Copy,
    Streamable,
}

const FRAMES: usize = 12;
const SHOWN: (u32, u32) = (1120, 630);
const SHORTEST: i64 = SECOND / 2;
/// sizes for sharing in megabytes (0 keeps it as it is)
const SIZES: [(u64, &str); 5] = [(0, "Original"), (10, "10 MB"), (25, "25 MB"), (50, "50 MB"), (100, "100 MB")];
/// what the free plan of Streamable takes (as told by others and with some room)
const STREAMABLE: (u64, i64) = (240 << 20, 600 * SECOND);

pub struct Viewer {
    clip: Clip,
    home: PathBuf,
    look: Theme,
    movie: Option<Arc<Movie>>,
    player: Option<Player>,
    /// the picture on screen and its moment
    frame: Option<(i64, Arc<RenderImage>)>,
    strip: Vec<Option<Arc<RenderImage>>>,
    at: i64,
    playing: bool,
    from: i64,
    until: i64,
    exact: bool,
    size: u64,
    by_track: bool,
    /// percent of each sound track
    volumes: Vec<(usize, i32)>,
    name: Entity<InputState>,
    renaming: bool,
    deleting: bool,
    busy: Option<Progress>,
    status: String,
    focus: FocusHandle,
}

impl EventEmitter<Closed> for Viewer {}

/// where a moment of the clip is on the strip
fn part(at: i64, length: i64) -> f32 {
    (at as f64 / length.max(1) as f64).clamp(0.0, 1.0) as f32
}

/// the cut after moving one of its ends (never shorter than half a second)
fn moved(grip: Grip, to: i64, (from, until): (i64, i64), length: i64) -> (i64, i64) {
    let to = to.clamp(0, length);
    match grip {
        Grip::From => (to.min(until - SHORTEST).max(0), until),
        Grip::Until => (from, to.max(from + SHORTEST).min(length)),
        Grip::Here => (from, until),
    }
}

impl Viewer {
    pub fn new(clip: Clip, home: PathBuf, look: Theme, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&name, |view, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                view.rename(cx);
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let path = clip.path.clone();
        cx.spawn(async move |this, cx| {
            let asked = path.clone();
            let read = cx.background_executor().spawn(async move { clips_media::read::movie(&asked) }).await;
            let length = match read {
                Ok(movie) => {
                    let movie = Arc::new(movie);
                    let length = movie.length;
                    let ready = this.update(cx, |view, cx| {
                        let player = Player::open(&path, &movie, SHOWN);
                        player.play(true);
                        view.player = Some(player);
                        view.until = length;
                        view.volumes = movie.sounds().map(|(index, track)| (index, if track.name == "Mezcla" { 0 } else { 100 })).collect();
                        view.movie = Some(movie);
                        cx.notify();
                    });
                    if ready.is_err() {
                        return;
                    }
                    length
                }
                Err(error) => {
                    let _ = this.update(cx, |view, cx| {
                        view.status = error;
                        cx.notify();
                    });
                    return;
                }
            };
            // the strip fills in while the clip already plays
            let (send, mut pictures) = futures::channel::mpsc::unbounded();
            let filled = path.clone();
            cx.background_executor().spawn(async move { film::strip(&filled, length, FRAMES, |index, picture| send.unbounded_send((index, picture)).is_ok()) }).detach();
            use futures::StreamExt as _;
            while let Some((index, picture)) = pictures.next().await {
                if this
                    .update(cx, |view, cx| {
                        view.strip[index] = Some(picture);
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
        // follows the player
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(12)).await;
                if this.update(cx, Self::follow).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            clip, home, look, movie: None, player: None, frame: None, strip: vec![None; FRAMES], at: 0, playing: false, from: 0, until: 0, exact: false, size: 0, by_track: false,
            volumes: Vec::new(), name, renaming: false, deleting: false, busy: None, status: String::new(), focus,
        }
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let mut changed = self.busy.is_some();
        if let Some(player) = &self.player {
            let state = player.state();
            changed |= state.playing != self.playing || (state.at - self.at).abs() > SECOND / 30;
            if changed {
                (self.at, self.playing) = (state.at, state.playing);
            }
            if let Some(picture) = player.picture()
                && self.frame.as_ref().is_none_or(|(at, _)| *at != picture.at)
                && let Some(next) = film::rendered((*picture).clone())
            {
                if let Some((_, old)) = self.frame.replace((picture.at, next)) {
                    cx.drop_image(old, None);
                }
                changed = true;
            }
            if self.status.is_empty()
                && let Some(trouble) = player.trouble()
            {
                self.status = trouble;
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
    }

    fn length(&self) -> i64 {
        self.movie.as_ref().map_or(0, |movie| movie.length)
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        if let Some(player) = &self.player {
            let playing = player.state().playing;
            // inside a cut it plays only the cut
            if !playing && (self.at < self.from || self.at >= self.until - SECOND / 20) {
                player.seek(self.from);
            }
            player.set_until(self.until);
            player.play(!playing);
        }
        cx.notify();
    }

    fn go(&mut self, at: i64, cx: &mut Context<Self>) {
        self.at = at.clamp(0, self.length());
        if let Some(player) = &self.player {
            // outside the cut it goes on to the end
            player.set_until(if self.at >= self.until { self.length() } else { self.until });
            player.seek(self.at);
        }
        cx.notify();
    }

    fn grab(&mut self, grip: Grip, to: i64, cx: &mut Context<Self>) {
        if grip == Grip::Here {
            return self.go(to, cx);
        }
        // without an exact cut it starts where the video allows
        let to = match &self.movie {
            Some(movie) if grip == Grip::From && !self.exact => trim::snapped(movie, to),
            _ => to,
        };
        let next = moved(grip, to, (self.from, self.until), self.length());
        if next == (self.from, self.until) {
            return;
        }
        (self.from, self.until) = next;
        if let Some(player) = &self.player {
            player.play(false);
        }
        self.go(if grip == Grip::From { self.from } else { self.until - SECOND / 60 }, cx);
    }

    fn close(&mut self, message: &str, cx: &mut Context<Self>) {
        if let Some(progress) = &self.busy {
            progress.stop.store(true, Ordering::Relaxed);
        }
        self.player = None;
        if let Some((_, picture)) = self.frame.take() {
            cx.drop_image(picture, None);
        }
        for picture in self.strip.drain(..).flatten() {
            cx.drop_image(picture, None);
        }
        self.strip = vec![None; FRAMES];
        cx.emit(Closed(message.into()));
    }

    fn rename(&mut self, cx: &mut Context<Self>) {
        let wanted = self.name.read(cx).value().to_string();
        self.renaming = false;
        // the player opens the file again with its new name
        self.player = None;
        match library::rename(&self.home, &self.clip.path, &wanted) {
            Ok(path) => {
                self.clip.name = path.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                self.clip.path = path;
                self.status = "Nombre cambiado".into();
            }
            Err(error) => self.status = error.to_string(),
        }
        if let Some(movie) = &self.movie {
            let player = Player::open(&self.clip.path, movie, SHOWN);
            player.seek(self.at);
            self.player = Some(player);
        }
        cx.notify();
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.deleting, true) {
            cx.notify();
            return;
        }
        self.player = None;
        self.status = "Moviendo a la Papelera…".into();
        cx.notify();
        let path = self.clip.path.clone();
        cx.spawn(async move |this, cx| {
            // the threads of the player let go of the file in a moment
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let result = cx.background_executor().spawn(async move { recorder::recycle(&path) }).await;
            let _ = this.update(cx, |view, cx| match result {
                Ok(()) => view.close("El clip está en la Papelera.", cx),
                Err(error) => {
                    view.status = error;
                    view.deleting = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn export(&mut self, after: After, cx: &mut Context<Self>) {
        let Some(movie) = self.movie.clone().filter(|_| self.busy.is_none()) else { return };
        let length = self.until - self.from;
        let hevc = movie.video().is_some_and(|track| matches!(track.format, clips_core::mp4::Format::Video { hevc: true, .. }));
        let mut most = (self.size > 0).then(|| self.size * 1_000_000);
        if after == After::Streamable {
            if length > STREAMABLE.1 {
                self.status = "Streamable gratis acepta hasta 10 minutos. Recorta un poco más.".into();
                cx.notify();
                return;
            }
            let expected = (self.clip.size as f64 * length as f64 / movie.length.max(1) as f64) as u64;
            if most.is_none() && (expected > STREAMABLE.0 || hevc) {
                most = Some(STREAMABLE.0);
            }
        }
        let whole = self.from == 0 && self.until >= movie.length;
        // nothing changes so the same file serves
        if whole && most.is_none() && !self.by_track && after != After::Nothing {
            let path = self.clip.path.clone();
            self.finish(after, path, cx);
            return;
        }
        let volumes = self.by_track.then(|| self.volumes.iter().map(|(track, percent)| (*track, *percent as f32 / 100.0)).collect());
        let order = Order { from: self.from, until: self.until, volumes, exact: self.exact, most };
        let folder = if after == After::Nothing && most.is_none() { self.clip.path.parent().map(PathBuf::from).unwrap_or_else(|| self.home.clone()) } else { self.home.join("Compartir") };
        let name = if after == After::Nothing && most.is_none() { format!("{} (recorte)", self.clip.name) } else { self.clip.name.clone() };
        let progress = Progress::default();
        self.busy = Some(progress.clone());
        self.status = "Exportando…".into();
        if let Some(player) = &self.player {
            player.play(false);
        }
        cx.notify();
        let source = self.clip.path.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
                    let target = library::free_path(&folder, &name, "mp4");
                    export(&source, &target, &order, &progress).map(|size| (target, size))
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.busy = None;
                match result {
                    Ok((path, size)) => {
                        view.status = format!("Guardado: {} ({})", path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(), size_text(size));
                        if after != After::Nothing {
                            view.finish(after, path, cx);
                        }
                    }
                    Err(error) => view.status = error,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn finish(&mut self, after: After, path: PathBuf, cx: &mut Context<Self>) {
        match after {
            After::Nothing => {}
            After::Copy => {
                recorder::copy_file(path);
                self.status = "Copiado. Pégalo en el chat con Ctrl + V.".into();
            }
            After::Streamable => {
                let shown = recorder::show_in_folder(&path);
                cx.open_url("https://streamable.com");
                self.status = shown.map_or_else(|error| error, |()| "Suelta en la página el archivo que quedó marcado en la carpeta.".into());
            }
        }
        cx.notify();
    }

    fn film_strip(&self, c: Colors, cx: &mut Context<Self>) -> Stateful<Div> {
        let length = self.length();
        let seen: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>> = std::rc::Rc::default();
        let inside = seen.clone();
        let moment = move |x: Pixels, bounds: Bounds<Pixels>| {
            let width = f32::from(bounds.size.width).max(1.0);
            (f64::from(((f32::from(x) - f32::from(bounds.left())) / width).clamp(0.0, 1.0)) * length as f64) as i64
        };
        let mut pictures = div().absolute().inset_0().flex().rounded(px(8.)).overflow_hidden().bg(rgb(c.surface));
        for picture in &self.strip {
            pictures = pictures.child(div().flex_1().h_full().overflow_hidden().when_some(picture.clone(), |d, picture| d.child(img(picture).size_full().object_fit(ObjectFit::Cover))));
        }
        let (from, until) = (part(self.from, length), part(self.until, length));
        let shade = || div().absolute().top_0().bottom_0().bg(rgba((c.bg << 8) | 0xC8));
        let handle = |id: &'static str, label: &'static str, grip: Grip| {
            div().id(id).role(Role::Slider).aria_label(label).absolute().top(px(-3.)).bottom(px(-3.)).w(px(14.)).rounded(px(5.)).cursor(CursorStyle::ResizeLeftRight)
                .bg(rgb(c.raw)).flex().items_center().justify_center()
                .child(div().w(px(2.)).h(px(18.)).rounded_full().bg(rgba(0xFFFF_FFE0)))
                .on_drag(grip, |_, _, _, cx| cx.new(|_| Empty))
        };
        div().id("strip").relative().w_full().h(px(62.)).cursor_pointer()
            .child(canvas(move |bounds, _, _| seen.set(bounds), |_, _, _, _| {}).absolute().size_full())
            .child(pictures)
            .child(shade().left_0().w(relative(from)))
            .child(shade().right_0().w(relative(1.0 - until)))
            // the frame of what stays
            .child(div().absolute().top(px(-1.)).bottom(px(-1.)).left(relative(from)).right(relative(1.0 - until)).border_2().border_color(rgb(c.raw)).rounded(px(6.)))
            .child(div().absolute().top(px(-6.)).bottom(px(-6.)).left(relative(part(self.at, length))).w(px(2.)).bg(rgb(c.text)))
            .child(handle("grip-from", "Principio del recorte", Grip::From).left(relative(from)).ml(px(-7.)))
            .child(handle("grip-until", "Final del recorte", Grip::Until).left(relative(until)).ml(px(-7.)))
            .on_mouse_down(MouseButton::Left, cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                let bounds = inside.get();
                let at = moment(event.position.x, bounds);
                // a press on a handle is the start of a drag
                let near = |edge: i64| (f32::from(event.position.x) - f32::from(bounds.left()) - part(edge, length) * f32::from(bounds.size.width)).abs() < 9.0;
                if !near(view.from) && !near(view.until) {
                    view.go(at, cx);
                }
            }))
            .on_drag(Grip::Here, |_, _, _, cx| cx.new(|_| Empty))
            .on_drag_move::<Grip>(cx.listener(move |view, event: &DragMoveEvent<Grip>, _, cx| {
                let grip = *event.drag(cx);
                view.grab(grip, moment(event.event.position.x, event.bounds), cx);
            }))
    }

    fn volume_bar(&self, index: usize, c: Colors, cx: &mut Context<Self>) -> Div {
        struct Turned(usize);
        let (track, percent) = self.volumes[index];
        let name = self.movie.as_ref().and_then(|movie| movie.tracks.get(track)).map(|track| track.name.clone()).filter(|name| !name.is_empty()).unwrap_or_else(|| format!("Pista {}", index + 1));
        let seen: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>> = std::rc::Rc::default();
        let clicked = seen.clone();
        let value = |x: Pixels, bounds: Bounds<Pixels>| ((f32::from(x) - f32::from(bounds.left())) / f32::from(bounds.size.width).max(1.0) * 150.0).clamp(0.0, 150.0).round() as i32;
        div().flex().flex_col().gap_1()
            .child(div().flex().justify_between().text_xs().text_color(rgb(c.muted)).child(name.clone()).child(format!("{percent} %")))
            .child(div().id(("volume", index)).role(Role::Slider).aria_label(SharedString::from(name)).tab_index(0).relative().h(px(18.)).cursor_pointer().rounded(px(6.))
                .border_1().border_color(rgb(c.surface)).focus_visible(|s| s.border_color(rgb(c.text)))
                .child(canvas(move |bounds, _, _| seen.set(bounds), |_, _, _, _| {}).absolute().size_full())
                .child(div().absolute().left_0().right_0().top(px(6.)).h(px(4.)).rounded_full().bg(rgb(c.line)).child(div().h_full().rounded_full().bg(rgb(c.raw)).w(relative(percent as f32 / 150.0))))
                .on_mouse_down(MouseButton::Left, cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                    view.volumes[index].1 = value(event.position.x, clicked.get());
                    cx.notify();
                }))
                .on_drag(Turned(index), |_, _, _, cx| cx.new(|_| Empty))
                .on_drag_move::<Turned>(cx.listener(move |view, event: &DragMoveEvent<Turned>, _, cx| {
                    if event.drag(cx).0 == index {
                        view.volumes[index].1 = value(event.event.position.x, event.bounds);
                        cx.notify();
                    }
                }))
                .on_key_down(cx.listener(move |view, event: &KeyDownEvent, _, cx| {
                    let change = match event.keystroke.key.as_str() {
                        "left" => -5,
                        "right" => 5,
                        _ => return,
                    };
                    cx.stop_propagation();
                    view.volumes[index].1 = (view.volumes[index].1 + change).clamp(0, 150);
                    cx.notify();
                })))
    }

    fn panel(&self, c: Colors, cx: &mut Context<Self>) -> Stateful<Div> {
        let chip = |id: (&'static str, usize), label: SharedString, selected: bool| {
            div().id(id).role(Role::Button).aria_label(label.clone()).tab_index(0).cursor_pointer().px(px(9.)).py(px(4.)).rounded(px(8.)).border_1().text_xs()
                .border_color(rgb(if selected { c.raw } else { c.line }))
                .when(selected, |d| d.bg(rgb(c.selected)).text_color(rgb(c.selected_text)))
                .hover(|s| s.border_color(rgb(c.accent))).focus_visible(|s| s.border_color(rgb(c.text))).child(label)
        };
        let row = || div().flex().flex_wrap().items_center().gap(px(6.));
        let title = |text: &'static str| div().text_sm().font_weight(FontWeight::SEMIBOLD).child(text);
        let note = |text: String| div().text_xs().text_color(rgb(c.muted)).child(text);
        let action = |id: &'static str, symbol: &'static str, label: &'static str, main: bool| {
            // the main action is the only filled one
            let (fill, ink) = if main { (c.raw, atlas_runtime::theme::readable(c.raw, c.raw)) } else { (c.surface, c.text) };
            div().id(id).role(Role::Button).aria_label(label).tab_index(0).cursor_pointer().flex().items_center().justify_center().gap_2().px_3().py(px(8.)).rounded(px(9.)).text_sm()
                .bg(rgb(fill)).text_color(rgb(ink)).border_1().border_color(rgb(if main { fill } else { c.line }))
                .hover(|s| s.border_color(rgb(c.accent))).focus_visible(|s| s.border_color(rgb(c.text)))
                .child(icon(symbol, 16., ink)).child(label)
        };
        let mut sizes = row();
        for (index, (size, name)) in SIZES.into_iter().enumerate() {
            sizes = sizes.child(chip(("size", index), name.into(), self.size == size).on_click(cx.listener(move |view, _, _, cx| {
                view.size = size;
                cx.notify();
            })));
        }
        let mut panel = div().id("export").w(px(268.)).flex_shrink_0().min_h_0().overflow_y_scroll().flex().flex_col().gap_3().p_4().rounded(px(12.)).bg(rgb(c.surface))
            .child(title("Recorte"))
            .child(note(format!("De {} a {} ({} s)", moment_text(self.from), moment_text(self.until), ((self.until - self.from) as f64 / SECOND as f64).round())))
            .child(row()
                .child(chip(("exact", 0), "Corte exacto".into(), self.exact).on_click(cx.listener(|view, _, _, cx| {
                    view.exact = !view.exact;
                    cx.notify();
                })))
                .child(chip(("whole", 0), "Todo el clip".into(), false).on_click(cx.listener(|view, _, _, cx| {
                    (view.from, view.until) = (0, view.length());
                    cx.notify();
                }))))
            .child(note(if self.exact { "Empieza justo donde marques. Tarda más porque vuelve a crear el video.".into() } else { "Empieza en el segundo más cercano y es casi inmediato.".into() }))
            .child(title("Tamaño"))
            .child(sizes);
        if self.size > 0 {
            panel = panel.child(note("Baja la calidad lo justo para que quepa.".into()));
        }
        if self.volumes.len() > 1 {
            panel = panel.child(title("Sonido")).child(row()
                .child(chip(("sound", 0), "Como sonó".into(), !self.by_track).on_click(cx.listener(|view, _, _, cx| {
                    view.by_track = false;
                    cx.notify();
                })))
                .child(chip(("sound", 1), "Elegir por pista".into(), self.by_track).on_click(cx.listener(|view, _, _, cx| {
                    view.by_track = true;
                    cx.notify();
                }))));
            if self.by_track {
                for index in 0..self.volumes.len() {
                    panel = panel.child(self.volume_bar(index, c, cx));
                }
                panel = panel.child(note("La mezcla ya incluye las demás. Déjala en 0 para controlar cada una.".into()));
            }
        }
        if let Some(progress) = &self.busy {
            let done = progress.done.load(Ordering::Relaxed) as f32 / 1000.0;
            return panel.child(div().h(px(5.)).rounded_full().bg(rgb(c.line)).child(div().h_full().rounded_full().bg(rgb(c.raw)).w(relative(done))))
                .child(action("cancel", "heroicons/trash.svg", "Cancelar", false).on_click(cx.listener(|view, _, _, _| {
                    if let Some(progress) = &view.busy {
                        progress.stop.store(true, Ordering::Relaxed);
                    }
                })));
        }
        panel
            .child(action("export-file", "heroicons/scissors.svg", "Exportar", true).on_click(cx.listener(|view, _, _, cx| view.export(After::Nothing, cx))))
            .child(action("export-copy", "heroicons/clipboard-document.svg", "Exportar y copiar", false).on_click(cx.listener(|view, _, _, cx| view.export(After::Copy, cx))))
            .child(action("export-streamable", "heroicons/arrow-up-tray.svg", "Exportar a Streamable", false).on_click(cx.listener(|view, _, _, cx| view.export(After::Streamable, cx))))
            .child(note("El original no se toca.".into()))
    }

    fn keys(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.renaming {
            if event.keystroke.key == "escape" {
                self.renaming = false;
                cx.notify();
            }
            return;
        }
        let step = if event.keystroke.modifiers.shift { SECOND } else { SECOND * 5 };
        match event.keystroke.key.as_str() {
            "space" => self.toggle(cx),
            "left" => self.go(self.at - step, cx),
            "right" => self.go(self.at + step, cx),
            "i" => self.grab(Grip::From, self.at, cx),
            "o" => self.grab(Grip::Until, self.at, cx),
            "escape" => self.close("", cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for Viewer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = colors(&self.look, rf_win::accent::system_is_dark(), rf_win::accent::color());
        let tool = |id: &'static str, symbol: &'static str, label: &'static str| {
            div().id(id).role(Role::Button).aria_label(label).tab_index(0).cursor_pointer().p(px(7.)).rounded(px(8.)).border_1().border_color(rgb(c.bg))
                .hover(|s| s.bg(rgb(c.surface))).focus_visible(|s| s.border_color(rgb(c.text))).child(icon(symbol, 18., c.text))
        };
        let title = if self.renaming {
            div().flex_1().max_w(px(420.)).child(Input::new(&self.name, no_menu))
        } else {
            div().flex_1().min_w_0().child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).truncate().child(self.clip.name.clone()))
                .child(div().text_xs().text_color(rgb(c.muted)).child(format!("{} · {}", self.clip.game, size_text(self.clip.size))))
        };
        let top = div().flex().items_center().gap_2()
            .child(tool("back", "heroicons/arrow-left.svg", "Volver").on_click(cx.listener(|view, _, _, cx| view.close("", cx))))
            .child(title)
            .child(tool("rename", "heroicons/pencil-square.svg", "Cambiar el nombre").on_click(cx.listener(|view, _, window, cx| {
                if view.renaming {
                    view.rename(cx);
                    return;
                }
                view.renaming = true;
                let name = view.clip.name.clone();
                view.name.update(cx, |input, cx| input.set_value(name, window, cx));
                cx.notify();
            })))
            .child(tool("folder", "heroicons/folder-open.svg", "Mostrar en su carpeta").on_click(cx.listener(|view, _, _, cx| {
                if let Err(error) = recorder::show_in_folder(&view.clip.path) {
                    view.status = error;
                }
                cx.notify();
            })))
            .child(tool("delete", "heroicons/trash.svg", "Mover a la Papelera").when(self.deleting, |d| d.flex().items_center().gap_2().border_color(rgb(0xFF_5A5F)).child(div().text_xs().child("¿Seguro? Pulsa otra vez")))
                .on_click(cx.listener(|view, _, _, cx| view.delete(cx))));

        let screen = div().id("screen").flex_1().min_h_0().w_full().rounded(px(12.)).overflow_hidden().bg(rgb(0)).flex().items_center().justify_center().cursor_pointer()
            .map(|screen| match &self.frame {
                Some((_, picture)) => screen.child(img(picture.clone()).size_full().object_fit(ObjectFit::Contain)),
                None => screen.child(icon("heroicons/film.svg", 40., 0x55_5B66)),
            })
            .on_click(cx.listener(|view, _, _, cx| view.toggle(cx)));

        let mut listen = div().flex().items_center().gap(px(6.)).child(icon("heroicons/speaker-wave.svg", 16., c.muted));
        if let Some(movie) = &self.movie {
            let current = self.player.as_ref().and_then(Player::track);
            for (order, (index, track)) in movie.sounds().enumerate() {
                let name = if track.name.is_empty() { format!("Pista {}", order + 1) } else { track.name.clone() };
                let selected = current == Some(index);
                listen = listen.child(div().id(("listen", order)).role(Role::Button).aria_label(SharedString::from(format!("Oír {name}"))).tab_index(0).cursor_pointer().px(px(8.)).py(px(2.)).rounded(px(7.)).text_xs()
                    .border_1().border_color(rgb(if selected { c.raw } else { c.bg })).text_color(rgb(if selected { c.text } else { c.muted }))
                    .hover(|s| s.border_color(rgb(c.line))).focus_visible(|s| s.border_color(rgb(c.text))).child(name)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(player) = &view.player {
                            player.set_track(index);
                        }
                        cx.notify();
                    })));
            }
        }
        let controls = div().flex().items_center().gap_3()
            .child(div().id("play").role(Role::Button).aria_label(if self.playing { "Pausar" } else { "Reproducir" }).tab_index(0).cursor_pointer().size(px(38.)).rounded_full().bg(rgb(c.surface))
                .border_1().border_color(rgb(c.line)).hover(|s| s.border_color(rgb(c.accent))).focus_visible(|s| s.border_color(rgb(c.text))).flex().items_center().justify_center()
                .child(icon(if self.playing { "heroicons/pause-solid.svg" } else { "heroicons/play-solid.svg" }, 18., c.text))
                .on_click(cx.listener(|view, _, _, cx| view.toggle(cx))))
            .child(div().text_sm().child(moment_text(self.at)))
            .child(div().text_sm().text_color(rgb(c.muted)).child(format!("/ {}", moment_text(self.length()))))
            .child(div().ml_auto().child(listen));

        let status = self.status.clone();
        div().size_full().p_5().flex().flex_col().gap_4().track_focus(&self.focus).on_key_down(cx.listener(Self::keys))
            .child(top)
            .child(div().flex_1().min_h_0().flex().gap_4()
                .child(div().flex_1().min_w_0().min_h_0().flex().flex_col().gap_4().child(screen).child(controls).child(self.film_strip(c, cx)))
                .child(self.panel(c, cx)))
            .child(div().h(px(16.)).text_xs().text_color(rgb(c.muted)).child(status))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use clips_core::mp4::{Entry, Format, Track};

    #[test]
    fn atlas_clips_a_cut_never_turns_around() {
        let whole = (0, 30 * SECOND);
        assert_eq!(moved(Grip::From, 40 * SECOND, whole, 30 * SECOND), (30 * SECOND - SHORTEST, 30 * SECOND));
        assert_eq!(moved(Grip::Until, -5, (10 * SECOND, 20 * SECOND), 30 * SECOND), (10 * SECOND, 10 * SECOND + SHORTEST));
        assert_eq!(moved(Grip::Until, 99 * SECOND, whole, 30 * SECOND), whole);
        assert_eq!(moved(Grip::Here, 5, whole, 30 * SECOND), whole);
        // a clip shorter than the shortest cut does not go under zero
        assert_eq!(moved(Grip::From, 5, (0, SECOND / 4), SECOND / 4).0, 0);
        assert_eq!((part(5, 10), part(0, 0), part(20, 10)), (0.5, 0.0, 1.0));
    }

    #[gpui::test]
    fn atlas_clips_viewer_draws_every_state(cx: &mut TestAppContext) {
        cx.update(|cx| rf_ui::init(cx, rf_ui::Interface::Workspace));
        cx.update(|cx| rf_app::atlas_look::widgets(&colors(&Theme::default(), true, 0x3B82F6), cx));
        let clip = Clip { path: "C:\\no-existe\\a.mp4".into(), game: "Hades".into(), name: "a".into(), size: 80 << 20, saved: 1, favorite: false };
        let window = cx.add_window(|window, cx| Viewer::new(clip, "C:\\no-existe".into(), Theme::default(), window, cx));
        let draw = |cx: &mut TestAppContext| cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx)).unwrap();
        draw(cx);
        let entry = |second: i64| Entry { offset: 0, size: 1, at: second * SECOND, lasts: SECOND, key: true };
        let sound = |name: &str| Track { format: Format::Aac { rate: 48_000, channels: 2, config: vec![17, 144] }, name: name.into(), entries: vec![entry(0)] };
        let movie = Movie {
            tracks: vec![Track { format: Format::Video { hevc: false, width: 16, height: 9, config: Vec::new() }, name: String::new(), entries: (0..30).map(entry).collect() }, sound("Mezcla"), sound("Chat")],
            length: 30 * SECOND,
        };
        window
            .update(cx, |view, _, cx| {
                view.movie = Some(Arc::new(movie));
                view.until = 30 * SECOND;
                view.volumes = vec![(1, 0), (2, 100)];
                view.by_track = true;
                view.size = 10;
                view.grab(Grip::From, SECOND * 74 / 10, cx);
                // without an exact cut it goes to the key frame
                assert_eq!(view.from, 7 * SECOND);
                view.exact = true;
                view.grab(Grip::From, SECOND * 74 / 10, cx);
                assert_eq!(view.from, SECOND * 74 / 10);
                view.renaming = true;
                view.deleting = true;
                view.status = "algo".into();
            })
            .unwrap();
        draw(cx);
        window.update(cx, |view, _, _| view.busy = Some(Progress::default())).unwrap();
        draw(cx);
    }
}
