//! the bars of the card: how strong each group of sounds is from the lowest to the highest
//!
//! the numbers are those of the bar at the foot of Riff (the classic analyser of Winamp as Spotifast wrote it)
//! Spotifast is Copyright (c) 2026 Carmine Paolino and is distributed under the MIT license
//! (the notice is in `packaging/licenses/spotifast-MIT.txt`)

use std::f32::consts::TAU;
use std::time::{Duration, Instant};

/// samples in one look at the sound (at 44100 per second)
pub const SAMPLES: usize = 512;
const BINS: usize = SAMPLES / 2;
/// one column for each semitone and two of them in each bar of the card
const COLUMNS: usize = 75;
pub const BARS: usize = COLUMNS / 2;
/// what fills a bar
const FULL: f32 = 15.0;
/// heights per second
const FALL: f32 = 12.0 / 16.0 / FULL / 0.016_667;
/// how long the cap of a bar waits and how it falls after that
const HOLD: f32 = 0.35;
const GRAVITY: f32 = 2.4;
/// a quiet volume moves the bars as much as a loud one (but silence is never made louder)
const WANTED: f32 = 0.7;
const QUIETEST: f32 = 0.05;

pub struct Spectrum {
    pub level: [f32; BARS],
    pub cap: [f32; BARS],
    held: [f32; BARS],
    speed: [f32; BARS],
    /// the loudest of late
    ceiling: f32,
    last: Option<Instant>,
}

impl Default for Spectrum {
    fn default() -> Self {
        Self { level: [0.0; BARS], cap: [0.0; BARS], held: [0.0; BARS], speed: [0.0; BARS], ceiling: QUIETEST, last: None }
    }
}

impl Spectrum {
    /// one step with the newest samples (up at once and down at a steady pace whatever the time between steps is)
    pub fn step(&mut self, samples: &[f32], now: Instant) {
        let elapsed = self.last.map_or(Duration::from_millis(16), |last| now.saturating_duration_since(last)).min(Duration::from_millis(250)).as_secs_f32();
        self.last = Some(now);
        let loudest = samples.iter().fold(0.0_f32, |loudest, sample| loudest.max(sample.abs()));
        self.ceiling = loudest.max(self.ceiling * (1.0 - 0.25 * elapsed)).max(QUIETEST);
        let gain = 2.0 * WANTED / self.ceiling;
        let columns = columns(&magnitudes(samples, gain));
        for bar in 0..BARS {
            let target = columns[bar * 2].max(columns[bar * 2 + 1]).min(FULL) / FULL;
            let level = (self.level[bar] - FALL * elapsed).max(target);
            let level = if level < 0.01 { 0.0 } else { level };
            self.level[bar] = level;
            if level >= self.cap[bar] {
                (self.cap[bar], self.held[bar], self.speed[bar]) = (level, 0.0, 0.0);
            } else if self.held[bar] < HOLD {
                self.held[bar] += elapsed;
            } else {
                self.speed[bar] += GRAVITY * elapsed;
                self.cap[bar] = (self.cap[bar] - self.speed[bar] * elapsed).max(level);
            }
            if self.cap[bar] < 0.01 {
                self.cap[bar] = 0.0;
            }
        }
    }

    /// how strong the low sounds are
    pub fn bass(&self) -> f32 {
        self.level[..BARS / 8].iter().sum::<f32>() / (BARS / 8) as f32
    }

    /// nothing left to animate
    pub fn is_flat(&self) -> bool {
        self.level.iter().chain(&self.cap).all(|value| *value == 0.0)
    }
}

/// how strong each frequency is (a plain radix two transform under a Hann window)
fn magnitudes(samples: &[f32], gain: f32) -> [f32; BINS] {
    let (mut real, mut imaginary) = ([0.0_f32; SAMPLES], [0.0_f32; SAMPLES]);
    let bits = SAMPLES.trailing_zeros();
    for (index, sample) in samples.iter().take(SAMPLES).enumerate() {
        let window = 0.5 - 0.5 * (index as f32 / SAMPLES as f32 * TAU).cos();
        real[index.reverse_bits() >> (usize::BITS - bits)] = sample * gain * window;
    }
    let mut size = 2;
    while size <= SAMPLES {
        let half = size / 2;
        for turn in 0..half {
            let (sin, cos) = (-TAU * turn as f32 / size as f32).sin_cos();
            for low in (turn..SAMPLES).step_by(size) {
                let high = low + half;
                let (r, i) = (cos * real[high] - sin * imaginary[high], cos * imaginary[high] + sin * real[high]);
                (real[high], imaginary[high]) = (real[low] - r, imaginary[low] - i);
                (real[low], imaginary[low]) = (real[low] + r, imaginary[low] + i);
            }
        }
        size *= 2;
    }
    std::array::from_fn(|bin| real[bin].hypot(imaginary[bin]) * 0.5)
}

/// the strength of each semitone (its edges fall between two frequencies so they are read through a curve)
fn columns(bins: &[f32; BINS]) -> [f32; COLUMNS] {
    let scale = 255.0 / 2_f32.powf(COLUMNS as f32 / 12.0);
    let edge = |column: usize| (2_f32.powf(column as f32 / 12.0) - 1.0) * scale + 1.0;
    let at = |bin: usize| bins.get(bin).copied().unwrap_or(0.0);
    let between = |bin: usize, x: f32| {
        let (before, here, next, after) = (at(bin.saturating_sub(1)), at(bin), at(bin + 1), at(bin + 2));
        let first = 0.5 * (next - before);
        let third = 1.5 * (here - next) + 0.5 * (after - before);
        let second = before - here + first - third;
        ((third * x + second) * x + first) * x + here
    };
    std::array::from_fn(|column| {
        let (low, high) = (edge(column), edge(column + 1));
        let (start, end) = (low as usize, (high as usize).min(BINS - 1));
        let mut sum = 0.0;
        for bin in start..=end {
            let (from, to) = (low.max(bin as f32), high.min(bin as f32 + 1.0));
            sum += if to - from >= 1.0 { at(bin) } else { between(bin, from - bin as f32) * (to - from).max(0.0) };
        }
        sum.clamp(0.0, 255.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, loud: f32) -> Vec<f32> {
        (0..SAMPLES).map(|index| (index as f32 / 44_100.0 * hz * TAU).sin() * loud).collect()
    }

    fn strongest(bars: &Spectrum) -> usize {
        (0..BARS).max_by(|a, b| bars.cap[*a].total_cmp(&bars.cap[*b])).unwrap()
    }

    #[test]
    fn atlas_widgets_bars_stand_where_the_sound_is() {
        let now = Instant::now();
        let (mut low, mut high) = (Spectrum::default(), Spectrum::default());
        low.step(&tone(200.0, 0.02), now);
        high.step(&tone(9_000.0, 0.02), now);
        assert!(!low.is_flat() && !high.is_flat());
        assert!(strongest(&low) < 8, "{}", strongest(&low));
        assert!(strongest(&high) > 24, "{}", strongest(&high));
        assert!(low.level[BARS - 1] < 0.2 && high.level[0] < 0.2);
        // the bars stay in their place while the sound goes on
        let before = strongest(&low);
        for step in 1..30 {
            low.step(&tone(200.0, 0.02), now + Duration::from_millis(16 * step));
        }
        assert_eq!(strongest(&low), before);
    }

    #[test]
    fn atlas_widgets_bars_fall_to_rest_at_any_pace() {
        for pace in [8_u64, 33, 100] {
            let start = Instant::now();
            let mut bars = Spectrum::default();
            bars.step(&tone(440.0, 0.8), start);
            assert!(bars.cap.iter().zip(bars.level).all(|(cap, level)| *cap >= level && *cap <= 1.0));
            let mut time = 0;
            while !bars.is_flat() && time < 5_000 {
                time += pace;
                bars.step(&[], start + Duration::from_millis(time));
            }
            assert!((500..2_500).contains(&time), "{time} ms at {pace}");
        }
    }

    #[test]
    fn atlas_widgets_bars_stay_down_in_silence() {
        let mut bars = Spectrum::default();
        bars.step(&[0.0; SAMPLES], Instant::now());
        bars.step(&tone(440.0, 0.000_05), Instant::now());
        assert!(bars.is_flat(), "{:?}", bars.level);
    }
}
