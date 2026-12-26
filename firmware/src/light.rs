//! Brightness of the backlight, chosen on a panel that is opened by swiping up.

pub const LEVELS: u8 = 5;
/// The panel hides the ride, so it goes away by itself this long after the last touch.
pub const OPEN_MS: u64 = 4000;

/// Share of the time the backlight is on, in thousandths. Dim light needs smaller steps to look even.
const DUTY: [u32; LEVELS as usize] = [80, 180, 350, 620, 1000];

/// A stored level, or full brightness for anything else.
pub fn from_stored(level: Option<u8>) -> u8 {
    level.filter(|level| (1..=LEVELS).contains(level)).unwrap_or(LEVELS)
}

/// The upper half of the screen is brighter, the lower half darker.
pub fn tapped(level: u8, y: i32) -> u8 {
    if y < 120 { (level + 1).min(LEVELS) } else { level.saturating_sub(1).max(1) }
}

pub fn percent(level: u8) -> u32 {
    u32::from(level) * 100 / u32::from(LEVELS)
}

pub fn duty(level: u8, most: u32) -> u32 {
    DUTY[usize::from(level.clamp(1, LEVELS)) - 1] * most / 1000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_lit_and_within_the_levels() {
        assert_eq!([None, Some(0), Some(1), Some(5), Some(6)].map(from_stored), [5, 5, 1, 5, 5]);
        assert_eq!((tapped(3, 30), tapped(3, 210), tapped(5, 30), tapped(1, 210)), (4, 2, 5, 1));
        assert_eq!((percent(1), percent(3), percent(5)), (20, 60, 100));
        let duties = [1, 2, 3, 4, 5].map(|level| duty(level, 256));
        assert!(duties[0] > 0 && duties.windows(2).all(|two| two[0] < two[1]) && duties[4] == 256);
    }
}
