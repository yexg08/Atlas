//! small desktop widgets (a clock and the load of the computer) drawn by the helper process
//!
//! they sit on the desktop under every window and clicks go through them

use atlas_runtime::theme::Paint;
use serde::{Deserialize, Serialize};

use super::render::{Frame, Rect};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Corner {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const SHOWN: [(Corner, &'static str); 4] = [
        (Corner::TopLeft, "Arriba izquierda"), (Corner::TopRight, "Arriba derecha"),
        (Corner::BottomLeft, "Abajo izquierda"), (Corner::BottomRight, "Abajo derecha"),
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Widgets {
    pub clock: bool,
    pub system: bool,
    pub corner: Corner,
    /// distance from the edges of the screen
    pub margin: u32,
    /// percent of the panel behind the text
    pub opacity: u8,
}

impl Default for Widgets {
    fn default() -> Self {
        Self { clock: false, system: false, corner: Corner::TopRight, margin: 32, opacity: 60 }
    }
}

impl Widgets {
    pub fn any(&self) -> bool {
        self.clock || self.system
    }

    pub fn clamp(&mut self) {
        self.margin = self.margin.min(400);
        self.opacity = self.opacity.min(100);
    }
}

/// one line of a panel with its height in logical pixels
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub size: u32,
    pub bold: bool,
}

/// what the computer is like right now
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Readings {
    pub hour: u16,
    pub minute: u16,
    pub day: u16,
    pub month: u16,
    pub weekday: u16,
    pub processor: Option<u32>,
    pub memory: u32,
    pub battery: Option<u32>,
}

const DAYS: [&str; 7] = ["domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado"];
const MONTHS: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];

pub fn lines(widgets: &Widgets, now: &Readings) -> Vec<Line> {
    let line = |text: String, size: u32, bold: bool| Line { text, size, bold };
    let mut lines = Vec::new();
    if widgets.clock {
        let hour = match now.hour % 12 {
            0 => 12,
            hour => hour,
        };
        let half = if now.hour < 12 { "a. m." } else { "p. m." };
        lines.push(line(format!("{hour}:{:02} {half}", now.minute), 40, true));
        let day = DAYS.get(usize::from(now.weekday)).copied().unwrap_or_default();
        let month = MONTHS.get(usize::from(now.month.saturating_sub(1))).copied().unwrap_or_default();
        lines.push(line(format!("{day} {} de {month}", now.day), 15, false));
    }
    if widgets.system {
        let processor = now.processor.map_or_else(|| "—".into(), |value| format!("{value} %"));
        lines.push(line(format!("Procesador {processor}    Memoria {} %", now.memory), 15, false));
        if let Some(battery) = now.battery {
            lines.push(line(format!("Batería {battery} %"), 15, false));
        }
    }
    lines
}

/// where a panel of this size goes inside the usable area of the screen
pub fn place(widgets: &Widgets, work: Rect, size: (i32, i32), scale: f32) -> Rect {
    let margin = (widgets.margin as f32 * scale) as i32;
    let left = matches!(widgets.corner, Corner::TopLeft | Corner::BottomLeft);
    let top = matches!(widgets.corner, Corner::TopLeft | Corner::TopRight);
    Rect {
        x: if left { work.x + margin } else { work.x + work.width - margin - size.0 },
        y: if top { work.y + margin } else { work.y + work.height - margin - size.1 },
        width: size.0,
        height: size.1,
    }
}

/// a rounded panel (dark or with the colors of the widget style)
pub fn panel(width: i32, height: i32, radius: f32, opacity: u8, paint: Option<Paint>) -> Frame {
    let (width, height) = (width.clamp(1, 2000) as u32, height.clamp(1, 1000) as u32);
    let strength = f32::from(opacity.min(100)) / 100.0;
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    let (top, bottom) = paint.map_or((0x14_161A, 0x14_161A), |paint| (paint.top, paint.bottom));
    for y in 0..height {
        let color = atlas_runtime::theme::mix(top, bottom, y as f32 / (height.max(2) - 1) as f32);
        for x in 0..width {
            // how far outside the rounded corner this pixel is
            let dx = (radius - (x as f32 + 0.5)).max((x as f32 + 0.5) - (width as f32 - radius)).max(0.0);
            let dy = (radius - (y as f32 + 0.5)).max((y as f32 + 0.5) - (height as f32 - radius)).max(0.0);
            let inside = (radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
            let alpha = strength * inside;
            let channel = |value: f32| (value * alpha).round() as u8;
            // the pixels of a window are blue green red
            pixels.extend_from_slice(&[channel((color & 255) as f32), channel(((color >> 8) & 255) as f32), channel(((color >> 16) & 255) as f32), (alpha * 255.0).round() as u8]);
        }
    }
    Frame { width, height, pixels, delay_ms: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_decor_widgets_write_the_time_and_date() {
        let widgets = Widgets { clock: true, system: true, ..Widgets::default() };
        let now = Readings { hour: 0, minute: 5, day: 26, month: 12, weekday: 6, processor: Some(7), memory: 41, battery: None };
        let text: Vec<String> = lines(&widgets, &now).into_iter().map(|line| line.text).collect();
        assert_eq!(text, ["12:05 a. m.", "sábado 26 de diciembre", "Procesador 7 %    Memoria 41 %"]);
        assert!(lines(&Widgets::default(), &now).is_empty());
    }

    #[test]
    fn atlas_decor_widgets_go_to_their_corner() {
        let work = Rect { x: 0, y: 0, width: 1920, height: 1040 };
        let at = |corner| place(&Widgets { corner, margin: 10, ..Widgets::default() }, work, (200, 100), 1.0);
        assert_eq!((at(Corner::TopLeft).x, at(Corner::TopLeft).y), (10, 10));
        assert_eq!((at(Corner::BottomRight).x, at(Corner::BottomRight).y), (1710, 930));
        let painted = panel(40, 20, 6.0, 100, None);
        assert_eq!(painted.pixels[3], 0);
        assert_eq!(painted.pixels[(10 * 40 + 20) * 4 + 3], 255);
        let red = panel(40, 20, 6.0, 100, Some(Paint { top: 0xFF0000, bottom: 0xFF0000, ink: 0 }));
        let middle = (10 * 40 + 20) * 4;
        assert_eq!(&red.pixels[middle..middle + 4], &[0, 0, 255, 255]);
    }
}
