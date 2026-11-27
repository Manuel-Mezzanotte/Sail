//! The Mac's local time, read with `localtime_r`, and its Italian names.

use std::time::{SystemTime, UNIX_EPOCH};

#[repr(C)]
struct Tm {
    sec: i32,
    min: i32,
    hour: i32,
    mday: i32,
    mon: i32,
    year: i32,
    wday: i32,
    yday: i32,
    isdst: i32,
    gmtoff: i64,
    zone: *const std::ffi::c_char,
}

unsafe extern "C" {
    fn localtime_r(time: *const i64, result: *mut Tm) -> *mut Tm;
}

/// A moment in the Mac's time zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    /// 1 to 12.
    pub month: u32,
    pub day: u32,
    /// 0 Sunday to 6 Saturday.
    pub weekday: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

const WEEKDAYS: [&str; 7] = ["domenica", "lunedì", "martedì", "mercoledì", "giovedì", "venerdì", "sabato"];
const MONTHS: [&str; 12] = [
    "gennaio", "febbraio", "marzo", "aprile", "maggio", "giugno", "luglio", "agosto", "settembre", "ottobre",
    "novembre", "dicembre",
];

pub fn now() -> LocalTime {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default();
    at(seconds)
}

/// A moment given in seconds since 1970, in the Mac's time zone.
pub fn at(seconds: u64) -> LocalTime {
    let seconds = seconds as i64;
    let mut tm = Tm {
        sec: 0,
        min: 0,
        hour: 0,
        mday: 1,
        mon: 0,
        year: 70,
        wday: 4,
        yday: 0,
        isdst: 0,
        gmtoff: 0,
        zone: std::ptr::null(),
    };
    // SAFETY: both pointers are valid for the call; on failure `tm` keeps
    // the epoch it was given.
    unsafe { localtime_r(&seconds, &mut tm) };
    LocalTime {
        year: tm.year + 1900,
        month: (tm.mon + 1) as u32,
        day: tm.mday as u32,
        weekday: tm.wday as u32,
        hour: tm.hour as u32,
        minute: tm.min as u32,
        second: tm.sec as u32,
    }
}

impl LocalTime {
    /// `2026-11-27 15:30:00`, for logs.
    pub fn stamp(&self) -> String {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// `2026-11-27`, to know when a new day starts.
    pub fn day_key(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// `15:30`.
    pub fn clock(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    /// `venerdì 27 novembre`.
    pub fn date(&self) -> String {
        format!(
            "{} {} {}",
            WEEKDAYS[self.weekday as usize % 7],
            self.day,
            MONTHS[(self.month as usize + 11) % 12]
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_in_italian() {
        let time = LocalTime {
            year: 2026,
            month: 11,
            day: 27,
            weekday: 5,
            hour: 9,
            minute: 5,
            second: 0,
        };
        assert_eq!(time.clock(), "09:05");
        assert_eq!(time.date(), "venerdì 27 novembre");
        assert_eq!(time.day_key(), "2026-11-27");
        assert_eq!(time.stamp(), "2026-11-27 09:05:00");
    }

    #[test]
    fn now_is_a_real_date() {
        let time = now();
        assert!(time.year >= 2026 && (1..=12).contains(&time.month) && time.hour < 24);
    }
}
