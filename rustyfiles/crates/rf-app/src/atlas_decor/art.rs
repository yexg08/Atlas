//! the particles and the mascots Atlas draws itself (all original art)
//!
//! everything is made of small frames in code so no picture files travel with Atlas

use serde::{Deserialize, Serialize};

use super::render::Frame;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    None,
    Snow,
    Petals,
    Stars,
    Sparkles,
    Hearts,
    Bubbles,
}

impl Kind {
    pub const SHOWN: [(Kind, &'static str); 7] = [
        (Kind::None, "Ninguna"), (Kind::Snow, "Nieve"), (Kind::Petals, "Pétalos"), (Kind::Stars, "Estrellas"),
        (Kind::Sparkles, "Brillos"), (Kind::Hearts, "Corazones"), (Kind::Bubbles, "Burbujas"),
    ];

    /// the color it has while the person picks none
    pub fn color(self) -> u32 {
        match self {
            Kind::None | Kind::Snow => 0xFF_FFFF,
            Kind::Petals => 0xF9_A8D4,
            Kind::Stars => 0xFD_E68A,
            Kind::Sparkles => 0xC4_B5FD,
            Kind::Hearts => 0xF4_3F5E,
            Kind::Bubbles => 0x93_C5FD,
        }
    }
}

/// how much of the pixel a shape covers (`x` and `y` from -1 to 1)
fn covers(kind: Kind, x: f32, y: f32) -> bool {
    match kind {
        Kind::None => false,
        Kind::Snow => x * x + y * y <= 0.8,
        // a leaf shape leaning to one side
        Kind::Petals => {
            let (u, v) = ((x + y) * 0.707, (y - x) * 0.707);
            u * u + v * v * 3.2 <= 1.0
        }
        Kind::Stars => {
            let angle = y.atan2(x) + std::f32::consts::FRAC_PI_2;
            let turn = std::f32::consts::TAU / 5.0;
            let part = (angle.rem_euclid(turn) / turn - 0.5).abs() * 2.0;
            (x * x + y * y).sqrt() <= 0.42 + 0.55 * part
        }
        Kind::Sparkles => x.abs().sqrt() + y.abs().sqrt() <= 1.0,
        Kind::Hearts => {
            let (x, y) = (x * 1.2, -y * 1.2 + 0.15);
            let base = x * x + y * y - 1.0;
            base * base * base - x * x * y * y * y <= 0.0
        }
        Kind::Bubbles => {
            let far = x * x + y * y;
            (0.55..=0.95).contains(&far) || (x + 0.35).powi(2) + (y + 0.35).powi(2) <= 0.04
        }
    }
}

fn pixel(color: u32, alpha: f32) -> [u8; 4] {
    let alpha = alpha.clamp(0.0, 1.0);
    let part = |shift: u32| (((color >> shift) & 255) as f32 * alpha).round() as u8;
    [part(0), part(8), part(16), (alpha * 255.0).round() as u8]
}

/// one particle of `side` pixels with soft edges
pub fn particle(kind: Kind, side: u32, color: u32) -> Frame {
    const SAMPLES: u32 = 3;
    let side = side.clamp(3, 48);
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    for row in 0..side {
        for column in 0..side {
            let mut inside = 0;
            for sample in 0..SAMPLES * SAMPLES {
                let at = |cell: u32, part: u32| (cell as f32 + (part as f32 + 0.5) / SAMPLES as f32) / side as f32 * 2.0 - 1.0;
                if covers(kind, at(column, sample % SAMPLES), at(row, sample / SAMPLES)) {
                    inside += 1;
                }
            }
            pixels.extend_from_slice(&pixel(color, inside as f32 / (SAMPLES * SAMPLES) as f32));
        }
    }
    Frame { width: side, height: side, pixels, delay_ms: 0 }
}

/// a number from 0 to 1 that is always the same for the same pair
fn chance(index: u32, salt: u32) -> f32 {
    let mut value = index.wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    value ^= value >> 15;
    value = value.wrapping_mul(0x2C1B_3C6D);
    value ^= value >> 12;
    (value % 10_000) as f32 / 10_000.0
}

/// where particle `index` is at `seconds` inside a box of `width` by `height` (position and opacity)
pub fn drift(kind: Kind, index: u32, seconds: f32, width: f32, height: f32) -> (f32, f32, f32) {
    let rises = matches!(kind, Kind::Bubbles | Kind::Hearts);
    let still = matches!(kind, Kind::Stars | Kind::Sparkles);
    let speed = 0.07 + 0.11 * chance(index, 2);
    if still {
        // they stay in place and twinkle
        let glow = 0.5 + 0.5 * (seconds * (1.0 + 2.0 * chance(index, 3)) + chance(index, 4) * std::f32::consts::TAU).sin();
        return (chance(index, 0) * width, chance(index, 1) * height, glow);
    }
    let gone = (chance(index, 1) + seconds * speed).fract();
    let y = if rises { 1.0 - gone } else { gone } * height;
    let sway = (seconds * (0.6 + chance(index, 3)) + chance(index, 4) * std::f32::consts::TAU).sin() * 8.0;
    let x = (chance(index, 0) * width + sway).rem_euclid(width.max(1.0));
    // fades at both ends so nothing pops in or out
    let fade = (gone * 6.0).min((1.0 - gone) * 6.0).clamp(0.0, 1.0);
    (x, y, fade)
}

pub const MASCOTS: [(&str, &str); 3] = [("mochi", "Mochi"), ("nube", "Nube"), ("brote", "Brote")];

/// what a mascot is doing
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pose {
    Stand,
    Blink,
    Step,
    Sleep,
}

// letters (o outline) (p body) (s shade) (e eye) (c cheek) (w light) (l leaf) (d sleep mark)
const MOCHI: [&str; 14] = [
    "................",
    "..oo........oo..",
    ".oppo......oppo.",
    ".opppoooooopppo.",
    ".oppppppppppppo.",
    "oppwwpppppppppo.",
    "oppwpppppppppppo",
    "opppeppppppepppo",
    "opppeppppppepppo",
    "opccpppoopppccpo",
    "oppppppppppppppo",
    "osppppppppppppso",
    ".ossssssssssso..",
    "..oooooooooooo..",
];
const NUBE: [&str; 14] = [
    "................",
    "......oooo......",
    "....ooppppoo....",
    "...oppwwpppppo..",
    "..opwwppppppppo.",
    ".oppppppppppppo.",
    "oppppeppppepppoo",
    "oppppeppppeppppo",
    "opccpppooppccppo",
    "oppppppppppppppo",
    ".ospppppppppsso.",
    "..oossssssssoo..",
    "....oooooooo....",
    "................",
];
const BROTE: [&str; 14] = [
    "....ll...ll.....",
    "...llll.llll....",
    "....lllllll.....",
    ".......l........",
    "....oooooooo....",
    "..ooppppppppoo..",
    ".oppwwppppppppo.",
    ".opwpppppppppppo",
    "opppeppppppepppo",
    "opccpppoopppccpo",
    "oppppppppppppppo",
    ".osppppppppppso.",
    "..oossssssssoo..",
    "....oooooooo....",
];

fn palette(name: &str, letter: char) -> Option<u32> {
    let (body, shade) = match name {
        "nube" => (0xF5_F9FF, 0xC9_DCF5),
        "brote" => (0xB7_E4A8, 0x8F_CB85),
        _ => (0xFF_CFE0, 0xF2_A7C3),
    };
    Some(match letter {
        'o' => 0x4A_3550,
        'p' => body,
        's' => shade,
        'e' => 0x2B_2030,
        'c' => 0xFF_8FAE,
        'w' => 0xFF_FFFF,
        'l' => 0x5F_B35A,
        'd' => 0x9D_B7FF,
        _ => return None,
    })
}

/// one frame of a mascot scaled so each dot is `dot` pixels
pub fn mascot(name: &str, pose: Pose, dot: u32) -> Frame {
    let art = match name {
        "nube" => &NUBE,
        "brote" => &BROTE,
        _ => &MOCHI,
    };
    let mut rows: Vec<Vec<char>> = art.iter().map(|row| row.chars().chain(std::iter::repeat('.')).take(16).collect()).collect();
    // two empty rows below so a step or a jump has room
    rows.push(vec!['.'; 16]);
    rows.push(vec!['.'; 16]);
    match pose {
        Pose::Stand => {
            rows[14][4] = 'o';
            rows[14][11] = 'o';
        }
        Pose::Blink | Pose::Sleep => {
            // closed eyes are a line where the lower dot of each eye was
            for row in rows.iter_mut() {
                for at in 0..16 {
                    if row[at] == 'e' {
                        row[at] = 'p';
                    }
                }
            }
            let line = art.iter().rposition(|row| row.contains('e')).unwrap_or(8);
            for (at, letter) in art[line].chars().enumerate().take(16) {
                if letter == 'e' {
                    rows[line][at] = 'e';
                    if at + 1 < 16 {
                        rows[line][at + 1] = 'e';
                    }
                }
            }
            if pose == Pose::Sleep {
                // lying down it sits two rows lower which leaves room for the z
                rows.truncate(14);
                rows.insert(0, vec!['.'; 16]);
                rows.insert(0, vec!['.'; 16]);
                for (row, at) in [(0, 12), (0, 13), (0, 14), (0, 15), (1, 14), (2, 13), (3, 12), (3, 13), (3, 14), (3, 15)] {
                    rows[row][at] = 'd';
                }
            } else {
                rows[14][4] = 'o';
                rows[14][11] = 'o';
            }
        }
        Pose::Step => {
            rows[14][3] = 'o';
            rows[14][4] = 'o';
            rows[13][11] = 'o';
            rows[14][12] = 'o';
        }
    }
    let dot = dot.clamp(1, 16);
    let (width, height) = (16 * dot, rows.len() as u32 * dot);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let letter = rows[(y / dot) as usize][(x / dot) as usize];
            let color = palette(name, letter);
            pixels.extend_from_slice(&color.map_or([0; 4], |color| pixel(color, 1.0)));
        }
    }
    Frame { width, height, pixels, delay_ms: 0 }
}

/// natural size of a mascot in logical pixels
pub const MASCOT_SIZE: (u32, u32) = (48, 48);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_decor_draws_every_particle() {
        for (kind, _) in Kind::SHOWN {
            let frame = particle(kind, 16, kind.color());
            let painted = frame.pixels.chunks_exact(4).filter(|p| p[3] > 0).count();
            assert_eq!(painted > 0, kind != Kind::None, "{kind:?}");
            assert!(frame.pixels.chunks_exact(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
        }
    }

    #[test]
    fn atlas_decor_keeps_particles_inside_their_box() {
        for (kind, _) in Kind::SHOWN {
            for index in 0..40 {
                for tick in 0..50 {
                    let (x, y, fade) = drift(kind, index, tick as f32 * 0.7, 300.0, 90.0);
                    assert!((0.0..=300.0).contains(&x) && (0.0..=90.0).contains(&y) && (0.0..=1.0).contains(&fade), "{kind:?} {x} {y} {fade}");
                }
            }
        }
    }

    #[test]
    fn atlas_decor_mascots_have_every_pose() {
        for (name, _) in MASCOTS {
            for pose in [Pose::Stand, Pose::Blink, Pose::Step, Pose::Sleep] {
                let frame = mascot(name, pose, 3);
                assert_eq!((frame.width, frame.height), (48, 48));
                assert!(frame.pixels.chunks_exact(4).any(|p| p[3] == 255));
            }
            assert_ne!(mascot(name, Pose::Stand, 1).pixels, mascot(name, Pose::Sleep, 1).pixels);
        }
    }
}
