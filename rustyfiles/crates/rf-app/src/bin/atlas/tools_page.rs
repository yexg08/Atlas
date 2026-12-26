//! the page of small tools (color picker and ruler and the photo viewer)

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::*;
use rf_app::atlas_photo as photo;
use rf_ui::FluentBuilder;

use super::{AtlasHome, appearance::Colors};

/// the most a photo takes on the page (logical pixels)
const SHOWN: (f32, f32) = (520.0, 340.0);
/// how many edits can be undone and the memory they may take
const UNDO: usize = 6;
const UNDO_BYTES: usize = 256 * 1024 * 1024;

pub(super) struct Photo {
    picture: Arc<image::RgbaImage>,
    before: Vec<Arc<image::RgbaImage>>,
    shown: Arc<RenderImage>,
    name: String,
    percent: u32,
    /// selection dragged over the photo (in shown pixels)
    from: Option<(f32, f32)>,
    to: Option<(f32, f32)>,
    dragging: bool,
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

#[cfg(test)]
impl Photo {
    /// a small picture with a selection so the drawing test paints the whole viewer
    pub(super) fn sample() -> Photo {
        let picture = image::RgbaImage::from_pixel(40, 30, image::Rgba([200, 100, 50, 255]));
        Photo {
            shown: preview_of(&picture), picture: Arc::new(picture), before: vec![Arc::new(image::RgbaImage::new(1, 1))], name: "foto".into(),
            percent: 120, from: Some((4.0, 4.0)), to: Some((30.0, 20.0)), dragging: false, bounds: Rc::default(),
        }
    }
}

/// the size of the photo on the page
fn fitted(width: u32, height: u32) -> (f32, f32) {
    let scale = (SHOWN.0 / width as f32).min(SHOWN.1 / height as f32).min(1.0);
    ((width as f32 * scale).max(1.0), (height as f32 * scale).max(1.0))
}

fn preview_of(picture: &image::RgbaImage) -> Arc<RenderImage> {
    let (width, height) = fitted(picture.width(), picture.height());
    let mut small = image::imageops::thumbnail(picture, (width * 2.0) as u32, (height * 2.0) as u32);
    for pixel in small.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(small)]))
}

impl AtlasHome {
    fn open_photo(&mut self, cx: &mut Context<Self>) {
        if self.transferring_config {
            return;
        }
        self.transferring_config = true;
        let (tx, rx) = futures::channel::oneshot::channel();
        rf_win::sta::run(move |owner| {
            use rf_win::dialogs::{Pick, pick};
            let filters = [("Imágenes", "*.png;*.jpg;*.jpeg;*.webp;*.gif;*.bmp")];
            let _ = tx.send(pick(owner, "Abrir una imagen", Pick::File { filters: &filters }));
        });
        cx.spawn(async move |this, cx| {
            let path: Option<PathBuf> = rx.await.ok().flatten();
            let opened = match path {
                Some(path) => {
                    let name = path.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    Some(cx.background_executor().spawn(async move { photo::open(&path).map(|picture| (name, preview_of(&picture), picture)) }).await)
                }
                None => None,
            };
            let _ = this.update(cx, |view, cx| {
                view.transferring_config = false;
                match opened {
                    Some(Ok((name, shown, picture))) => {
                        view.photo = Some(Photo {
                            picture: Arc::new(picture), before: Vec::new(), shown, name, percent: 100,
                            from: None, to: None, dragging: false, bounds: Rc::default(),
                        });
                    }
                    Some(Err(message)) => view.status = message,
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn edit_photo(&mut self, edit: photo::Edit, cx: &mut Context<Self>) {
        let Some(current) = self.photo.as_ref().map(|photo| photo.picture.clone()) else { return };
        if self.transferring_config {
            return;
        }
        self.transferring_config = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (picture, shown) = cx.background_executor().spawn(async move {
                let picture = photo::apply(&current, edit);
                let shown = preview_of(&picture);
                (picture, shown)
            }).await;
            let _ = this.update(cx, |view, cx| {
                view.transferring_config = false;
                if let Some(open) = view.photo.as_mut() {
                    open.before.push(open.picture.clone());
                    // the oldest go first (a very large photo keeps fewer steps)
                    while open.before.len() > UNDO || open.before.iter().map(|picture| picture.as_raw().len()).sum::<usize>() > UNDO_BYTES {
                        open.before.remove(0);
                    }
                    open.picture = Arc::new(picture);
                    open.shown = shown;
                    (open.from, open.to, open.percent) = (None, None, 100);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn undo_photo(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.photo.as_mut()
            && let Some(previous) = open.before.pop()
        {
            open.shown = preview_of(&previous);
            open.picture = previous;
            (open.from, open.to) = (None, None);
            cx.notify();
        }
    }

    fn save_photo(&mut self, cx: &mut Context<Self>) {
        let Some((picture, name)) = self.photo.as_ref().map(|photo| (photo.picture.clone(), photo.name.clone())) else { return };
        if self.transferring_config {
            return;
        }
        self.transferring_config = true;
        let (tx, rx) = futures::channel::oneshot::channel();
        rf_win::sta::run(move |owner| {
            use rf_win::dialogs::{Pick, pick};
            let filters = [("PNG", "*.png"), ("JPEG", "*.jpg"), ("WEBP", "*.webp")];
            let suggested = format!("{name} editada.png");
            let _ = tx.send(pick(owner, "Guardar imagen como", Pick::Save { filters: &filters, default_name: &suggested }));
        });
        cx.spawn(async move |this, cx| {
            let result = match rx.await.ok().flatten() {
                Some(path) => Some(cx.background_executor().spawn(async move { photo::save(&picture, &path) }).await),
                None => None,
            };
            let _ = this.update(cx, |view, cx| {
                view.transferring_config = false;
                if let Some(result) = result {
                    view.status = result.map_or_else(|message| message, |()| "Imagen guardada.".into());
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn drag_photo(&mut self, position: Point<Pixels>, start: bool, cx: &mut Context<Self>) {
        let Some(open) = self.photo.as_mut() else { return };
        let bounds = open.bounds.get();
        let at = (f32::from(position.x - bounds.left()), f32::from(position.y - bounds.top()));
        if start {
            (open.from, open.to, open.dragging) = (Some(at), Some(at), true);
        } else if open.dragging {
            open.to = Some(at);
        }
        cx.notify();
    }

    fn selection(&self) -> Option<(u32, u32, u32, u32)> {
        let open = self.photo.as_ref()?;
        let shown = fitted(open.picture.width(), open.picture.height());
        photo::selected(open.picture.dimensions(), shown, open.from?, open.to?)
    }

    #[cfg(windows)]
    fn pick_color(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // la ventana del centro se aparta para que no salga en la captura
        window.minimize_window();
        let center = window.window_handle();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(350)).await;
            let result = cx.update(|cx| super::overlay::open(center, cx));
            let _ = this.update(cx, |view, cx| {
                if let Err(message) = result {
                    view.status = message;
                    let _ = center.update(cx, |_, window, _| window.activate_window());
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn tools_page(&self, c: Colors, cx: &mut Context<Self>) -> Div {
        let card = |title: &'static str| div().flex().flex_col().gap_3().p_4().rounded(px(12.)).bg(rgb(c.surface))
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(title));
        let chip = |id: (&'static str, usize), label: SharedString| {
            div().id(id).role(Role::Button).aria_label(label.clone()).tab_index(0).cursor_pointer()
                .px_3().py(px(6.)).rounded(px(8.)).border_1().border_color(rgb(c.line)).text_sm()
                .hover(|s| s.border_color(rgb(c.accent))).focus_visible(|s| s.border_color(rgb(c.text)))
                .child(label)
        };
        let row = || div().flex().flex_wrap().items_center().gap_2();
        let note = |text: String| div().text_xs().text_color(rgb(c.muted)).child(text);

        let picker = card("Cuentagotas y regla")
            .child(row().child(chip(("picker", 0), "Usar sobre la pantalla".into()).on_click(cx.listener(|view, _, window, cx| {
                #[cfg(windows)]
                view.pick_color(window, cx);
            }))))
            .child(note("Un clic copia el color. Arrastrando mides en píxeles y se copia la medida. Escape o clic derecho para salir.".into()));

        let mut viewer = card("Visor de fotos").child(row().child(chip(("photo-open", 0), "Abrir una imagen".into())
            .on_click(cx.listener(|view, _, _, cx| view.open_photo(cx)))));
        if let Some(open) = &self.photo {
            let (width, height) = fitted(open.picture.width(), open.picture.height());
            let selection = open.from.zip(open.to);
            let seen = open.bounds.clone();
            let image = div().id("photo").relative().w(px(width)).h(px(height)).flex_shrink_0().cursor(CursorStyle::Crosshair)
                .child(img(open.shown.clone()).absolute().size_full())
                .child(canvas(move |bounds, _, _| seen.set(bounds), |_, _, _, _| {}).absolute().size_full())
                .when_some(selection, |d, (from, to)| {
                    d.child(div().absolute().left(px(from.0.min(to.0))).top(px(from.1.min(to.1)))
                        .w(px((from.0 - to.0).abs())).h(px((from.1 - to.1).abs()))
                        .border_1().border_color(rgb(c.raw)).bg(rgba((c.raw << 8) | 0x33)))
                })
                .on_mouse_down(MouseButton::Left, cx.listener(|view, event: &MouseDownEvent, _, cx| view.drag_photo(event.position, true, cx)))
                .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
                    if event.pressed_button == Some(MouseButton::Left) {
                        view.drag_photo(event.position, false, cx);
                    }
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(|view, _: &MouseUpEvent, _, cx| {
                    if let Some(open) = view.photo.as_mut() {
                        open.dragging = false;
                    }
                    cx.notify();
                }));
            let mut edits = row();
            for (index, (label, edit)) in [("Girar a la izquierda", photo::Edit::TurnLeft), ("Girar a la derecha", photo::Edit::TurnRight), ("Voltear horizontal", photo::Edit::FlipAcross), ("Voltear vertical", photo::Edit::FlipDown)].into_iter().enumerate() {
                edits = edits.child(chip(("photo-edit", index), label.into()).on_click(cx.listener(move |view, _, _, cx| view.edit_photo(edit, cx))));
            }
            if let Some((left, top, wide, tall)) = self.selection() {
                edits = edits.child(chip(("photo-crop", 0), format!("Recortar a {wide} × {tall}").into())
                    .on_click(cx.listener(move |view, _, _, cx| view.edit_photo(photo::Edit::Crop(left, top, wide, tall), cx))));
            }
            let percent = open.percent;
            viewer = viewer
                .child(div().flex().justify_center().child(image))
                .child(note(format!("{}  {} × {} px. Arrastra sobre la foto para recortar.", open.name, open.picture.width(), open.picture.height())))
                .child(edits)
                .child(self.slider("Escala", 30, percent as i32, (10, 200), format!("{percent} %"), c, cx, |view, value, cx| {
                    if let Some(open) = view.photo.as_mut() {
                        open.percent = value.max(10) as u32;
                        cx.notify();
                    }
                }))
                .child(row()
                    .when(percent != 100, |d| d.child(chip(("photo-resize", 0), "Aplicar tamaño".into())
                        .on_click(cx.listener(move |view, _, _, cx| view.edit_photo(photo::Edit::Resize(percent), cx)))))
                    .when(!open.before.is_empty(), |d| d.child(chip(("photo-undo", 0), "Deshacer".into())
                        .on_click(cx.listener(|view, _, _, cx| view.undo_photo(cx)))))
                    .child(chip(("photo-save", 0), "Guardar como".into()).on_click(cx.listener(|view, _, _, cx| view.save_photo(cx)))))
                .child(note("La foto original no se toca.".into()));
        }
        let recorder = card("Grabar la pantalla")
            .child(row().child(chip(("record", 0), "Abrir hypersnip".into()).on_click(cx.listener(|view, _, _, cx| {
                if let Err(message) = rf_app::atlas_defaults::open_snip() {
                    view.status = message;
                    cx.notify();
                }
            }))))
            .child(note("En su barra elige GIF y el área: graba de 3 a 30 segundos, sin sonido. Video con sonido todavía no.".into()));
        div().flex().flex_col().gap_4().child(picker).child(recorder).child(viewer)
    }
}
