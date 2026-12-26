//! the page of notes (saved while typing)

use gpui::*;
use rf_app::atlas_notes as notes;
use rf_ui::FluentBuilder;
use rf_ui::input::{InputState, Textarea};

use super::{AtlasHome, appearance::Colors, uninstall_page::ask};

fn no_menu(_: &Entity<InputState>, _: Point<Pixels>, _: &mut Window, _: &mut App) {}

impl AtlasHome {
    pub(super) fn load_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = notes::folder() else { return };
        self.note_list = notes::list(&folder);
        let open = self.note.filter(|id| self.note_list.iter().any(|note| note.0 == *id)).or_else(|| self.note_list.first().map(|note| note.0));
        self.open_note(open, window, cx);
    }

    fn open_note(&mut self, id: Option<u32>, window: &mut Window, cx: &mut Context<Self>) {
        // el texto se pone antes de cambiar de nota para no escribirlo en la otra
        self.note = None;
        let text = id.zip(notes::folder()).and_then(|(id, folder)| notes::read(&folder, id));
        let readable = text.is_some();
        self.note_text.update(cx, |state, cx| state.set_value(text.unwrap_or_default(), window, cx));
        self.note = id.filter(|_| readable);
        cx.notify();
    }

    /// called for every change of the text
    pub(super) fn keep_note(&mut self, cx: &mut Context<Self>) {
        let (Some(id), Some(folder)) = (self.note, notes::folder()) else { return };
        let text = self.note_text.read(cx).value().to_string();
        if let Err(error) = notes::write(&folder, id, &text) {
            self.status = format!("No se pudo guardar la nota. {error}");
        }
        if let Some(entry) = self.note_list.iter_mut().find(|note| note.0 == id) {
            entry.1 = notes::title(&text);
        }
        cx.notify();
    }

    fn new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = notes::folder() else { return };
        match notes::create(&folder) {
            Ok(id) => {
                self.note = Some(id);
                self.load_notes(window, cx);
            }
            Err(error) => {
                self.status = error;
                cx.notify();
            }
        }
    }

    fn drop_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.note else { return };
        cx.spawn_in(window, async move |this, cx| {
            if !ask("Borrar nota".into(), "La nota irá a la Papelera. ¿Continuar?".into()).await {
                return;
            }
            let _ = this.update_in(cx, |view, window, cx| {
                let Some(folder) = notes::folder() else { return };
                match notes::remove(&folder, id) {
                    Ok(()) => {
                        view.note = None;
                        view.load_notes(window, cx);
                    }
                    Err(error) => view.status = error,
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn notes_page(&self, c: Colors, cx: &mut Context<Self>) -> Div {
        let chip = |id: (&'static str, usize), label: SharedString, selected: bool| {
            div().id(id).role(Role::Button).aria_label(label.clone()).tab_index(0).cursor_pointer()
                .px_3().py(px(6.)).rounded(px(8.)).border_1().text_sm()
                .border_color(rgb(if selected { c.raw } else { c.line }))
                .when(selected, |d| d.bg(rgb(c.selected)).text_color(rgb(c.selected_text)))
                .focus_visible(|s| s.border_color(rgb(c.text)))
                .child(label)
        };
        let mut tabs = div().flex().flex_wrap().gap_2();
        for (index, (id, title)) in self.note_list.iter().enumerate() {
            let id = *id;
            tabs = tabs.child(chip(("note", index), title.clone().into(), self.note == Some(id))
                .on_click(cx.listener(move |view, _, window, cx| view.open_note(Some(id), window, cx))));
        }
        tabs = tabs.child(chip(("note-new", 0), "Nueva nota".into(), false).on_click(cx.listener(|view, _, window, cx| view.new_note(window, cx))));
        let mut page = div().flex().flex_col().gap_3().child(tabs);
        if self.note.is_none() {
            return page.child(div().text_sm().text_color(rgb(c.muted)).child("Crea una nota y se guarda sola mientras escribes."));
        }
        page = page
            .child(Textarea::dialog(&self.note_text, no_menu, rgb(c.surface).into(), Some(rgb(c.line).into())))
            .child(div().flex().items_center().justify_between()
                .child(div().text_xs().text_color(rgb(c.muted)).child("Se guarda sola en tu carpeta de Atlas."))
                .child(chip(("note-drop", 0), "Borrar nota".into(), false).on_click(cx.listener(|view, _, window, cx| view.drop_note(window, cx)))));
        page
    }
}
