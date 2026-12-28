//! desktop widgets that can be clicked and moved (for now the one of what is playing)
//!
//! they live in a process of their own so a fault here never takes the Dock down
//! this file holds what can be told without a screen

mod spectrum;
mod view;
mod window;

use std::borrow::Cow;
use std::path::PathBuf;

use atlas_runtime::theme::{Paint, Theme};

use crate::atlas_decor::render::Rect;

/// size of the card in logical pixels
pub const CARD: (f32, f32) = (360.0, 156.0);
pub const RADIUS: f32 = 24.0;

/// what the card is made of
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Glass,
    Painted(Paint),
}

pub fn look(theme: Option<&Theme>) -> Look {
    theme.and_then(Theme::paint).map_or(Look::Glass, Look::Painted)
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

/// the colors the bars go through from the low sounds to the high ones (the hues of the cover from the most seen to the least)
pub fn colors_of(bgra: &[u8]) -> Vec<u32> {
    const HUES: usize = 12;
    let mut found = [([0_u64; 3], 0_u64); HUES];
    let mut total = 1_u64;
    for pixel in bgra.chunks_exact(4).step_by(5) {
        let [b, g, r, a] = [pixel[0], pixel[1], pixel[2], pixel[3]].map(i64::from);
        let (high, low) = (r.max(g).max(b), r.min(g).min(b));
        let spread = high - low;
        if a < 128 || spread < 40 {
            continue;
        }
        let sixth = if high == r { (g - b) * 100 / spread } else if high == g { 200 + (b - r) * 100 / spread } else { 400 + (r - g) * 100 / spread };
        let slot = &mut found[(sixth.rem_euclid(600) as usize * HUES / 600).min(HUES - 1)];
        let weight = (spread * spread) as u64;
        for (sum, channel) in slot.0.iter_mut().zip([r, g, b]) {
            *sum += channel as u64 * weight;
        }
        slot.1 += weight;
        total += weight;
    }
    let mut order: Vec<usize> = (0..HUES).filter(|hue| found[*hue].1 * 10 > total).collect();
    order.sort_by_key(|hue| std::cmp::Reverse(found[*hue].1));
    order.truncate(3);
    let mut colors: Vec<u32> = order
        .into_iter()
        .map(|hue| {
            let (sum, weight) = found[hue];
            let [r, g, b] = sum.map(|channel| channel / weight.max(1));
            let strongest = r.max(g).max(b).max(1);
            let [r, g, b] = [r, g, b].map(|channel| if strongest < 190 { channel * 190 / strongest } else { channel });
            ((r << 16) | (g << 8) | b) as u32
        })
        .collect();
    if colors.is_empty() {
        colors.push(accent_of(bgra));
    }
    if let [only] = colors[..] {
        colors.push(turned(only));
    }
    colors
}

/// the same color with its hue a sixth of the wheel further
pub fn turned(color: u32) -> u32 {
    let [r, g, b] = [color >> 16 & 255, color >> 8 & 255, color & 255].map(|channel| channel as f32);
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let spread = high - low;
    if spread < 1.0 {
        return color;
    }
    let hue = if high == r { ((g - b) / spread).rem_euclid(6.0) } else if high == g { 2.0 + (b - r) / spread } else { 4.0 + (r - g) / spread } + 1.0;
    let hue = hue.rem_euclid(6.0);
    let middle = low + spread * (1.0 - (hue.rem_euclid(2.0) - 1.0).abs());
    let [r, g, b] = match hue as u32 {
        0 => [high, middle, low],
        1 => [middle, high, low],
        2 => [low, high, middle],
        3 => [low, middle, high],
        4 => [middle, low, high],
        _ => [high, low, middle],
    };
    (r.round() as u32) << 16 | (g.round() as u32) << 8 | b.round() as u32
}

/// the color a share of the way through a list of them
pub fn swept(colors: &[u32], at: f32) -> u32 {
    let Some(last) = colors.len().checked_sub(1) else { return 0xFF_FFFF };
    let place = at.clamp(0.0, 1.0) * last as f32;
    let index = (place as usize).min(last.saturating_sub(1));
    atlas_runtime::theme::mix(colors[index], colors[(index + 1).min(last)], place - index as f32)
}

/// a name people know for the program of a media session
pub fn player_name(app: &str) -> String {
    let known = match app.to_ascii_lowercase().as_str() {
        "zunemusic" | "microsoft.zunemusic" => "Reproductor multimedia",
        "zunevideo" => "Películas y TV",
        "msedge" | "microsoftedge" => "Edge",
        "wmplayer" => "Windows Media Player",
        // Firefox names itself with a number made from the folder it is in
        "308046b0af4a39cb" => "Firefox",
        hash if hash.len() == 16 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()) => "Navegador",
        _ => app,
    };
    known.to_string()
}

/// Riff where its own installation leaves it
pub fn riff_program() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE")?;
    let program = PathBuf::from(home).join(".cargo").join("bin").join("riff.exe");
    program.is_file().then_some(program)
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
    fn atlas_widgets_sweep_the_bars_through_the_hues_of_the_cover() {
        let mut cover = [20_u8, 20, 230, 255].repeat(600);
        cover.extend([230_u8, 40, 20, 255].repeat(400));
        cover.extend([120_u8, 120, 120, 255].repeat(900));
        let colors = colors_of(&cover);
        assert_eq!(colors.len(), 2, "{colors:06X?}");
        assert!(colors[0] >> 16 > 200 && colors[1] & 255 > 200, "red first and then blue: {colors:06X?}");
        // a grey cover and no cover still give two ends to go between
        assert_eq!(colors_of(&[90_u8, 90, 90, 255].repeat(50)).len(), 2);
        assert_eq!(colors_of(&[]).len(), 2);
        assert_eq!(turned(0xFF_0000), 0xFF_FF00);
        assert_eq!(turned(0x00_00FF), 0xFF_00FF);
        assert_eq!(turned(0x80_8080), 0x80_8080);
        assert_eq!((swept(&colors, 0.0), swept(&colors, 1.0)), (colors[0], colors[1]));
        assert_eq!((swept(&[], 0.5), swept(&[7], 0.5)), (0xFF_FFFF, 7));
    }

    #[test]
    fn atlas_widgets_name_the_players_as_people_do() {
        assert_eq!(player_name("ZuneMusic"), "Reproductor multimedia");
        assert_eq!(player_name("308046B0AF4A39CB"), "Firefox");
        assert_eq!(player_name("F0DC299D809B9700"), "Navegador");
        assert_eq!(player_name("Riff"), "Riff");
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
