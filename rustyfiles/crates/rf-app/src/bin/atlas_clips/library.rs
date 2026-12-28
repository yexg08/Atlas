//! the window with every clip

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use atlas_runtime::theme::Theme;
use clips_core::library::{self, Clip, size_text};
use clips_core::settings;
use gpui::*;
use rf_app::atlas_clips as recorder;
use rf_app::atlas_look::{Colors, colors, widgets};
use rf_ui::FluentBuilder;
use rf_ui::input::{Input, InputEvent, InputState};

use super::film::{self, Cover, length_text};
use super::viewer::{Closed, Viewer};

pub struct Assets;

macro_rules! icons {
    ($($name:literal),+) => {
        const ICONS: &[(&str, &[u8])] = &[$((concat!("heroicons/", $name, ".svg"), include_bytes!(concat!("../../../../../../branding/heroicons/", $name, ".svg")).as_slice())),+];
    };
}
icons!("film", "star", "star-solid", "magnifying-glass", "arrow-left", "folder-open", "scissors", "speaker-wave", "clipboard-document", "arrow-up-tray", "trash", "pencil-square", "play-solid", "pause-solid", "video-camera");

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match ICONS.iter().find(|(name, _)| *name == path) {
            Some((_, data)) => Ok(Some(Cow::Borrowed(data))),
            None => rf_ui::IconAssets.load(path),
        }
    }
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        rf_ui::IconAssets.list(path)
    }
}

pub fn icons_present() -> bool {
    ICONS.iter().all(|(name, data)| Assets.load(name).ok().flatten().is_some() && data.starts_with(b"<svg"))
}

pub fn icon(name: &'static str, size: f32, color: u32) -> Svg {
    svg().path(name).size(px(size)).flex_shrink_0().text_color(rgb(color))
}

pub fn no_menu(_: &Entity<InputState>, _: Point<Pixels>, _: &mut Window, _: &mut App) {}

#[derive(Clone, Debug, Default, PartialEq)]
enum Shelf {
    #[default]
    All,
    Favorites,
    Game(String),
}

const CARD: f32 = 236.0;
const ROW: f32 = 196.0;
/// covers kept in memory at once
const COVERS: usize = 300;

pub struct Library {
    home: PathBuf,
    clips: Vec<Clip>,
    loaded: bool,
    shelf: Shelf,
    search: Entity<InputState>,
    covers: HashMap<PathBuf, (u64, Cover)>,
    wanted: Vec<Clip>,
    working: bool,
    look: Theme,
    status: String,
    pub viewer: Option<Entity<Viewer>>,
    limit: u64,
}

impl Library {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Buscar por juego o nombre"));
        cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let settings = settings::load();
        let view = Self {
            home: recorder::home(&settings),
            clips: Vec::new(),
            loaded: false,
            shelf: Shelf::All,
            search,
            covers: HashMap::new(),
            wanted: Vec::new(),
            working: false,
            look: atlas_runtime::theme::load().unwrap_or_default(),
            status: String::new(),
            viewer: None,
            limit: u64::from(settings.limit_gb) << 30,
        };
        // the folder is looked at again so new clips show up by themselves
        cx.spawn(async move |this, cx| {
            loop {
                let read = cx.background_executor().spawn(async {
                    let settings = settings::load();
                    let home = recorder::home(&settings);
                    let clips = library::scan(&home);
                    (home, clips, u64::from(settings.limit_gb) << 30, atlas_runtime::theme::load().unwrap_or_default())
                });
                let (home, clips, limit, look) = read.await;
                let alive = this.update(cx, |view, cx| {
                    if !view.loaded || view.clips != clips || view.home != home || view.look != look || view.limit != limit {
                        (view.home, view.clips, view.limit, view.look, view.loaded) = (home, clips, limit, look, true);
                        let there: HashSet<&PathBuf> = view.clips.iter().map(|clip| &clip.path).collect();
                        view.covers.retain(|path, _| there.contains(path));
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
                cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
            }
        })
        .detach();
        cx.background_executor().spawn(async { film::tidy() }).detach();
        view
    }

    fn shown(&self, cx: &App) -> Vec<Clip> {
        let words = self.search.read(cx).value();
        self.clips
            .iter()
            .filter(|clip| match &self.shelf {
                Shelf::All => true,
                Shelf::Favorites => clip.favorite,
                Shelf::Game(game) => clip.game == *game,
            })
            .filter(|clip| library::matches(clip, &words))
            .cloned()
            .collect()
    }

    /// asks for the cover of a clip that is on the screen
    fn want(&mut self, clip: &Clip, cx: &mut Context<Self>) {
        if self.covers.get(&clip.path).is_some_and(|(saved, _)| *saved == clip.saved) || self.wanted.iter().any(|wanted| wanted.path == clip.path) {
            return;
        }
        self.wanted.push(clip.clone());
        if std::mem::replace(&mut self.working, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            // the last one asked for is what the person is looking at
            while let Ok(Some(clip)) = this.update(cx, |view, _| {
                let next = view.wanted.last().cloned();
                view.working = next.is_some();
                next
            }) {
                let asked = clip.clone();
                let cover = cx.background_executor().spawn(async move { film::cover(&asked) }).await;
                let _ = this.update(cx, |view, cx| {
                    view.wanted.retain(|wanted| wanted.path != clip.path);
                    if view.covers.len() >= COVERS
                        && let Some(old) = view.covers.keys().next().cloned()
                        && let Some((_, Cover { picture: Some(picture), .. })) = view.covers.remove(&old)
                    {
                        cx.drop_image(picture, None);
                    }
                    if let Some((_, Cover { picture: Some(picture), .. })) = view.covers.insert(clip.path, (clip.saved, cover)) {
                        cx.drop_image(picture, None);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn open(&mut self, clip: Clip, window: &mut Window, cx: &mut Context<Self>) {
        let (home, look) = (self.home.clone(), self.look);
        let viewer = cx.new(|cx| Viewer::new(clip, home, look, window, cx));
        cx.subscribe(&viewer, |view, _, closed: &Closed, cx| {
            view.viewer = None;
            view.status.clone_from(&closed.0);
            // what changed shows without waiting
            view.clips = library::scan(&view.home);
            cx.notify();
        })
        .detach();
        self.viewer = Some(viewer);
        cx.notify();
    }

    fn star(&mut self, clip: &Clip, cx: &mut Context<Self>) {
        match library::set_favorite(&self.home, &clip.path, !clip.favorite) {
            Ok(()) => {
                if let Some(own) = self.clips.iter_mut().find(|own| own.path == clip.path) {
                    own.favorite = !clip.favorite;
                }
            }
            Err(error) => self.status = format!("No se pudo marcar. {error}"),
        }
        cx.notify();
    }

    fn card(&mut self, clip: Clip, c: Colors, cx: &mut Context<Self>) -> Stateful<Div> {
        self.want(&clip, cx);
        let cover = self.covers.get(&clip.path).map(|(_, cover)| cover.clone());
        let picture = cover.as_ref().and_then(|cover| cover.picture.clone());
        let broken = cover.as_ref().is_some_and(|cover| cover.length.is_none());
        let id = SharedString::from(clip.path.to_string_lossy().into_owned());
        let (opened, starred) = (clip.clone(), clip.clone());
        let frame = div().relative().w(px(CARD)).h(px(CARD * 9.0 / 16.0)).rounded(px(10.)).overflow_hidden().bg(rgb(c.surface)).flex().items_center().justify_center()
            .map(|frame| match picture {
                Some(picture) => frame.child(img(picture).size_full().rounded(px(10.)).object_fit(ObjectFit::Cover)),
                None => frame.child(icon("heroicons/film.svg", 28., c.line)),
            })
            .when_some(cover.and_then(|cover| cover.length), |frame, length| {
                frame.child(div().absolute().right(px(6.)).bottom(px(6.)).px(px(6.)).py(px(1.)).rounded(px(5.)).bg(rgba(0x0000_00B8)).text_color(rgb(0xFF_FFFF)).text_xs().child(length_text(length)))
            })
            .child(
                div().id(SharedString::from(format!("star {id}"))).role(Role::Button).aria_label("Favorito").tab_index(0).absolute().right(px(6.)).top(px(6.)).p(px(5.)).rounded(px(7.)).cursor_pointer()
                    .bg(rgba(if clip.favorite { 0x0000_00B8 } else { 0x0000_0066 }))
                    .hover(|s| s.bg(rgba(0x0000_00D8))).focus_visible(|s| s.bg(rgba(0x0000_00FF)))
                    .child(if clip.favorite { icon("heroicons/star-solid.svg", 15., 0xFB_BF24) } else { icon("heroicons/star.svg", 15., 0xFF_FFFF) })
                    .on_click(cx.listener(move |view, _, _, cx| {
                        cx.stop_propagation();
                        view.star(&starred, cx);
                    })),
            );
        div().id(id).role(Role::Button).aria_label(SharedString::from(clip.name.clone())).tab_index(0).cursor_pointer()
            .w(px(CARD + 8.0)).p(px(3.)).rounded(px(13.)).border_1().border_color(rgb(c.bg))
            .hover(|s| s.border_color(rgb(c.line))).focus_visible(|s| s.border_color(rgb(c.accent)))
            .flex().flex_col().gap(px(5.))
            .child(frame)
            .child(div().px(px(3.)).flex().flex_col()
                .child(div().text_sm().truncate().child(clip.name.clone()))
                .child(div().text_xs().text_color(rgb(c.muted)).truncate().child(if broken { "No se puede abrir".to_string() } else { format!("{} · {}", clip.game, size_text(clip.size)) })))
            .on_click(cx.listener(move |view, _, window, cx| view.open(opened.clone(), window, cx)))
    }

    fn shelves(&self, c: Colors, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut games: BTreeMap<&str, usize> = BTreeMap::new();
        for clip in &self.clips {
            *games.entry(&clip.game).or_default() += 1;
        }
        let favorites = self.clips.iter().filter(|clip| clip.favorite).count();
        let mut list = vec![(Shelf::All, "Todos".to_string(), self.clips.len()), (Shelf::Favorites, "Favoritos".to_string(), favorites)];
        list.extend(games.into_iter().map(|(game, count)| (Shelf::Game(game.into()), game.to_string(), count)));
        let mut nav = div().id("shelves").w(px(212.)).flex_shrink_0().min_h_0().overflow_y_scroll().bg(rgb(c.nav)).p_3().flex().flex_col().gap(px(2.))
            .child(div().flex().items_center().gap_2().px_2().pt_2().pb_4()
                .child(icon("heroicons/film.svg", 22., c.accent))
                .child(div().text_size(px(19.)).font_weight(FontWeight::BOLD).child("Atlas Clips")));
        for (index, (shelf, name, count)) in list.into_iter().enumerate() {
            let selected = self.shelf == shelf;
            nav = nav.child(div().id(("shelf", index)).role(Role::Button).aria_label(SharedString::from(name.clone())).tab_index(0).cursor_pointer()
                .flex().items_center().justify_between().flex_shrink_0().gap_2().px_3().py(px(5.)).rounded(px(8.)).text_sm().border_1()
                .border_color(rgb(if selected { c.selected } else { c.nav })).text_color(rgb(if selected { c.selected_text } else { c.muted }))
                .when(selected, |d| d.bg(rgb(c.selected)).font_weight(FontWeight::SEMIBOLD))
                .when(!selected, |d| d.hover(|s| s.bg(rgb(c.surface))))
                .focus_visible(|s| s.border_color(rgb(c.accent)))
                .child(div().truncate().child(name))
                .child(div().flex_shrink_0().text_xs().child(count.to_string()))
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.shelf = shelf.clone();
                    cx.notify();
                })));
        }
        // how full the library is
        let total = library::total(&self.clips);
        let part = (total as f32 / self.limit.max(1) as f32).min(1.0);
        nav.child(div().mt_auto().px_2().pt_3().flex().flex_col().gap_1()
            .child(div().h(px(4.)).rounded_full().bg(rgb(c.line)).child(div().h_full().rounded_full().bg(rgb(if total > self.limit { 0xFB_BF24 } else { c.raw })).w(relative(part))))
            .child(div().text_xs().text_color(rgb(c.muted)).child(format!("{} de {}", size_text(total), size_text(self.limit)))))
    }
}

impl Render for Library {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = colors(&self.look, rf_win::accent::system_is_dark(), rf_win::accent::color());
        widgets(&c, cx);
        let page = div().size_full().flex().bg(rgb(c.bg)).text_color(rgb(c.text));
        if let Some(viewer) = &self.viewer {
            return page.child(viewer.clone());
        }
        let shown = Arc::new(self.shown(cx));
        // 212 of the shelves and the margins
        let columns = (((f32::from(window.viewport_size().width) - 212.0 - 40.0) / (CARD + 16.0)).floor() as usize).max(1);
        let rows = shown.len().div_ceil(columns);
        let body = div().flex_1().min_w_0().min_h_0().flex().flex_col().gap_4().p_5()
            .child(div().flex().items_center().gap_3()
                .children(rf_app::atlas_clips::logo().map(|logo| img(logo).size(px(30.)).mr_1()))
                .child(icon("heroicons/magnifying-glass.svg", 18., c.muted))
                .child(div().flex_1().max_w(px(420.)).child(Input::new(&self.search, no_menu)))
                .child(div().id("open-folder").role(Role::Button).aria_label("Abrir la carpeta").tab_index(0).cursor_pointer().ml_auto().flex().items_center().gap_2().px_3().py(px(6.)).rounded(px(8.))
                    .border_1().border_color(rgb(c.line)).text_sm().hover(|s| s.border_color(rgb(c.accent))).focus_visible(|s| s.border_color(rgb(c.text)))
                    .child(icon("heroicons/folder-open.svg", 16., c.muted)).child("Abrir la carpeta")
                    .on_click(cx.listener(|view, _, _, cx| {
                        let _ = std::fs::create_dir_all(&view.home);
                        cx.open_with_system(&view.home);
                    }))));
        let body = if shown.is_empty() {
            let key = settings::load().save_key;
            let (title, detail) = if !self.loaded {
                ("Buscando clips…", String::new())
            } else if self.clips.is_empty() {
                ("Todavía no hay clips", format!("Enciende Atlas Clips en el centro de Atlas y pulsa {key} cuando pase algo bueno."))
            } else {
                ("Nada por aquí", "Prueba con otra búsqueda o mira en Todos.".into())
            };
            body.child(div().flex_1().flex().flex_col().items_center().justify_center().gap_2()
                .child(icon("heroicons/video-camera.svg", 40., c.line))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().text_sm().text_color(rgb(c.muted)).child(detail)))
        } else {
            body.child(uniform_list("clips", rows, cx.processor(move |view, range: std::ops::Range<usize>, _, cx| {
                range.map(|row| {
                    let mut line = div().h(px(ROW)).flex().gap(px(8.));
                    for clip in shown.iter().skip(row * columns).take(columns) {
                        line = line.child(view.card(clip.clone(), c, cx));
                    }
                    line
                }).collect::<Vec<_>>()
            })).flex_1().min_h_0())
        };
        let status = self.status.clone();
        page.child(self.shelves(c, cx)).child(body.when(!status.is_empty(), |body| body.child(div().text_xs().text_color(rgb(c.muted)).child(status))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn clip(name: &str, game: &str, favorite: bool) -> Clip {
        Clip { path: format!("C:\\no-existe\\{name}.mp4").into(), game: game.into(), name: name.into(), size: 80 << 20, saved: 1, favorite }
    }

    #[test]
    fn atlas_clips_icons_are_embedded() {
        assert!(icons_present());
    }

    #[gpui::test]
    fn atlas_clips_library_draws_every_state(cx: &mut TestAppContext) {
        cx.update(|cx| rf_ui::init(cx, rf_ui::Interface::Workspace));
        let window = cx.add_window(Library::new);
        let draw = |cx: &mut TestAppContext| cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx)).unwrap();
        draw(cx);
        for shelf in [Shelf::All, Shelf::Favorites, Shelf::Game("Hades".into()), Shelf::Game("Otro".into())] {
            window
                .update(cx, |view, _, cx| {
                    view.loaded = true;
                    view.clips = (0..40).map(|n| clip(&format!("clip {n}"), if n % 2 == 0 { "Hades" } else { "Roblox" }, n % 5 == 0)).collect();
                    view.shelf = shelf;
                    let expected = match &view.shelf {
                        Shelf::All => 40,
                        Shelf::Favorites => 8,
                        Shelf::Game(game) if game == "Hades" => 20,
                        Shelf::Game(_) => 0,
                    };
                    assert_eq!(view.shown(cx).len(), expected);
                    let pixels = image::RgbaImage::from_pixel(16, 9, image::Rgba([10, 20, 30, 255]));
                    let picture = Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])));
                    view.covers.insert(view.clips[0].path.clone(), (1, Cover { picture, length: Some(30.0) }));
                    view.covers.insert(view.clips[1].path.clone(), (1, Cover { picture: None, length: None }));
                    view.status = "Listo".into();
                })
                .unwrap();
            draw(cx);
        }
        // and the viewer over it
        window.update(cx, |view, window, cx| view.open(clip("uno", "Hades", true), window, cx)).unwrap();
        draw(cx);
    }
}
