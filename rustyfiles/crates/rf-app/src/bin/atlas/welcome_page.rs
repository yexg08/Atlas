//! the first screen of a fresh installation

use gpui::*;

use super::{AtlasHome, Section, appearance::Colors};

impl AtlasHome {
    pub(super) fn welcome_page(&self, c: Colors, cx: &mut Context<Self>) -> Div {
        let card = |title: &'static str, about: &'static str| div().flex().flex_col().gap_2().p_4().rounded(px(12.)).bg(rgb(c.surface))
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(div().text_xs().text_color(rgb(c.muted)).child(about));
        let go = |id: (&'static str, usize), label: &'static str, section: Section, cx: &mut Context<Self>| {
            div().id(id).role(Role::Button).aria_label(label).tab_index(0).cursor_pointer()
                .px_3().py(px(6.)).rounded(px(8.)).border_1().border_color(rgb(c.line)).text_sm()
                .hover(|s| s.border_color(rgb(c.accent))).focus_visible(|s| s.border_color(rgb(c.text)))
                .child(label)
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.welcome = false;
                    view.open_section(section, window, cx);
                }))
        };
        div().flex().flex_col().gap_4()
            .child(div().text_sm().text_color(rgb(c.muted)).child("Tres cosas para empezar. Todo viene apagado hasta que lo actives, y se puede cambiar cuando quieras."))
            .child(card("Elige tu estilo", "Colores, modo claro u oscuro y el cristal del Dock.")
                .child(div().flex().child(go(("welcome", 0), "Ir a Apariencia", Section::Appearance, cx))))
            .child(card("Decora tu escritorio", "Imágenes, GIF y mascotas sobre el Dock, y widgets de reloj y estado.")
                .child(div().flex().gap_2().child(go(("welcome", 1), "Ir a Adornos", Section::Decor, cx)).child(go(("welcome", 2), "Ir a Ventanas", Section::Windows, cx))))
            .child(card("Activa lo que uses", "Portapapeles, emojis, vista previa y programas por defecto.")
                .child(div().flex().child(go(("welcome", 3), "Ir a Funciones", Section::Features, cx))))
            .child(div().flex().child(go(("welcome", 4), "Empezar", Section::Home, cx)))
    }
}
