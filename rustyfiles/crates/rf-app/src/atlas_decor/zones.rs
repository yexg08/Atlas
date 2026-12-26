//! zones to arrange windows with the keyboard (no mouse hooks)
//!
//! the keys Ctrl+Alt+Shift with a number send the window in front to that zone of its screen
//! three keys on purpose (those two alone are AltGr and type symbols on many keyboards)

use serde::{Deserialize, Serialize};

use super::render::Rect;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    #[default]
    Halves,
    Thirds,
    /// a wide one and a narrow one
    Focus,
    Columns,
    Grid,
}

impl Layout {
    pub const SHOWN: [(Layout, &'static str); 5] = [
        (Layout::Halves, "Mitades"), (Layout::Thirds, "Tercios"), (Layout::Focus, "Principal y lateral"),
        (Layout::Columns, "Centro ancho"), (Layout::Grid, "Cuadrícula"),
    ];

    /// each zone as fractions of the screen (left and top and width and height)
    pub fn parts(self) -> &'static [(f32, f32, f32, f32)] {
        const THIRD: f32 = 1.0 / 3.0;
        match self {
            Layout::Halves => &[(0.0, 0.0, 0.5, 1.0), (0.5, 0.0, 0.5, 1.0)],
            Layout::Thirds => &[(0.0, 0.0, THIRD, 1.0), (THIRD, 0.0, THIRD, 1.0), (2.0 * THIRD, 0.0, THIRD, 1.0)],
            Layout::Focus => &[(0.0, 0.0, 2.0 * THIRD, 1.0), (2.0 * THIRD, 0.0, THIRD, 1.0)],
            Layout::Columns => &[(0.0, 0.0, 0.25, 1.0), (0.25, 0.0, 0.5, 1.0), (0.75, 0.0, 0.25, 1.0)],
            Layout::Grid => &[(0.0, 0.0, 0.5, 0.5), (0.5, 0.0, 0.5, 0.5), (0.0, 0.5, 0.5, 0.5), (0.5, 0.5, 0.5, 0.5)],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Zones {
    pub enabled: bool,
    pub layout: Layout,
    /// pixels between windows and around them
    pub gap: u32,
}

impl Default for Zones {
    fn default() -> Self {
        Self { enabled: false, layout: Layout::Halves, gap: 8 }
    }
}

/// the rectangles of the zones inside the usable area of a screen
pub fn rects(layout: Layout, work: Rect, gap: u32) -> Vec<Rect> {
    let gap = gap.min(64) as i32;
    // half a gap around each zone and half around the screen add up to a whole one everywhere
    let inner = Rect { x: work.x + gap / 2, y: work.y + gap / 2, width: work.width - gap, height: work.height - gap };
    let edge = |start: i32, length: i32, part: f32| start + (length as f32 * part).round() as i32;
    layout
        .parts()
        .iter()
        .map(|&(x, y, width, height)| {
            let (left, top) = (edge(inner.x, inner.width, x), edge(inner.y, inner.height, y));
            let (right, bottom) = (edge(inner.x, inner.width, x + width), edge(inner.y, inner.height, y + height));
            Rect { x: left + gap / 2, y: top + gap / 2, width: (right - left - gap).max(1), height: (bottom - top - gap).max(1) }
        })
        .collect()
}

/// the outer rectangle to ask for so the visible part of a window fills `zone`
///
/// most windows have an invisible border around them (`outer` is what Windows says and `seen` what shows)
pub fn with_border(zone: Rect, outer: Rect, seen: Rect) -> Rect {
    let (left, top) = ((seen.x - outer.x).clamp(0, 32), (seen.y - outer.y).clamp(0, 32));
    let right = (outer.x + outer.width - seen.x - seen.width).clamp(0, 32);
    let bottom = (outer.y + outer.height - seen.y - seen.height).clamp(0, 32);
    Rect { x: zone.x - left, y: zone.y - top, width: zone.width + left + right, height: zone.height + top + bottom }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_decor_zones_fill_the_screen_with_even_gaps() {
        let work = Rect { x: 0, y: 0, width: 1920, height: 1040 };
        let halves = rects(Layout::Halves, work, 8);
        assert_eq!(halves, [Rect { x: 8, y: 8, width: 948, height: 1024 }, Rect { x: 964, y: 8, width: 948, height: 1024 }]);
        for (layout, _) in Layout::SHOWN {
            let zones = rects(layout, work, 0);
            assert_eq!(zones.iter().map(|z| z.width * z.height).sum::<i32>() / 1920, 1040, "{layout:?}");
        }
    }

    #[test]
    fn atlas_decor_zones_allow_for_the_invisible_border() {
        let zone = Rect { x: 0, y: 0, width: 960, height: 1040 };
        let outer = Rect { x: 93, y: 100, width: 814, height: 607 };
        let seen = Rect { x: 100, y: 100, width: 800, height: 600 };
        assert_eq!(with_border(zone, outer, seen), Rect { x: -7, y: 0, width: 974, height: 1047 });
    }
}
