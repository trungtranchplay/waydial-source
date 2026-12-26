//! Finds swipes and taps in the samples of the CST816 touch panel.

/// Far enough not to be a tap or a shaky glove, short enough for a quick flick on 240 pixels.
const DISTANCE: i32 = 45;
/// The panel is silent once the finger is gone, and its last report can get lost.
const GAP_MS: u64 = 250;
/// A finger that wanders further than this is not tapping.
const TAP: i32 = 14;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Swipe {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Default)]
pub struct Swipes {
    start: Option<(i32, i32)>,
    last: u64,
    /// One swipe a touch, however far the finger goes on.
    done: bool,
    /// Where a touch that has not wandered yet would tap.
    tap: Option<(i32, i32)>,
}

impl Swipes {
    /// Takes registers 2 to 6: finger count, then event and position.
    pub fn sample(&mut self, now: u64, data: [u8; 5]) -> Option<Swipe> {
        if now.saturating_sub(self.last) > GAP_MS {
            self.start = None;
        }
        self.last = now;
        let lifted = data[0] & 15 == 0 || data[1] >> 6 == 1;
        let at = |high: u8, low: u8| i32::from(high & 15) << 8 | i32::from(low);
        let (x, y) = (at(data[1], data[2]), at(data[3], data[4]));
        let Some((x0, y0)) = self.start else {
            if !lifted {
                self.start = Some((x, y));
                self.done = false;
                self.tap = Some((x, y));
            }
            return None;
        };
        if lifted {
            self.start = None;
        }
        let (dx, dy) = (x - x0, y - y0);
        // A lift without a finger carries no trustworthy position.
        let trusted = data[0] & 15 != 0 || (x, y) != (0, 0);
        if trusted && dx.abs().max(dy.abs()) > TAP {
            self.tap = None;
        }
        let (along, across) = (dx.abs().max(dy.abs()), dx.abs().min(dy.abs()));
        // A slanted one could mean either way.
        if self.done || !trusted || along < DISTANCE || along < across * 3 / 2 {
            return None;
        }
        self.done = true;
        Some(match dx.abs() > dy.abs() {
            true if dx < 0 => Swipe::Left,
            true => Swipe::Right,
            false if dy < 0 => Swipe::Up,
            false => Swipe::Down,
        })
    }

    /// The tap that has just ended, if any. Ask on every round: the panel may never report the lift.
    pub fn tapped(&mut self, now: u64) -> Option<(i32, i32)> {
        let over = self.start.is_none() || now.saturating_sub(self.last) > GAP_MS;
        if over { self.tap.take() } else { None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(points: &[(u64, i32, i32)]) -> Vec<Swipe> {
        let mut swipes = Swipes::default();
        points
            .iter()
            .filter_map(|&(now, x, y)| swipes.sample(now, [1, 0x80 | (x >> 8) as u8, x as u8, (y >> 8) as u8, y as u8]))
            .collect()
    }

    #[test]
    fn finds_one_swipe_a_touch() {
        assert_eq!(run(&[(0, 200, 120), (30, 150, 125), (60, 90, 130), (90, 30, 130)]), [Swipe::Left]);
        assert_eq!(run(&[(0, 40, 120), (30, 100, 118)]), [Swipe::Right]);
        // A new touch after a silent lift counts again.
        assert_eq!(run(&[(0, 200, 120), (30, 100, 120), (900, 200, 120), (930, 100, 120)]).len(), 2);
    }

    #[test]
    fn finds_one_tap_a_touch() {
        let mut swipes = Swipes::default();
        assert_eq!(swipes.tapped(0), None);
        swipes.sample(0, [1, 0, 120, 0, 147]);
        assert_eq!(swipes.tapped(20), None);
        swipes.sample(60, [0, 0x40, 122, 0, 149]);
        assert_eq!((swipes.tapped(70), swipes.tapped(80)), (Some((120, 147)), None));
        // The lift got lost.
        swipes.sample(1000, [1, 0, 50, 0, 60]);
        assert_eq!((swipes.tapped(1100), swipes.tapped(1300)), (None, Some((50, 60))));
        // Swipes and drags are not taps.
        swipes.sample(2000, [1, 0, 200, 0, 60]);
        assert!(swipes.sample(2030, [1, 0x40, 100, 0, 60]).is_some() && swipes.tapped(3000).is_none());
        swipes.sample(4000, [1, 0, 100, 0, 60]);
        swipes.sample(4030, [1, 0, 100, 0, 120]);
        assert_eq!(swipes.tapped(5000), None);
    }

    #[test]
    fn finds_upright_swipes() {
        assert_eq!(run(&[(0, 120, 220), (30, 124, 160), (60, 126, 90)]), [Swipe::Up]);
        assert_eq!(run(&[(0, 120, 40), (30, 125, 100), (60, 130, 200)]), [Swipe::Down]);
    }

    #[test]
    fn ignores_taps_and_slanted_swipes() {
        assert!(run(&[(0, 120, 120), (30, 128, 121)]).is_empty());
        assert!(run(&[(0, 60, 40), (30, 110, 90), (60, 180, 160)]).is_empty());
        assert!(run(&[(0, 40, 120), (900, 200, 120)]).is_empty());
    }

    #[test]
    fn uses_the_position_of_the_lift() {
        let mut swipes = Swipes::default();
        assert_eq!(swipes.sample(0, [1, 0, 200, 0, 120]), None);
        assert_eq!(swipes.sample(40, [1, 0x40, 120, 0, 120]), Some(Swipe::Left));
        assert_eq!(swipes.sample(60, [1, 0, 200, 0, 120]), None);
        assert_eq!(swipes.sample(80, [0, 0, 0, 0, 0]), None);
    }
}
