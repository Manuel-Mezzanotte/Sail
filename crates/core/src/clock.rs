//! A moment in the computer's own time zone, as each system's crate reads
//! it (`platform::system::local_time`), and its Italian names.

const WEEKDAYS: [&str; 7] = ["domenica", "lunedì", "martedì", "mercoledì", "giovedì", "venerdì", "sabato"];
const MONTHS: [&str; 12] = [
    "gennaio", "febbraio", "marzo", "aprile", "maggio", "giugno", "luglio", "agosto", "settembre", "ottobre",
    "novembre", "dicembre",
];

/// A moment in the local time zone.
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

impl LocalTime {
    /// 1 January 1970, what a system answers when it cannot tell.
    pub const EPOCH: Self = Self { year: 1970, month: 1, day: 1, weekday: 4, hour: 0, minute: 0, second: 0 };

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
}
