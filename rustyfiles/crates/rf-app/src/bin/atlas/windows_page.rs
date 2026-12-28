//! the page of zones and game mode and profiles

use gpui::*;
use rf_app::atlas_decor::{self as decor, profiles, widgets, zones};
use rf_ui::FluentBuilder;

use super::{AtlasHome, appearance::Colors};

/// a small drawing of a layout with the number of each zone
fn sketch(layout: zones::Layout, c: Colors) -> Div {
    let mut screen = div().relative().w(px(112.)).h(px(66.)).rounded(px(6.)).bg(rgb(c.bg)).border_1().border_color(rgb(c.line));
    for (index, &(x, y, width, height)) in layout.parts().iter().enumerate() {
        screen = screen.child(div().absolute().left(relative(x)).top(relative(y)).w(relative(width)).h(relative(height)).p(px(2.))
            .child(div().size_full().rounded(px(3.)).bg(rgb(c.selected)).flex().items_center().justify_center()
                .text_xs().text_color(rgb(c.selected_text)).child(format!("{}", index + 1))));
    }
    screen
}

impl AtlasHome {
    fn change_setup(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut decor::Decor)) {
        change(&mut self.decor);
        if let Err(error) = decor::save(&self.decor) {
            self.status = format!("No se pudo guardar. {error}");
        }
        cx.notify();
    }

    pub(super) fn windows_page(&self, c: Colors, cx: &mut Context<Self>) -> Div {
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
        let note = |text: &'static str| div().text_xs().text_color(rgb(c.muted)).child(text);

        let zones = self.decor.zones;
        let mut layouts = row();
        for (index, (layout, name)) in zones::Layout::SHOWN.into_iter().enumerate() {
            layouts = layouts.child(div().id(("layout", index)).role(Role::Button).aria_label(name).tab_index(0).cursor_pointer()
                .flex().flex_col().items_center().gap_1().p_2().rounded(px(10.)).border_1()
                .border_color(rgb(if zones.layout == layout { c.raw } else { c.line }))
                .focus_visible(|s| s.border_color(rgb(c.text)))
                .child(sketch(layout, c))
                .child(div().text_xs().child(name))
                .on_click(cx.listener(move |view, _, _, cx| view.change_setup(cx, |decor| decor.zones.layout = layout))));
        }
        let arranging = card("Zonas para acomodar ventanas")
            .child(row().child(chip(("zones-on", 0), if zones.enabled { "Activadas".into() } else { "Desactivadas".into() }, zones.enabled)
                .on_click(cx.listener(|view, _, _, cx| view.change_setup(cx, |decor| decor.zones.enabled = !decor.zones.enabled)))))
            .child(layouts)
            .child(self.slider("Separación", 20, zones.gap as i32, (0, 48), format!("{} px", zones.gap), c, cx, |view, value, cx| {
                view.decor.zones.gap = value.max(0) as u32;
                view.save_soon(cx);
            }))
            .child(note("Con la ventana al frente pulsa Ctrl + Alt + Shift y el número de la zona. Las ventanas de administrador no se mueven."));

        let board = self.decor.widgets;
        let mut corners = row();
        for (index, (corner, name)) in widgets::Corner::SHOWN.into_iter().enumerate() {
            corners = corners.child(chip(("corner", index), name.into(), board.corner == corner)
                .on_click(cx.listener(move |view, _, _, cx| view.change_setup(cx, |decor| decor.widgets.corner = corner))));
        }
        let mut desktop = card("Widgets del escritorio").child(row()
            .child(chip(("widget", 0), "Reloj y fecha".into(), board.clock)
                .on_click(cx.listener(|view, _, _, cx| view.change_setup(cx, |decor| decor.widgets.clock = !decor.widgets.clock))))
            .child(chip(("widget", 1), "Estado del equipo".into(), board.system)
                .on_click(cx.listener(|view, _, _, cx| view.change_setup(cx, |decor| decor.widgets.system = !decor.widgets.system))))
            .child(chip(("widget", 2), "Música y sonido".into(), self.decor.music.enabled)
                .on_click(cx.listener(|view, _, _, cx| view.change_setup(cx, |decor| decor.music.enabled = !decor.music.enabled)))));
        if self.decor.music.enabled {
            desktop = desktop
                .child(row()
                    .child(chip(("music", 0), "Barras con la música".into(), self.decor.music.bars)
                        .on_click(cx.listener(|view, _, _, cx| view.change_setup(cx, |decor| decor.music.bars = !decor.music.bars))))
                    .child(chip(("music", 1), "Volver a su sitio".into(), false).on_click(cx.listener(|view, _, _, cx| {
                        // el widget vuelve a la esquina cuando ya no hay un sitio guardado
                        if let Some(path) = rf_app::atlas_widgets::place_path() {
                            let _ = std::fs::remove_file(path);
                        }
                        view.status = "La tarjeta vuelve a la esquina".into();
                        cx.notify();
                    }))))
                .child(note("Muestra lo que esté sonando: Riff, Spotify, YouTube en el navegador, el reproductor de Windows o un juego. Arrastra la tarjeta para colocarla. El color se elige en Apariencia."));
        }
        if board.any() {
            desktop = desktop
                .child(corners)
                .child(self.slider("Margen", 21, board.margin as i32, (0, 400), format!("{} px", board.margin), c, cx, |view, value, cx| {
                    view.decor.widgets.margin = value.max(0) as u32;
                    view.save_soon(cx);
                }))
                .child(self.slider("Fondo", 22, i32::from(board.opacity), (0, 100), format!("{} %", board.opacity), c, cx, |view, value, cx| {
                    view.decor.widgets.opacity = value.clamp(0, 100) as u8;
                    view.save_soon(cx);
                }));
        }

        let game = self.decor.game;
        let playing = card("Modo juego")
            .child(row().child(chip(("game", 0), if game { "Activado".into() } else { "Desactivado".into() }, game)
                .on_click(cx.listener(|view, _, _, cx| view.change_setup(cx, |decor| decor.game = !decor.game)))))
            .child(note("Quita adornos y widgets y suelta los atajos de zonas. A pantalla completa pasa solo, sin activarlo."));

        let mut saved = card("Perfiles");
        for (slot, name) in profiles::NAMES.into_iter().enumerate() {
            let exists = profiles::exists(slot);
            let mut line = row().child(div().w(px(70.)).text_sm().child(name))
                .child(chip(("profile-save", slot), "Guardar lo actual".into(), false).on_click(cx.listener(move |view, _, _, cx| {
                    view.status = match profiles::save(slot, Some(&view.look), &view.decor) {
                        Ok(()) => format!("Perfil {name} guardado"),
                        Err(error) => error,
                    };
                    cx.notify();
                })));
            if exists {
                line = line
                    .child(chip(("profile-use", slot), "Usar".into(), false).on_click(cx.listener(move |view, _, _, cx| view.use_profile(slot, cx))))
                    .child(chip(("profile-drop", slot), "Borrar".into(), false).on_click(cx.listener(move |view, _, _, cx| {
                        if let Err(error) = profiles::remove(slot) {
                            view.status = error;
                        }
                        cx.notify();
                    })));
            }
            saved = saved.child(line.child(note(match slot {
                0 => "Ctrl + Alt + Shift + F1",
                1 => "Ctrl + Alt + Shift + F2",
                _ => "Ctrl + Alt + Shift + F3",
            })));
        }
        let saved = saved.child(note("Un perfil guarda el tema, los adornos, las zonas y el modo juego de este momento."));

        div().flex().flex_col().gap_4().child(desktop).child(arranging).child(playing).child(saved)
            .child(note("Los atajos y los adornos necesitan el Dock de Atlas activo."))
    }

    fn use_profile(&mut self, slot: usize, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { profiles::apply(slot) }).await;
            let _ = this.update(cx, |view, cx| {
                view.status = match result {
                    Ok(()) => format!("Perfil {} aplicado", profiles::NAMES[slot]),
                    Err(error) => error,
                };
                view.decor = decor::load();
                view.look = super::appearance::current();
                cx.notify();
            });
        })
        .detach();
    }
}
