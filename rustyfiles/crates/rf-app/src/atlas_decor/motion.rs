//! where a walking or sleeping item is at each moment (only time goes in so it can be tested)

use super::{Behavior, Item, art::Pose};

pub struct Step {
    /// along the island (0 to 1)
    pub x: f32,
    /// logical pixels above its usual height
    pub lift: f32,
    /// walking toward the left
    pub backwards: bool,
    pub pose: Pose,
}

/// a lively item walks and then rests in a cycle of this many milliseconds
const CYCLE: u64 = 12_000;
const WALKING: u64 = 8_000;
/// it falls asleep after this long without anyone at the computer
const SLEEPY_AFTER: u64 = 90;

/// `width` of the island in logical pixels
pub fn motion(item: &Item, width: f32, elapsed: u64, idle: u64) -> Step {
    let still = Step { x: item.x, lift: 0.0, backwards: false, pose: blinking(elapsed, item.id) };
    if item.paused {
        return Step { pose: Pose::Stand, ..still };
    }
    let walked = match item.behavior {
        Behavior::Still => return still,
        Behavior::Sleep => return Step { pose: Pose::Sleep, ..still },
        Behavior::Walk => elapsed,
        Behavior::Lively => {
            if idle >= SLEEPY_AFTER {
                return Step { pose: Pose::Sleep, ..still };
            }
            elapsed / CYCLE * WALKING + (elapsed % CYCLE).min(WALKING)
        }
    };
    let resting = item.behavior == Behavior::Lively && elapsed % CYCLE >= WALKING;
    // 30 logical pixels a second at normal speed and there and back along the island
    let pixels = walked as f32 / 1000.0 * 30.0 * item.speed as f32 / 100.0;
    let way = (item.x + pixels / width.max(1.0)).rem_euclid(2.0);
    let (x, backwards) = if way <= 1.0 { (way, false) } else { (2.0 - way, true) };
    if resting {
        return Step { x, backwards, ..still };
    }
    let step = (walked / 220) % 2 == 1;
    Step { x, lift: if step { 2.0 } else { 0.0 }, backwards, pose: if step { Pose::Step } else { Pose::Stand } }
}

/// eyes closed for a moment every few seconds
fn blinking(elapsed: u64, id: u32) -> Pose {
    if (elapsed + u64::from(id) * 700) % 3_600 < 160 { Pose::Blink } else { Pose::Stand }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(behavior: Behavior) -> Item {
        Item { behavior, x: 0.0, ..Item::default() }
    }

    #[test]
    fn atlas_decor_walkers_go_there_and_back() {
        let walker = item(Behavior::Walk);
        let at = |ms: u64| motion(&walker, 300.0, ms, 0);
        assert_eq!(at(0).x, 0.0);
        assert!((at(5_000).x - 0.5).abs() < 0.01 && !at(5_000).backwards);
        assert!((at(15_000).x - 0.5).abs() < 0.01 && at(15_000).backwards);
        assert!((0..60).all(|second| (0.0..=1.0).contains(&at(second * 1000).x)));
    }

    #[test]
    fn atlas_decor_lively_items_rest_and_sleep() {
        let lively = item(Behavior::Lively);
        assert_eq!(motion(&lively, 300.0, 9_000, 0).x, motion(&lively, 300.0, 11_000, 0).x);
        assert_eq!(motion(&lively, 300.0, 1_000, 120).pose, Pose::Sleep);
        assert_eq!(motion(&item(Behavior::Sleep), 300.0, 1_000, 0).pose, Pose::Sleep);
        let still = motion(&item(Behavior::Still), 300.0, 50_000, 500);
        assert_eq!((still.x, still.lift), (0.0, 0.0));
    }
}
