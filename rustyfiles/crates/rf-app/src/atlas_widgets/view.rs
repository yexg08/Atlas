//! the Spotify card (what is drawn and the loop that keeps it up to date)

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use gpui::{
    App, AppContext as _, Bounds, Context, Div, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ParentElement as _, Render, RenderImage, SharedString, Styled, StyledImage as _,
    Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, div, img, linear_color_stop, linear_gradient, point, px,
    relative, rgb, rgba, size, svg,
};
use rf_win::glass::{GlassOptions, GlassState};
use rf_win::sysstatus::media::{self, Media, MediaSnapshot, Transport};

use super::{Bars, CARD, Look, RADIUS, accent_of, keep_inside, keep_looking, parse_place, place_path, window};
use crate::atlas_decor::render::Rect;
use crate::glass_watch::{Act, Machine};

/// the progress bar sits here from the left edge and is this long (the click on it is measured with these)
const TRACK_LEFT: f32 = 60.0;
const TRACK_WIDTH: f32 = 240.0;

pub struct Card {
    media: Option<Media>,
    hwnd: isize,
    snapshot: MediaSnapshot,
    /// times the media card was turned while looking for Spotify
    turns: usize,
    /// picture number and picture and its color
    cover: Option<(u64, Arc<RenderImage>, u32)>,
    look: Look,
    /// the glass is really on the screen (until then the card paints its own fill)
    glass: bool,
    show_bars: bool,
    bars: Bars,
}

impl Card {
    pub fn new() -> Self {
        Self { media: None, hwnd: 0, snapshot: MediaSnapshot::default(), turns: 0, cover: None, look: Look::Glass, glass: false, show_bars: true, bars: Bars::default() }
    }

    fn spotify(&self) -> Option<&media::MediaSession> {
        self.snapshot.session.as_ref().filter(|session| session.app == "Spotify")
    }

    fn playing(&self) -> bool {
        self.spotify().is_some_and(|session| session.playing)
    }

    /// takes a new reading of the players
    fn show(&mut self, snapshot: MediaSnapshot, cx: &mut Context<Self>) {
        if snapshot.sources != self.snapshot.sources {
            self.turns = 0;
        }
        self.snapshot = snapshot;
        let shown = self.snapshot.session.as_ref().map(|session| session.app.as_str());
        if shown == Some("Spotify") {
            self.turns = 0;
        } else if keep_looking(shown, self.snapshot.sources, self.turns) {
            self.turns += 1;
            if let Some(media) = &self.media {
                media.next_source();
            }
        }
        let art = self.spotify().and_then(|session| session.artwork.clone());
        if art.as_ref().map(|art| art.id) != self.cover.as_ref().map(|cover| cover.0) {
            let next = art.and_then(|art| {
                let pixels = image::RgbaImage::from_raw(art.size, art.size, art.bgra.clone())?;
                Some((art.id, Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])), accent_of(&art.bgra)))
            });
            if let Some((_, old, _)) = std::mem::replace(&mut self.cover, next) {
                cx.drop_image(old, None);
            }
        }
        cx.notify();
    }

    fn command(&self, transport: Transport) {
        if let Some(media) = &self.media {
            media.transport(transport);
        }
    }

    fn seek_to(&self, x: f32) {
        let (Some(media), Some(timeline)) = (&self.media, self.snapshot.timeline) else { return };
        if self.spotify().is_some_and(|session| session.can_seek) {
            let fraction = ((x - TRACK_LEFT) / TRACK_WIDTH).clamp(0.0, 1.0);
            media.seek((timeline.duration_ms as f64 * f64::from(fraction)) as u64);
        }
    }

    /// moves the window with the pointer until the button is let go
    fn drag(&self, cx: &mut Context<Self>) {
        let hwnd = self.hwnd;
        if hwnd == 0 {
            return;
        }
        cx.spawn(async move |_, cx| {
            let from = window::pointer();
            let start = window::bounds(hwnd);
            let mut moved = false;
            while window::pressed() {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let now = window::pointer();
                let at = (start.x + now.0 - from.0, start.y + now.1 - from.1);
                moved |= at != (start.x, start.y);
                if moved {
                    window::move_to(hwnd, at);
                }
            }
            if moved {
                let area = window::bounds(hwnd);
                let at = keep_inside((area.x, area.y), (area.width, area.height), window::work_area(Some(area)));
                window::move_to(hwnd, at);
                if let Some(path) = place_path() {
                    let _ = std::fs::write(path, format!("{} {}", at.0, at.1));
                }
            }
        })
        .detach();
    }

    fn ink(&self) -> u32 {
        match self.look {
            Look::Painted(paint) => paint.ink,
            Look::Glass => 0xFF_FFFF,
        }
    }

    /// the ink with an opacity from 0 to 255
    fn faded(&self, alpha: u32) -> gpui::Rgba {
        rgba((self.ink() << 8) | alpha)
    }

    fn bar_color(&self) -> u32 {
        let accent = self.cover.as_ref().map_or(self.ink(), |cover| cover.2);
        match self.look {
            // over a painted card the color of the cover leans to the ink so it never gets lost
            Look::Painted(paint) => atlas_runtime::theme::mix(accent, paint.ink, 0.35),
            Look::Glass => accent,
        }
    }

    fn backdrop(&self) -> Div {
        let base = div().size_full().relative().overflow_hidden().rounded(px(RADIUS)).text_color(rgb(self.ink()));
        match self.look {
            Look::Painted(paint) => base.bg(linear_gradient(180.0, linear_color_stop(rgb(paint.top), 0.0), linear_color_stop(rgb(paint.bottom), 1.0))),
            // a veil keeps the text readable over a bright picture and a solid fill stands in while there is no glass
            Look::Glass => base.bg(rgba(if self.glass { 0x0000_0033 } else { 0x1619_1FE6 })).border_1().border_color(rgba(0xFFFF_FF26)),
        }
    }

    fn equalizer(&self) -> Div {
        let color = self.bar_color() << 8;
        let mut row = div().absolute().left(px(18.0)).right(px(18.0)).bottom(px(8.0)).h(px(84.0)).flex().items_end().gap(px(2.0));
        for (height, cap) in self.bars.height.iter().zip(self.bars.cap) {
            row = row.child(
                div()
                    .flex_1()
                    .h_full()
                    .relative()
                    .child(div().absolute().left_0().right_0().bottom_0().h(relative(height * 0.92)).bg(rgba(color | 0x55)))
                    .when_some((cap > 0.0).then_some(cap), |column, cap| column.child(div().absolute().left_0().right_0().bottom(relative(cap * 0.92)).h(px(2.0)).bg(rgba(color | 0xB0)))),
            );
        }
        row
    }

    fn button(&self, icon: &'static str, label: &'static str, side: f32, glyph: f32, enabled: bool, transport: Transport, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(label)
            .size(px(side))
            .rounded(px(side / 2.0))
            .flex()
            .items_center()
            .justify_center()
            .when(transport == Transport::PlayPause, |button| button.bg(self.faded(0x26)))
            .when(enabled, |button| button.cursor_pointer().hover(|button| button.bg(self.faded(0x33))))
            .child(svg().path(icon).size(px(glyph)).text_color(self.faded(if enabled { 0xFF } else { 0x55 })))
            // on the way down so the card does not take the press as the start of a drag
            .on_mouse_down(MouseButton::Left, cx.listener(move |card, _, _, cx| {
                cx.stop_propagation();
                if enabled {
                    card.command(transport);
                }
            }))
    }

    fn cover_box(&self) -> Div {
        let frame = div().absolute().left(px(16.0)).top(px(16.0)).size(px(96.0)).rounded(px(14.0)).overflow_hidden();
        match &self.cover {
            Some((_, picture, _)) => frame.child(img(picture.clone()).size_full().rounded(px(14.0)).object_fit(gpui::ObjectFit::Cover)),
            None => frame.bg(self.faded(0x1F)).flex().items_center().justify_center().child(svg().path("musical-note").size(px(34.0)).text_color(self.faded(0xB0))),
        }
    }

    fn line(&self, top: f32, height: f32, text: impl Into<SharedString>) -> Div {
        div().absolute().left(px(128.0)).top(px(top)).w(px(216.0)).h(px(height)).truncate().child(text.into())
    }

    fn progress(&self, cx: &mut Context<Self>) -> Option<Div> {
        let timeline = self.snapshot.timeline?;
        let session = self.spotify()?;
        let now = Instant::now();
        let fraction = timeline.fraction_at(now, session.playing);
        let time = |left: f32, value: u64| div().absolute().left(px(left)).top(px(128.0)).w(px(40.0)).text_size(px(11.0)).text_color(self.faded(0xB8)).child(media::clock(value));
        Some(
            div()
                .absolute()
                .size_full()
                .child(time(16.0, timeline.position_at(now, session.playing)))
                .child(time(TRACK_LEFT + TRACK_WIDTH + 10.0, timeline.duration_ms))
                .child(
                    // taller than the line so it is easy to hit
                    div()
                        .absolute()
                        .left(px(TRACK_LEFT))
                        .top(px(127.0))
                        .w(px(TRACK_WIDTH))
                        .h(px(16.0))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .child(div().w_full().h(px(4.0)).rounded(px(2.0)).bg(self.faded(0x38)).child(div().h_full().w(relative(fraction)).rounded(px(2.0)).bg(rgb(self.ink()))))
                        .on_mouse_down(MouseButton::Left, cx.listener(|card, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            card.seek_to(f32::from(event.position.x));
                        })),
                ),
        )
    }
}

use rf_ui::FluentBuilder as _;

impl Render for Card {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session = self.spotify().cloned();
        let mut card = self.backdrop().on_mouse_down(MouseButton::Left, cx.listener(|card, _, _, cx| card.drag(cx)));
        if self.show_bars && !self.bars.is_flat() {
            card = card.child(self.equalizer());
        }
        card = card.child(self.cover_box());
        match session {
            Some(session) => {
                let title = if session.title.is_empty() { "Sin título".to_string() } else { session.title.clone() };
                card = card
                    .child(self.line(18.0, 22.0, title).text_size(px(15.0)).font_weight(gpui::FontWeight::SEMIBOLD))
                    .child(self.line(41.0, 20.0, session.artist.clone()).text_size(px(13.0)).text_color(self.faded(0xB8)))
                    .child(
                        div()
                            .absolute()
                            .left(px(128.0))
                            .top(px(70.0))
                            .w(px(216.0))
                            .h(px(44.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(18.0))
                            .child(self.button("backward", "Anterior", 34.0, 18.0, session.can_previous, Transport::Previous, cx))
                            .child(self.button(if session.playing { "pause" } else { "play" }, "Reproducir o pausar", 44.0, 20.0, session.can_toggle, Transport::PlayPause, cx))
                            .child(self.button("forward", "Siguiente", 34.0, 18.0, session.can_next, Transport::Next, cx)),
                    )
                    .children(self.progress(cx));
            }
            None => {
                card = card
                    .child(self.line(24.0, 22.0, "Spotify no está sonando").text_size(px(15.0)).font_weight(gpui::FontWeight::SEMIBOLD))
                    .child(self.line(47.0, 20.0, "Pon una canción y aparece aquí").text_size(px(13.0)).text_color(self.faded(0xB8)))
                    .child(
                        div()
                            .id("Abrir Spotify")
                            .absolute()
                            .left(px(128.0))
                            .top(px(80.0))
                            .px(px(14.0))
                            .py(px(6.0))
                            .rounded(px(16.0))
                            .text_size(px(13.0))
                            .bg(self.faded(0x26))
                            .cursor_pointer()
                            .hover(|button| button.bg(self.faded(0x40)))
                            .child("Abrir Spotify")
                            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                                cx.stop_propagation();
                                cx.open_url("spotify:");
                            })),
                    );
            }
        }
        card
    }
}

fn now_ms(started: Instant) -> u64 {
    started.elapsed().as_millis() as u64
}

fn attach(hwnd: isize, scale: f32) -> bool {
    rf_win::glass::attach_with(hwnd, GlassOptions { radius_px: Some(RADIUS * scale), cut_corners: true, ..GlassOptions::window(true) })
}

/// opens the card and keeps it up to date until the Dock ends or the widget is turned off
pub fn open(dock: u32, cx: &mut App) {
    let Some(parent) = window::Parent::open(dock) else {
        cx.quit();
        return;
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.0), px(0.0)), size(px(CARD.0), px(CARD.1))))),
        window_min_size: Some(size(px(1.0), px(1.0))),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let Ok(card) = cx.open_window_sync(options, |_, cx| cx.new(|_| Card::new())) else {
        cx.quit();
        return;
    };
    let Ok((hwnd, scale)) = card.update(cx, |_, window, _| (crate::look::window::hwnd_of(window), window.scale_factor())) else {
        cx.quit();
        return;
    };
    follow_players(card, cx);
    follow_the_moment(card, parent, dock, hwnd, scale, cx);
}

fn follow_players(card: WindowHandle<Card>, cx: &mut App) {
    let (send, mut readings) = futures::channel::mpsc::unbounded::<MediaSnapshot>();
    let players = media::subscribe(move |snapshot| {
        let _ = send.unbounded_send(snapshot.clone());
    });
    let _ = card.update(cx, |card, _, _| card.media = Some(players));
    cx.spawn(async move |cx| {
        while let Some(snapshot) = readings.next().await {
            if card.update(cx, |card, _, cx| card.show(snapshot, cx)).is_err() {
                break;
            }
        }
    })
    .detach();
}

fn follow_the_moment(card: WindowHandle<Card>, parent: window::Parent, dock: u32, hwnd: isize, scale: f32, cx: &mut App) {
    let listening = Arc::new(AtomicBool::new(false));
    let level = Arc::new(AtomicU32::new(0));
    rf_win::atlas_meter::follow("Spotify.exe", listening.clone(), level.clone());
    cx.spawn(async move |cx| {
        window::prepare(hwnd);
        let extent = ((CARD.0 * scale) as i32, (CARD.1 * scale) as i32);
        let saved = place_path().and_then(|path| std::fs::read_to_string(path).ok()).and_then(|text| parse_place(&text));
        let work = window::work_area(saved.map(|(x, y)| Rect { x, y, width: extent.0, height: extent.1 }));
        let margin = (32.0 * scale) as i32;
        let wanted = saved.unwrap_or((work.x + work.width - extent.0 - margin, work.y + work.height - extent.1 - margin));
        // (the corner is kept for when the person sends the card back)
        window::move_to(hwnd, keep_inside(wanted, extent, work));
        let _ = card.update(cx, |card, _, _| card.hwnd = hwnd);

        let started = Instant::now();
        let mut glass: Option<Machine> = None;
        let mut checked: Option<Instant> = None;
        let mut redrawn = Instant::now();
        let (mut look, mut show_bars, mut exposed, mut saver, mut animating) = (Look::Glass, true, false, false, false);
        let corner = (work.x + work.width - extent.0 - margin, work.y + work.height - extent.1 - margin);
        let mut had_place = saved.is_some();
        loop {
            cx.background_executor().timer(Duration::from_millis(if animating { 33 } else { 200 })).await;
            if !parent.alive() {
                break;
            }
            if checked.is_none_or(|at| at.elapsed() >= Duration::from_secs(1)) {
                checked = Some(Instant::now());
                let decor = crate::atlas_decor::load();
                if !crate::atlas_decor::music_wanted(&decor) {
                    break;
                }
                show_bars = decor.music.bars;
                // the control center forgets the saved place to send the card back
                let has_place = place_path().is_some_and(|path| path.is_file());
                if had_place && !has_place {
                    window::move_to(hwnd, corner);
                }
                had_place = has_place;
                look = super::look(atlas_runtime::theme::load().as_ref());
                window::settle(hwnd, dock);
                exposed = window::exposed(hwnd);
                saver = crate::atlas_decor::layer::saving_power();
            }
            // the glass is attached and let go outside an update of the app as the Dock does
            if look == Look::Glass {
                match glass.as_mut() {
                    None => {
                        let mut machine = Machine::default();
                        if !attach(hwnd, scale) {
                            machine.attach_failed(now_ms(started));
                        }
                        glass = Some(machine);
                    }
                    Some(machine) => match machine.observe(&rf_win::glass::state(hwnd), now_ms(started)) {
                        Act::Nothing => {}
                        Act::GiveUp(why) => {
                            log::warn!("atlas widgets: no glass ({why})");
                            rf_win::glass::detach(hwnd);
                        }
                        Act::Retry => {
                            if !attach(hwnd, scale) {
                                machine.attach_failed(now_ms(started));
                            }
                        }
                    },
                }
            } else if glass.take().is_some() {
                rf_win::glass::detach(hwnd);
            }
            let running = glass.as_ref().is_some_and(|machine| !machine.fallback()) && !matches!(rf_win::glass::state(hwnd), GlassState::Off);
            let heard = f32::from_bits(level.load(Ordering::Relaxed));
            let updated = card.update(cx, |card, _, cx| {
                let mut changed = card.look != look || card.glass != running || card.show_bars != show_bars;
                (card.look, card.glass, card.show_bars) = (look, running, show_bars);
                let playing = card.playing();
                let moving = playing && exposed && show_bars && !saver;
                if moving || !card.bars.is_flat() {
                    card.bars.step(if moving { heard } else { 0.0 });
                    changed = true;
                }
                // the time of the song moves on by itself
                if playing && exposed && redrawn.elapsed() >= Duration::from_millis(500) {
                    changed = true;
                }
                if changed {
                    cx.notify();
                }
                (moving, changed, moving || !card.bars.is_flat())
            });
            let Ok((listen, drawn, busy)) = updated else { break };
            listening.store(listen, Ordering::Relaxed);
            animating = busy;
            if drawn {
                redrawn = Instant::now();
            }
        }
        listening.store(false, Ordering::Relaxed);
        cx.update(|cx| cx.quit());
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rf_win::sysstatus::media::{Artwork, MediaSession, Timeline};

    fn reading(playing: bool, app: &str, art: bool) -> MediaSnapshot {
        let artwork = art.then(|| Arc::new(Artwork { size: 2, bgra: vec![200; 16], id: 7 }));
        let session = MediaSession {
            app: app.into(), title: "Una canción con un nombre muy largo que no cabe en la tarjeta".into(), artist: "Artista".into(),
            playing, can_previous: true, can_next: true, can_toggle: true, can_seek: true, artwork,
        };
        let timeline = Timeline { duration_ms: 200_000, position_ms: 60_000, at: Instant::now() };
        MediaSnapshot { available: true, session: Some(session), timeline: Some(timeline), sources: 1, source: 0, aumid: "Spotify.exe".into() }
    }

    #[gpui::test]
    fn atlas_widgets_card_draws_every_state(cx: &mut gpui::TestAppContext) {
        let painted = super::super::look(Some(&atlas_runtime::theme::Theme { surface: atlas_runtime::theme::Surface::Gradient, ..Default::default() }));
        let window = cx.add_window(|_, _| Card::new());
        for look in [Look::Glass, painted] {
            for glass in [false, true] {
                for snapshot in [MediaSnapshot::default(), reading(true, "Spotify", false), reading(false, "Spotify", true), reading(true, "Chrome", true)] {
                    window
                        .update(cx, |card, _, cx| {
                            card.look = look;
                            card.glass = glass;
                            card.show(snapshot, cx);
                            for _ in 0..8 {
                                card.bars.step(0.6);
                            }
                        })
                        .unwrap();
                    cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx)).unwrap();
                }
            }
        }
        window
            .update(cx, |card, _, _| {
                // another player is never shown as Spotify
                assert!(card.spotify().is_none() && !card.playing());
            })
            .unwrap();
    }
}
