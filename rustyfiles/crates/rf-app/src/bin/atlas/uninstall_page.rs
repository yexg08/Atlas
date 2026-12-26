//! the page that removes installed programs

use std::path::PathBuf;

use gpui::*;
use rf_app::atlas_uninstall::{self as uninstall, Program};
use rf_ui::FluentBuilder;
use rf_ui::input::Input;

use super::{AtlasHome, appearance::Colors};

/// a yes or no question of Windows with no as the default
pub(super) async fn ask(title: String, text: String) -> bool {
    let (tx, rx) = futures::channel::oneshot::channel();
    rf_win::sta::run(move |owner| {
        use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_YESNO, MessageBoxW};
        use windows::core::PCWSTR;
        let wide = |text: &str| text.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let (title, text) = (wide(&title), wide(&text));
        let answer = unsafe { MessageBoxW(Some(owner), PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) };
        let _ = tx.send(answer == IDYES);
    });
    rx.await.unwrap_or(false)
}

fn size_text(kilobytes: u32) -> String {
    match kilobytes {
        0 => String::new(),
        k if k < 1024 * 1024 => format!("{:.0} MB", f64::from(k) / 1024.0),
        k => format!("{:.1} GB", f64::from(k) / (1024.0 * 1024.0)).replace('.', ","),
    }
}

impl AtlasHome {
    pub(super) fn load_programs(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let programs = cx.background_executor().spawn(async { uninstall::installed() }).await;
            let _ = this.update(cx, |view, cx| {
                view.programs = Some(programs);
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_program(&mut self, program: Program, cx: &mut Context<Self>) {
        if self.transferring_config || self.removing.is_some() {
            return;
        }
        self.removing = Some(program.name.clone());
        self.leftover = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let question = if program.package.is_some() {
                format!("Se quitará la app «{}» de tu usuario. ¿Continuar?", program.name)
            } else {
                format!("Se abrirá el desinstalador de «{}». ¿Continuar?", program.name)
            };
            if !ask("Desinstalar".into(), question).await {
                let _ = this.update(cx, |view, cx| {
                    view.removing = None;
                    view.status = "Operación cancelada.".into();
                    cx.notify();
                });
                return;
            }
            let (launch, package) = (program.launch.clone(), program.package.clone());
            let started = cx.background_executor().spawn(async move {
                match package {
                    Some(full_name) => uninstall::remove_app(&full_name),
                    None => uninstall::uninstall(&launch),
                }
            });
            if let Err(message) = started.await {
                let _ = this.update(cx, |view, cx| {
                    view.removing = None;
                    view.status = message;
                    cx.notify();
                });
                return;
            }
            let _ = this.update(cx, |view, cx| {
                view.status = format!("Sigue los pasos del desinstalador de {}.", program.name);
                cx.notify();
            });
            // many uninstallers hand over to a copy and end so the registry is what tells
            for _ in 0..300 {
                cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
                if this.read_with(cx, |view, _| view.removing.is_none()).unwrap_or(true) {
                    return;
                }
                let asked = program.clone();
                if cx.background_executor().spawn(async move { uninstall::present(&asked) }).await {
                    continue;
                }
                let now = cx.background_executor().spawn(async { uninstall::installed() }).await;
                let left = uninstall::leftover(&program, &now);
                let _ = this.update(cx, |view, cx| {
                    view.removing = None;
                    view.programs = Some(now);
                    view.leftover = left.map(|folder| (program.name.clone(), folder));
                    view.status = format!("{} se desinstaló.", program.name);
                    cx.notify();
                });
                return;
            }
            let _ = this.update(cx, |view, cx| {
                view.removing = None;
                view.status = "El programa sigue instalado.".into();
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_leftover(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let question = format!("Se moverá a la Papelera la carpeta completa:\n\n{}\n\n¿Continuar?", folder.display());
            if !ask("Mover restos a la Papelera".into(), question).await {
                return;
            }
            let result = cx.background_executor().spawn(async move { uninstall::recycle_leftover(&folder) }).await;
            let _ = this.update(cx, |view, cx| {
                view.status = match result {
                    Ok(()) => {
                        view.leftover = None;
                        "La carpeta está en la Papelera.".into()
                    }
                    Err(message) => message,
                };
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn uninstall_page(&self, c: Colors, cx: &mut Context<Self>) -> Div {
        let button = |id: (&'static str, usize), label: SharedString| {
            div().id(id).role(Role::Button).aria_label(label.clone()).tab_index(0).cursor_pointer()
                .flex_shrink_0().px_3().py(px(6.)).rounded(px(8.)).border_1().border_color(rgb(c.line)).text_sm()
                .hover(|s| s.border_color(rgb(c.accent))).focus_visible(|s| s.border_color(rgb(c.text)))
                .child(label)
        };
        fn no_menu(_: &Entity<rf_ui::input::InputState>, _: Point<Pixels>, _: &mut Window, _: &mut App) {}
        let mut page = div().flex().flex_col().gap_3()
            .child(div().flex().items_center().gap_2()
                .child(div().flex_1().min_w_0().child(Input::new(&self.program_search, no_menu)))
                .child(button(("programs-refresh", 0), "Actualizar lista".into()).on_click(cx.listener(|view, _, _, cx| {
                    view.removing = None;
                    view.load_programs(cx);
                }))));
        if let Some((name, folder)) = &self.leftover {
            let folder = folder.clone();
            page = page.child(div().flex().items_center().gap_3().p_3().rounded(px(12.)).bg(rgb(c.surface)).border_1().border_color(rgb(c.raw))
                .child(div().flex().flex_col().flex_1().min_w_0()
                    .child(div().text_sm().child(format!("{name} dejó su carpeta")))
                    .child(div().text_xs().text_color(rgb(c.muted)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(folder.display().to_string())))
                .child(button(("leftover", 0), "Mover a la Papelera".into()).on_click(cx.listener(move |view, _, _, cx| view.remove_leftover(folder.clone(), cx)))));
        }
        let Some(programs) = &self.programs else {
            return page.child(div().text_sm().text_color(rgb(c.muted)).child("Leyendo los programas instalados…"));
        };
        let wanted = self.program_search.read(cx).value().to_lowercase();
        let found: Vec<&Program> = programs
            .iter()
            .filter(|program| program.name.to_lowercase().contains(&wanted) || program.publisher.to_lowercase().contains(&wanted))
            .collect();
        page = page.child(div().text_xs().text_color(rgb(c.muted)).child(format!("{} programas y apps.", found.len())));
        for (index, program) in found.into_iter().enumerate() {
            let busy = self.removing.as_deref() == Some(program.name.as_str());
            let store = if program.package.is_some() { "Microsoft Store" } else { "" };
            let about = [store, program.publisher.as_str(), program.version.as_str()].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join("  ");
            let chosen = program.clone();
            page = page.child(div().flex().items_center().gap_3().py_2().border_b_1().border_color(rgb(c.line))
                .child(div().flex().flex_col().flex_1().min_w_0()
                    .child(div().text_sm().overflow_hidden().whitespace_nowrap().text_ellipsis().child(program.name.clone()))
                    .child(div().text_xs().text_color(rgb(c.muted)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(about)))
                .child(div().w(px(70.)).flex_shrink_0().flex().justify_end().text_xs().text_color(rgb(c.muted)).child(size_text(program.size_kb)))
                .child(button(("uninstall", index), if busy { "Desinstalando…".into() } else { "Desinstalar".into() })
                    .when(busy, |d| d.bg(rgb(c.selected)).text_color(rgb(c.selected_text)))
                    .on_click(cx.listener(move |view, _, _, cx| view.remove_program(chosen.clone(), cx)))));
        }
        page
    }
}
