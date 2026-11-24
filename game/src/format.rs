//! How numbers and match times read on screen: one place for every screen and the HUD.
//! Text that is translated lives in the text library (`tr!`); these formats are not.

use canopy_sim::mission::TICKS_PER_SECOND;

/// Seconds of match time one tick lasts (D3).
pub const SECONDS_PER_TICK: f64 = 1.0 / TICKS_PER_SECOND as f64;

/// `1,234,567`.
pub fn thousands(value: u32) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A match time as `m:ss`, minutes counting on past the hour (`75:03`).
pub fn clock(ticks: u32) -> String {
    let seconds = ticks / TICKS_PER_SECOND;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// A match length as `m:ss`, or `h:mm:ss` from an hour on.
pub fn long_clock(ticks: u32) -> String {
    let s = ticks / TICKS_PER_SECOND;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_times_read_as_on_screen() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_234_567), "1,234,567");
        let minute = 60 * TICKS_PER_SECOND;
        assert_eq!(clock(minute + 3 * TICKS_PER_SECOND), "1:03");
        assert_eq!(clock(75 * minute), "75:00");
        assert_eq!(long_clock(75 * minute), "1:15:00");
        assert_eq!(long_clock(59 * minute), "59:00");
    }
}
