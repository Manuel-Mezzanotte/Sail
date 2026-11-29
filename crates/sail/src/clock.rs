//! The local time, as the system reads it, and its Italian names.

use std::time::{SystemTime, UNIX_EPOCH};

pub use sail_core::clock::LocalTime;

pub fn now() -> LocalTime {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default();
    at(seconds)
}

/// A moment given in seconds since 1970, in the local time zone.
pub fn at(seconds: u64) -> LocalTime {
    platform::system::local_time(seconds as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn now_is_a_real_date() {
        let time = now();
        assert!(time.year >= 2026 && (1..=12).contains(&time.month) && time.hour < 24);
    }
}
