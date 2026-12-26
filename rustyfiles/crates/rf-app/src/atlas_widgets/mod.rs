//! desktop widgets that can be clicked and moved (for now the one of Spotify)
//!
//! they live in a process of their own so a fault here never takes the Dock down
//! this file holds what can be told without a screen

mod view;
mod window;

use std::borrow::Cow;
use std::path::PathBuf;

use atlas_runtime::theme::{Paint, Theme};

use crate::atlas_decor::render::Rect;

/// size of the Spotify card in logical pixels
pub const CARD: (f32, f32) = (360.0, 156.0);
pub const RADIUS: f32 = 24.0;
pub const BARS: usize = 44;

/// what the card is made of
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Glass,
    Painted(Paint),
}

pub fn look(theme: Option<&Theme>) -> Look {
    theme.and_then(Theme::paint).map_or(Look::Glass, Look::Painted)
}

/// the loudness of the last moments (the newest on the right) with a cap over each that falls slowly
#[derive(Clone, Debug, PartialEq)]
pub struct Bars {
    pub height: [f32; BARS],
    pub cap: [f32; BARS],
    /// the loudest of late (so a quiet volume moves the bars as much as a loud one)
    ceiling: f32,
    shown: f32,
    steps: u32,
}

impl Default for Bars {
    fn default() -> Self {
        Self { height: [0.0; BARS], cap: [0.0; BARS], ceiling: QUIETEST, shown: 0.0, steps: 0 }
    }
}

const QUIETEST: f32 = 0.08;
const CAP_FALL: f32 = 0.025;

impl Bars {
    /// one step of the animation with the loudness heard now (0 to 1)
    pub fn step(&mut self, level: f32) {
        let level = if level.is_finite() { level.clamp(0.0, 1.0) } else { 0.0 };
        self.ceiling = level.max(self.ceiling * 0.995).max(QUIETEST);
        // the power makes the difference between loud and soft moments easier to see
        let value = (level / self.ceiling).powf(1.8);
        self.shown = if value > self.shown { value } else { self.shown * 0.6 + value * 0.4 };
        if self.shown < 0.01 {
            self.shown = 0.0;
        }
        self.steps = self.steps.wrapping_add(1);
        // a new bar every other step (about three seconds fit on the card)
        if self.steps.is_multiple_of(2) {
            self.height.rotate_left(1);
            self.cap.rotate_left(1);
            self.cap[BARS - 1] = 0.0;
        }
        self.height[BARS - 1] = self.shown;
        for (cap, height) in self.cap.iter_mut().zip(self.height) {
            *cap = (*cap - CAP_FALL).max(height);
        }
    }

    /// nothing left to animate
    pub fn is_flat(&self) -> bool {
        self.height.iter().chain(&self.cap).all(|value| *value <= 0.0)
    }
}

/// a lively color of a cover (BGRA pixels) for the bars
pub fn accent_of(bgra: &[u8]) -> u32 {
    let (mut sum, mut weights) = ([0_u64; 3], 0_u64);
    for pixel in bgra.chunks_exact(4).step_by(7) {
        let [b, g, r, _] = [pixel[0], pixel[1], pixel[2], pixel[3]].map(u64::from);
        // saturated pixels count far more than greys
        let spread = r.max(g).max(b) - r.min(g).min(b);
        let weight = spread * spread + 1;
        sum = [sum[0] + r * weight, sum[1] + g * weight, sum[2] + b * weight];
        weights += weight;
    }
    if weights == 0 {
        return 0xFF_FFFF;
    }
    let [mut r, mut g, mut b] = sum.map(|channel| channel / weights);
    // a dark cover would give bars nobody sees
    let strongest = r.max(g).max(b).max(1);
    if strongest < 170 {
        [r, g, b] = [r, g, b].map(|channel| (channel * 170 / strongest).min(255));
    }
    ((r << 16) | (g << 8) | b) as u32
}

/// the card kept whole inside a screen
pub fn keep_inside(at: (i32, i32), size: (i32, i32), work: Rect) -> (i32, i32) {
    let clamp = |value: i32, low: i32, high: i32| value.clamp(low, high.max(low));
    (clamp(at.0, work.x, work.x + work.width - size.0), clamp(at.1, work.y, work.y + work.height - size.1))
}

/// where the person left the card (two numbers in a file only this process writes)
pub fn parse_place(text: &str) -> Option<(i32, i32)> {
    let mut numbers = text.split_whitespace().map(|part| part.parse::<i32>().ok().filter(|n| n.abs() < 100_000));
    Some((numbers.next()??, numbers.next()??))
}

pub fn place_path() -> Option<PathBuf> {
    crate::atlas_decor::config_path().map(|path| path.with_file_name("widgets-place.txt"))
}

/// whether the media card has to be turned to look for Spotify
pub fn keep_looking(shown: Option<&str>, sources: usize, turns: usize) -> bool {
    shown != Some("Spotify") && sources > 1 && turns < sources
}

/// the icons of the card (Heroicons)
pub struct Icons;

impl gpui::AssetSource for Icons {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        macro_rules! icons {
            ($($name:literal),*) => {
                match path {
                    $($name => Some(Cow::Borrowed(include_bytes!(concat!("../../../../../branding/heroicons/", $name, "-solid.svg")).as_slice())),)*
                    _ => None,
                }
            };
        }
        Ok(icons!("play", "pause", "backward", "forward", "musical-note"))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<gpui::SharedString>> {
        Ok(Vec::new())
    }
}

/// the widget process (`--atlas-widgets <pid of the Dock>`)
pub fn run(dock: &str) {
    let Ok(dock) = dock.parse::<u32>() else { return };
    gpui_platform::application().with_assets(Icons).run(move |cx| view::open(dock, cx));
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::AssetSource as _;

    #[test]
    fn atlas_widgets_bars_follow_the_loudness_and_come_to_rest() {
        let mut bars = Bars::default();
        assert!(bars.is_flat());
        for _ in 0..20 {
            bars.step(0.5);
        }
        // the loudest of late fills the bar whatever the volume is
        assert!(bars.height[BARS - 1] > 0.9);
        for _ in 0..6 {
            bars.step(0.1);
        }
        assert!(bars.height[BARS - 1] < 0.4);
        assert!(bars.height.iter().zip(bars.cap).all(|(height, cap)| cap >= *height && cap <= 1.0));
        for _ in 0..200 {
            bars.step(0.0);
        }
        assert!(bars.is_flat());
        bars.step(f32::NAN);
        assert!(bars.is_flat());
    }

    #[test]
    fn atlas_widgets_take_the_color_of_the_cover() {
        // mostly grey with some strong red (the pixels are BGRA)
        let mut cover = [120_u8, 120, 120, 255].repeat(700);
        cover.extend([20_u8, 20, 230, 255].repeat(300));
        let color = accent_of(&cover);
        assert!(color >> 16 > 200 && (color >> 8) & 255 < 60, "{color:06X}");
        let dark = accent_of(&[40_u8, 0, 0, 255].repeat(100));
        assert!(dark & 255 >= 170, "{dark:06X}");
        assert_eq!(accent_of(&[]), 0xFF_FFFF);
    }

    #[test]
    fn atlas_widgets_stay_on_the_screen() {
        let work = Rect { x: 0, y: 0, width: 1920, height: 1040 };
        assert_eq!(keep_inside((-500, 5000), (360, 156), work), (0, 884));
        assert_eq!(keep_inside((100, 100), (360, 156), work), (100, 100));
        // a screen smaller than the card keeps its corner
        assert_eq!(keep_inside((50, 50), (360, 156), Rect { x: 10, y: 10, width: 100, height: 100 }), (10, 10));
        assert_eq!(parse_place("-20 300\n"), Some((-20, 300)));
        assert_eq!(parse_place("12"), None);
        assert_eq!(parse_place("a b"), None);
        assert_eq!(parse_place("9999999 0"), None);
    }

    #[test]
    fn atlas_widgets_look_for_spotify_among_the_players() {
        assert!(keep_looking(Some("Chrome"), 2, 0));
        assert!(!keep_looking(Some("Spotify"), 2, 0));
        assert!(!keep_looking(Some("Chrome"), 1, 0));
        assert!(!keep_looking(Some("Chrome"), 2, 2));
    }

    #[test]
    fn atlas_widgets_icons_are_embedded() {
        for name in ["play", "pause", "backward", "forward", "musical-note"] {
            let svg = Icons.load(name).unwrap().expect(name);
            assert!(svg.starts_with(b"<svg"), "{name}");
        }
        assert!(Icons.load("trash").unwrap().is_none());
    }

    #[test]
    fn atlas_widgets_are_glass_until_a_color_is_chosen() {
        assert_eq!(look(None), Look::Glass);
        assert_eq!(look(Some(&Theme::default())), Look::Glass);
        let theme = Theme { surface: atlas_runtime::theme::Surface::Solid, ..Theme::default() };
        assert!(matches!(look(Some(&theme)), Look::Painted(_)));
    }
}
