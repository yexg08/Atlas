//! color picker and ruler over a still picture of the screen
//!
//! a click copies the color under the pointer and a drag measures it (Escape leaves)

use std::sync::Arc;

use gpui::*;
use rf_ui::FluentBuilder;

/// the picture of one screen (BGRA rows from the top)
pub(super) struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Picture {
    /// `0xRRGGBB` of a pixel
    pub fn color(&self, x: u32, y: u32) -> Option<u32> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let start = ((y * self.width + x) * 4) as usize;
        let pixel = self.pixels.get(start..start + 4)?;
        Some(u32::from(pixel[2]) << 16 | u32::from(pixel[1]) << 8 | u32::from(pixel[0]))
    }
}

/// width and height and diagonal in real pixels between two points of the screen
fn measure(from: (f32, f32), to: (f32, f32), scale: f32) -> (u32, u32, u32) {
    let (width, height) = ((to.0 - from.0).abs() * scale, (to.1 - from.1).abs() * scale);
    (width.round() as u32, height.round() as u32, width.hypot(height).round() as u32)
}

struct Overlay {
    picture: Arc<Picture>,
    shown: Arc<RenderImage>,
    scale: f32,
    pointer: (f32, f32),
    pressed: Option<(f32, f32)>,
    focus: FocusHandle,
}

impl Render for Overlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (x, y) = self.pointer;
        let color = self.picture.color((x * self.scale) as u32, (y * self.scale) as u32).unwrap_or(0);
        let dragged = self.pressed.filter(|from| (from.0 - x).abs() + (from.1 - y).abs() > 4.0);
        let size = window.viewport_size();
        // the label stays on screen near the pointer
        let left = if x + 230.0 > f32::from(size.width) { x - 230.0 } else { x + 18.0 };
        let top = if y + 70.0 > f32::from(size.height) { y - 70.0 } else { y + 18.0 };
        let text = match dragged {
            Some(from) => {
                let (width, height, diagonal) = measure(from, (x, y), self.scale);
                format!("{width} × {height} px   diagonal {diagonal}")
            }
            None => format!("#{color:06X}   clic para copiar"),
        };
        div()
            .id("overlay")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .cursor(CursorStyle::Crosshair)
            .child(img(self.shown.clone()).absolute().size_full())
            .when_some(dragged, |d, from| {
                d.child(div().absolute()
                    .left(px(from.0.min(x))).top(px(from.1.min(y)))
                    .w(px((from.0 - x).abs())).h(px((from.1 - y).abs()))
                    .border_1().border_color(rgb(0x00E5FF)).bg(rgba(0x00E5FF22)))
            })
            .child(div().absolute().left(px(left.max(0.0))).top(px(top.max(0.0)))
                .flex().items_center().gap_2().px_3().py_2().rounded(px(8.))
                .bg(rgb(0x14161a)).text_color(rgb(0xf4f5f6)).text_sm()
                .child(div().size(px(18.)).rounded(px(4.)).border_1().border_color(rgb(0xf4f5f6)).bg(rgb(color)))
                .child(text))
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
                view.pointer = (f32::from(event.position.x), f32::from(event.position.y));
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|view, event: &MouseDownEvent, _, cx| {
                view.pressed = Some((f32::from(event.position.x), f32::from(event.position.y)));
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(move |view, event: &MouseUpEvent, window, cx| {
                let end = (f32::from(event.position.x), f32::from(event.position.y));
                let Some(from) = view.pressed.take() else { return };
                if (from.0 - end.0).abs() + (from.1 - end.1).abs() <= 4.0 {
                    if let Some(color) = view.picture.color((end.0 * view.scale) as u32, (end.1 * view.scale) as u32) {
                        cx.write_to_clipboard(ClipboardItem::new_string(format!("#{color:06X}")));
                    }
                    window.remove_window();
                } else {
                    let (width, height, _) = measure(from, end, view.scale);
                    cx.write_to_clipboard(ClipboardItem::new_string(format!("{width} x {height}")));
                    window.remove_window();
                }
            }))
            .on_mouse_down(MouseButton::Right, |_, window, _| window.remove_window())
            .on_key_down(|event: &KeyDownEvent, window, _| {
                if event.keystroke.key == "escape" {
                    window.remove_window();
                }
            })
    }
}

/// takes the picture of the main screen and covers it with the tool
#[cfg(windows)]
pub(super) fn open(center: AnyWindowHandle, cx: &mut App) -> std::result::Result<(), String> {
    let (shot, monitors, _) = rf_win::snip::capture::capture_screen().map_err(|error| format!("No se pudo capturar la pantalla. {error}"))?;
    let at = shot.parts.iter().position(|(area, _)| area.left == 0 && area.top == 0).unwrap_or(0);
    let (area, frame) = shot.parts.get(at).ok_or("No se encontró la pantalla.")?;
    let scale = monitors.iter().find(|monitor| monitor.rect.left == area.left && monitor.rect.top == area.top).map_or(1.0, |monitor| monitor.scale).max(0.5);
    let picture = Arc::new(Picture { width: frame.width, height: frame.height, pixels: frame.bgra.clone() });
    let mut opaque = picture.pixels.clone();
    opaque.chunks_exact_mut(4).for_each(|pixel| pixel[3] = 255);
    let buffer = image::RgbaImage::from_raw(picture.width, picture.height, opaque).ok_or("La captura llegó incompleta.")?;
    let shown = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
    let bounds = Bounds::new(
        point(px(area.left as f32 / scale), px(area.top as f32 / scale)),
        size(px(frame.width as f32 / scale), px(frame.height as f32 / scale)),
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Fullscreen(bounds)),
        titlebar: None,
        kind: WindowKind::PopUp,
        is_movable: false,
        ..Default::default()
    };
    cx.open_window_sync(options, |window, cx| {
        cx.new(|cx| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            // the control center comes back however the tool is closed
            cx.on_release(move |_, cx| {
                cx.defer(move |cx| drop(center.update(cx, |_, window, _| window.activate_window())));
            })
            .detach();
            Overlay { picture, shown, scale, pointer: (0.0, 0.0), pressed: None, focus }
        })
    })
    .map(drop)
    .map_err(|_| "No se pudo abrir la herramienta.".to_string())
}

#[cfg(test)]
mod tests {
    use super::{Picture, measure};

    #[test]
    fn atlas_tools_read_colors_and_distances() {
        let picture = Picture { width: 2, height: 1, pixels: vec![10, 20, 30, 255, 0, 0, 255, 255] };
        assert_eq!(picture.color(0, 0), Some(0x1E140A));
        assert_eq!(picture.color(1, 0), Some(0xFF0000));
        assert_eq!(picture.color(2, 0), None);
        assert_eq!(measure((10.0, 10.0), (40.0, 50.0), 1.0), (30, 40, 50));
        assert_eq!(measure((0.0, 0.0), (10.0, 0.0), 1.5), (15, 0, 15));
    }
}
