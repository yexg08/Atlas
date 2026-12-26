//! the page where the decorations of the Dock are added and adjusted
//!
//! each change is saved at once and the drawing process picks it up so the Dock is the preview

use gpui::*;
use rf_app::atlas_decor::{self as decor, Anchor, Item};
use rf_ui::FluentBuilder;

use super::{AtlasHome, appearance::Colors};

/// what each bar of the editor changes
#[derive(Clone, Copy)]
enum Field {
    Along,
    Above,
    Width,
    Height,
    Opacity,
    Turn,
    Speed,
}

impl Field {
    const ALL: [Field; 7] = [Self::Along, Self::Above, Self::Width, Self::Height, Self::Opacity, Self::Turn, Self::Speed];

    fn id(self) -> usize {
        self as usize
    }

    fn name(self) -> &'static str {
        match self {
            Self::Along => "Posición X",
            Self::Above => "Altura Y",
            Self::Width => "Ancho",
            Self::Height => "Alto",
            Self::Opacity => "Opacidad",
            Self::Turn => "Giro",
            Self::Speed => "Velocidad",
        }
    }

    fn range(self) -> (i32, i32) {
        match self {
            Self::Along => (0, 100),
            Self::Above => (*decor::HEIGHT_ABOVE.start(), *decor::HEIGHT_ABOVE.end()),
            Self::Width | Self::Height => (*decor::SIDE.start() as i32, *decor::SIDE.end() as i32),
            Self::Opacity => (5, 100),
            // 180 is the same turn as -180 so the bar ends one short
            Self::Turn => (-180, 179),
            Self::Speed => (25, 300),
        }
    }

    fn read(self, item: &Item) -> i32 {
        match self {
            Self::Along => (item.x * 100.0).round() as i32,
            Self::Above => item.y,
            Self::Width => item.width as i32,
            Self::Height => item.height as i32,
            Self::Opacity => i32::from(item.opacity),
            Self::Turn => item.rotation,
            Self::Speed => item.speed as i32,
        }
    }

    fn write(self, item: &mut Item, value: i32) {
        match self {
            Self::Along => item.x = value as f32 / 100.0,
            Self::Above => item.y = value,
            Self::Width => item.resize(Some(value.max(0) as u32), None),
            Self::Height => item.resize(None, Some(value.max(0) as u32)),
            Self::Opacity => item.opacity = value.clamp(0, 100) as u8,
            Self::Turn => item.rotation = value,
            Self::Speed => item.speed = value.max(0) as u32,
        }
    }

    fn text(self, item: &Item) -> String {
        match self {
            Self::Along | Self::Opacity => format!("{} %", self.read(item)),
            Self::Above | Self::Width | Self::Height => format!("{} px", self.read(item)),
            Self::Turn => format!("{}°", item.rotation),
            Self::Speed => format!("{:.2}×", item.speed as f32 / 100.0).replace('.', ","),
        }
    }
}

impl AtlasHome {
    fn save_decor(&mut self, cx: &mut Context<Self>) {
        if let Err(error) = decor::save(&self.decor) {
            self.status = format!("No se pudieron guardar los adornos. {error}");
        }
        cx.notify();
    }

    fn edit_item(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Item)) {
        let Some(id) = self.selected_item else { return };
        let Some(item) = self.decor.items.iter_mut().find(|item| item.id == id) else { return };
        change(item);
        item.clamp();
        self.save_decor(cx);
    }

    /// like `edit_item` but writing at most a dozen times a second while a bar is dragged
    fn drag_item(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Item)) {
        let Some(id) = self.selected_item else { return };
        let Some(item) = self.decor.items.iter_mut().find(|item| item.id == id) else { return };
        let before = item.clone();
        change(item);
        item.clamp();
        if *item == before {
            return;
        }
        cx.notify();
        if std::mem::replace(&mut self.save_waiting, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(80)).await;
            let _ = this.update(cx, |view, cx| {
                view.save_waiting = false;
                view.save_decor(cx);
            });
        })
        .detach();
    }

    fn duplicate_item(&mut self, cx: &mut Context<Self>) {
        let Some(mut copy) = self.decor.items.iter().find(|item| Some(item.id) == self.selected_item).cloned() else { return };
        if self.decor.items.len() >= decor::MOST_ITEMS {
            self.status = "Ya hay demasiados adornos.".into();
            cx.notify();
            return;
        }
        copy.id = self.decor.next_id();
        copy.x = if copy.x > 0.9 { copy.x - 0.1 } else { copy.x + 0.1 };
        self.selected_item = Some(copy.id);
        self.decor.items.push(copy);
        self.save_decor(cx);
    }

    fn remove_item(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.decor.items.iter().position(|item| Some(item.id) == self.selected_item) else { return };
        let removed = self.decor.items.remove(at);
        self.selected_item = self.decor.items.last().map(|item| item.id);
        self.save_decor(cx);
        // the copy of the picture goes once nothing uses it
        if self.decor.items.iter().all(|item| item.file != removed.file) {
            if let Some(folder) = decor::pictures() {
                let _ = std::fs::remove_file(folder.join(removed.file));
            }
        }
    }

    fn add_picture(&mut self, cx: &mut Context<Self>) {
        if self.transferring_config {
            return;
        }
        self.transferring_config = true;
        self.status = "Elige una imagen o un GIF".into();
        cx.notify();
        let (tx, rx) = futures::channel::oneshot::channel();
        rf_win::sta::run(move |owner| {
            use rf_win::dialogs::{Pick, pick};
            let filters = [("Imágenes y GIF", "*.png;*.gif;*.webp;*.jpg;*.jpeg")];
            let _ = tx.send(pick(owner, "Añadir un adorno al Dock", Pick::File { filters: &filters }));
        });
        cx.spawn(async move |this, cx| {
            let result = match rx.await {
                Ok(Some(path)) => Some(cx.background_executor().spawn(async move { decor::import(&path) }).await),
                _ => None,
            };
            let _ = this.update(cx, |view, cx| {
                view.transferring_config = false;
                match result {
                    Some(Ok(mut item)) if view.decor.items.len() < decor::MOST_ITEMS => {
                        item.id = view.decor.next_id();
                        view.selected_item = Some(item.id);
                        view.decor.items.push(item);
                        view.decor.enabled = true;
                        view.status = "Adorno añadido".into();
                        view.save_decor(cx);
                    }
                    Some(Ok(_)) => view.status = "Ya hay demasiados adornos.".into(),
                    Some(Err(message)) => view.status = message,
                    None => view.status = "Operación cancelada.".into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn decor_page(&self, c: Colors, cx: &mut Context<Self>) -> Div {
        let card = |title: &'static str| div().flex().flex_col().gap_3().p_4().rounded(px(12.)).bg(rgb(c.surface))
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(title));
        let chip = |id: (&'static str, usize), label: SharedString, selected: bool| {
            div().id(id).role(Role::Button).aria_label(label.clone()).tab_index(0).cursor_pointer()
                .px_3().py(px(6.)).rounded(px(8.)).border_1().text_sm()
                .border_color(rgb(if selected { c.raw } else { c.line }))
                .when(selected, |d| d.bg(rgb(c.selected)).text_color(rgb(c.selected_text)))
                .focus_visible(|s| s.border_color(rgb(c.text)))
                .child(label)
        };
        let row = || div().flex().flex_wrap().items_center().gap_2();
        let labelled = |label: &'static str| row().child(div().w(px(92.)).flex_shrink_0().text_sm().text_color(rgb(c.muted)).child(label));

        let enabled = self.decor.enabled;
        let mut page = div().flex().flex_col().gap_4().child(
            card("Adornos sobre el Dock").child(
                row()
                    .child(chip(("decor-on", 0), if enabled { "Activados".into() } else { "Desactivados".into() }, enabled)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.decor.enabled = !view.decor.enabled;
                            view.save_decor(cx);
                        })))
                    .child(chip(("decor-add", 0), "Añadir imagen o GIF".into(), false)
                        .on_click(cx.listener(|view, _, _, cx| view.add_picture(cx)))),
            ),
        );
        if self.decor.items.is_empty() {
            return page.child(div().text_sm().text_color(rgb(c.muted)).child(
                "Añade una imagen o un GIF (mejor con fondo transparente) y aparecerá sobre el Dock. Con el Dock abajo.",
            ));
        }

        let mut list = row();
        for item in &self.decor.items {
            let id = item.id;
            let selected = self.selected_item == Some(id);
            let name: SharedString = item.name.clone().into();
            list = list.child(
                div().id(("decor-item", id as usize)).role(Role::Button).aria_label(name.clone()).tab_index(0).cursor_pointer()
                    .flex().flex_col().items_center().gap_1().w(px(86.)).p_2().rounded(px(10.)).border_1()
                    .border_color(rgb(if selected { c.raw } else { c.line }))
                    .when(selected, |d| d.bg(rgb(c.selected)))
                    .focus_visible(|s| s.border_color(rgb(c.text)))
                    .when_some(decor::pictures(), |d, folder| d.child(img(folder.join(&item.file)).size(px(44.)).object_fit(ObjectFit::Contain)))
                    .child(div().w_full().overflow_hidden().whitespace_nowrap().text_ellipsis().text_xs().child(name))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.selected_item = Some(id);
                        cx.notify();
                    })),
            );
        }
        page = page.child(card("Tus adornos").child(list));

        let Some(item) = self.decor.items.iter().find(|item| Some(item.id) == self.selected_item) else {
            return page.child(div().text_sm().text_color(rgb(c.muted)).child("Elige un adorno para ajustarlo."));
        };

        let mut anchors = labelled("Isla");
        for (index, (label, anchor)) in [("Izquierda", Anchor::Left), ("Centro", Anchor::Middle), ("Derecha", Anchor::Right)].into_iter().enumerate() {
            anchors = anchors.child(chip(("anchor", index), label.into(), item.anchor == anchor)
                .on_click(cx.listener(move |view, _, _, cx| view.edit_item(cx, |item| item.anchor = anchor))));
        }

        let mut bars = card("Ajustes").child(anchors);
        for field in Field::ALL {
            let (low, high) = field.range();
            bars = bars.child(self.slider(field.name(), field.id(), field.read(item), (low, high), field.text(item), c, cx, move |view, value, cx| {
                view.drag_item(cx, |item| field.write(item, value));
            }));
        }
        let switches = row()
            .child(chip(("lock", 0), "Mantener proporción".into(), item.lock_ratio)
                .on_click(cx.listener(|view, _, _, cx| view.edit_item(cx, |item| item.lock_ratio = !item.lock_ratio))))
            .child(chip(("flip", 0), "Voltear".into(), item.flip)
                .on_click(cx.listener(|view, _, _, cx| view.edit_item(cx, |item| item.flip = !item.flip))))
            .child(chip(("pause", 0), "En pausa".into(), item.paused)
                .on_click(cx.listener(|view, _, _, cx| view.edit_item(cx, |item| item.paused = !item.paused))));
        let bars = bars.child(switches);

        let id = item.id;
        let actions = row()
            .child(chip(("front", 0), "Traer adelante".into(), false).on_click(cx.listener(move |view, _, _, cx| {
                view.decor.reorder(id, true);
                view.save_decor(cx);
            })))
            .child(chip(("back", 0), "Enviar atrás".into(), false).on_click(cx.listener(move |view, _, _, cx| {
                view.decor.reorder(id, false);
                view.save_decor(cx);
            })))
            .child(chip(("duplicate", 0), "Duplicar".into(), false).on_click(cx.listener(|view, _, _, cx| view.duplicate_item(cx))))
            .child(chip(("reset", 0), "Restablecer".into(), false).on_click(cx.listener(|view, _, _, cx| view.edit_item(cx, Item::reset))))
            .child(chip(("remove", 0), "Quitar".into(), false).on_click(cx.listener(|view, _, _, cx| view.remove_item(cx))));

        page.child(bars)
            .child(actions)
            .child(div().text_xs().text_color(rgb(c.muted)).child(
                "Los cambios se ven al momento en el Dock. Se retiran a pantalla completa y con la sesión bloqueada, y con ahorro de batería se quedan quietos.",
            ))
    }
}
