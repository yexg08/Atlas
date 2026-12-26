//! a bar that is dragged or clicked or moved with the arrow keys

use std::cell::Cell;
use std::rc::Rc;

use gpui::*;

use super::{AtlasHome, appearance::Colors};

/// which bar is being dragged
struct Dragged(usize);

/// the value under a horizontal position of the track
fn value_at(x: f32, left: f32, width: f32, (low, high): (i32, i32)) -> i32 {
    let part = if width > 0.0 { ((x - left) / width).clamp(0.0, 1.0) } else { 0.0 };
    low + (part * (high - low) as f32).round() as i32
}

impl AtlasHome {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn slider(
        &self,
        label: &'static str,
        id: usize,
        value: i32,
        range: (i32, i32),
        text: String,
        c: Colors,
        cx: &mut Context<Self>,
        set: impl Fn(&mut Self, i32, &mut Context<Self>) + 'static,
    ) -> Div {
        let set = Rc::new(set);
        let track: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let part = ((value - range.0) as f32 / (range.1 - range.0).max(1) as f32).clamp(0.0, 1.0);
        let at = move |x: Pixels, bounds: Bounds<Pixels>| value_at(f32::from(x), f32::from(bounds.left()), f32::from(bounds.size.width), range);
        let (seen, clicked, pressed, keyed) = (track.clone(), track.clone(), set.clone(), set.clone());
        let bar = div()
            .id(("slider", id))
            .debug_selector(move || format!("bar-{id}"))
            .role(Role::Slider)
            .aria_label(label)
            .tab_index(0)
            .flex_1()
            .min_w_0()
            .h(px(24.))
            .relative()
            .cursor_pointer()
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(c.surface))
            .focus_visible(|s| s.border_color(rgb(c.text)))
            .child(canvas(move |bounds, _, _| seen.set(bounds), |_, _, _, _| {}).absolute().size_full())
            .child(div().absolute().left_0().right_0().top(px(9.)).h(px(4.)).rounded_full().bg(rgb(c.line))
                .child(div().h_full().rounded_full().bg(rgb(c.raw)).w(relative(part))))
            // the thumb stays inside the track at both ends
            .child(div().absolute().left_0().right(px(16.)).top(px(3.)).h(px(16.))
                .child(div().absolute().left(relative(part)).size(px(16.)).rounded_full().bg(rgb(c.text)).border_2().border_color(rgb(c.raw))))
            .on_mouse_down(MouseButton::Left, cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                pressed(view, at(event.position.x, clicked.get()), cx);
            }))
            .on_drag(Dragged(id), |_, _, _, cx| cx.new(|_| Empty))
            .on_drag_move::<Dragged>(cx.listener(move |view, event: &DragMoveEvent<Dragged>, _, cx| {
                // every bar hears every drag so only the dragged one answers
                if event.drag(cx).0 == id {
                    set(view, at(event.event.position.x, event.bounds), cx);
                }
            }))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, _, cx| {
                let step = if event.keystroke.modifiers.shift { 10 } else { 1 };
                let next = match event.keystroke.key.as_str() {
                    "left" | "down" => value - step,
                    "right" | "up" => value + step,
                    "home" => range.0,
                    "end" => range.1,
                    _ => return,
                };
                keyed(view, next.clamp(range.0, range.1), cx);
                cx.stop_propagation();
            }));
        div().flex().items_center().gap_3()
            .child(div().w(px(84.)).flex_shrink_0().text_sm().text_color(rgb(c.muted)).child(label))
            .child(bar)
            .child(div().w(px(62.)).flex_shrink_0().flex().justify_end().text_sm().child(text))
    }
}

#[cfg(test)]
mod tests {
    use super::value_at;

    /// a drag with the simulated mouse over the opacity bar
    #[gpui::test]
    fn atlas_decor_bar_follows_a_drag(cx: &mut gpui::TestAppContext) {
        use gpui::{Modifiers, MouseButton, VisualTestContext, point};
        // nothing may reach the real decorations of whoever runs this
        // SAFETY (only the decoration code reads this and it is set before anything runs)
        unsafe { std::env::set_var("ATLAS_DECOR_DIR", std::env::temp_dir().join("atlas-decor-bar-test")) };
        cx.update(|cx| rf_ui::init(cx, rf_ui::Interface::Workspace));
        let window = cx.add_window(super::super::AtlasHome::new);
        window
            .update(cx, |view, window, cx| {
                view.open_section(super::super::Section::Decor, window, cx);
                view.decor.items = vec![rf_app::atlas_decor::Item { id: 1, file: "0123456789abcdef.png".into(), ..Default::default() }];
                view.selected_item = Some(1);
            })
            .unwrap();
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        visual.update(|window, cx| window.draw(cx).clear(cx));
        let bar = visual.debug_bounds("bar-4").expect("the opacity bar");
        let at = |part: f32| point(bar.left() + bar.size.width * part, bar.top() + bar.size.height / 2.0);
        visual.simulate_mouse_down(at(0.9), MouseButton::Left, Modifiers::default());
        // the first move starts the drag and the ones after it carry the value (a real mouse sends many)
        visual.simulate_mouse_move(at(0.6), MouseButton::Left, Modifiers::default());
        visual.simulate_mouse_move(at(0.2), MouseButton::Left, Modifiers::default());
        visual.simulate_mouse_up(at(0.2), MouseButton::Left, Modifiers::default());
        let opacity = window.update(cx, |view, _, _| view.decor.items[0].opacity).unwrap();
        assert!((20..=30).contains(&opacity), "opacity stayed at {opacity}");
    }

    #[test]
    fn atlas_decor_bar_values_follow_the_pointer() {
        assert_eq!(value_at(100.0, 100.0, 200.0, (0, 100)), 0);
        assert_eq!(value_at(200.0, 100.0, 200.0, (0, 100)), 50);
        assert_eq!(value_at(999.0, 100.0, 200.0, (-120, 200)), 200);
        assert_eq!(value_at(0.0, 100.0, 0.0, (8, 400)), 8);
    }
}
