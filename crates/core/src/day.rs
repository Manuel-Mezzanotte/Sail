//! The day's panels, without the window: dates, activities written in
//! words («domani alle 10 chiamare Marco»), and the time spent on each
//! site.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

// MARK: Dates

/// A day of the calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Date {
    pub year: i32,
    /// 1 to 12.
    pub month: u32,
    pub day: u32,
}

/// A day and a time of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Moment {
    pub date: Date,
    pub hour: u32,
    pub minute: u32,
}

const WEEKDAYS: [&str; 7] = ["domenica", "lunedì", "martedì", "mercoledì", "giovedì", "venerdì", "sabato"];
const SHORT_WEEKDAYS: [&str; 7] = ["dom", "lun", "mar", "mer", "gio", "ven", "sab"];
const MONTHS: [&str; 12] = [
    "gennaio", "febbraio", "marzo", "aprile", "maggio", "giugno", "luglio", "agosto", "settembre", "ottobre",
    "novembre", "dicembre",
];
const SHORT_MONTHS: [&str; 12] = ["gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic"];

impl Date {
    pub fn new(year: i32, month: u32, day: u32) -> Self {
        Self { year, month, day }
    }

    /// Days since 1970-01-01 (Howard Hinnant's civil calendar).
    pub fn days(self) -> i64 {
        let y = i64::from(self.year) - i64::from(self.month <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = i64::from(self.month);
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    pub fn from_days(days: i64) -> Self {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
        Self { year, month, day }
    }

    pub fn add_days(self, days: i64) -> Self {
        Self::from_days(self.days() + days)
    }

    /// 0 Sunday to 6 Saturday.
    pub fn weekday(self) -> u32 {
        (self.days() + 4).rem_euclid(7) as u32
    }

    /// `2026-11-27`.
    pub fn key(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    pub fn from_key(key: &str) -> Option<Self> {
        let mut parts = key.split('-');
        let year = parts.next()?.parse().ok()?;
        let month = parts.next()?.parse().ok()?;
        let day = parts.next()?.parse().ok()?;
        valid(year, month, day).then_some(Self { year, month, day })
    }

    /// `ven 27 nov`.
    pub fn short(self) -> String {
        format!(
            "{} {} {}",
            SHORT_WEEKDAYS[self.weekday() as usize],
            self.day,
            SHORT_MONTHS[(self.month as usize + 11) % 12]
        )
    }

    /// `venerdì 27 novembre`.
    pub fn long(self) -> String {
        format!("{} {} {}", WEEKDAYS[self.weekday() as usize], self.day, MONTHS[(self.month as usize + 11) % 12])
    }
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        _ => 28,
    }
}

fn valid(year: i32, month: u32, day: u32) -> bool {
    (1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month)
}

impl Moment {
    /// Minutes since 1970, to compare and to add.
    fn minutes(self) -> i64 {
        self.date.days() * 1440 + i64::from(self.hour) * 60 + i64::from(self.minute)
    }

    fn from_minutes(minutes: i64) -> Self {
        let days = minutes.div_euclid(1440);
        let rest = minutes.rem_euclid(1440);
        Self { date: Date::from_days(days), hour: (rest / 60) as u32, minute: (rest % 60) as u32 }
    }
}

// MARK: Activities written in words

/// When an activity is due: a day, and maybe a time of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Due {
    pub date: Date,
    /// Hour and minute.
    pub time: Option<(u32, u32)>,
}

impl Due {
    fn moment(self) -> Moment {
        let (hour, minute) = self.time.unwrap_or((23, 59));
        Moment { date: self.date, hour, minute }
    }
}

/// Words that only tie a date to the sentence: they go with it.
const TIES: &[&str] = &["il", "per", "entro", "di", "a", "alle", "all'", "ore", "h", "lo", "la", "le", "da"];

/// A small number written as a word or with digits.
fn number(word: &str) -> Option<i64> {
    let words = [
        "zero", "un", "uno", "una", "due", "tre", "quattro", "cinque", "sei", "sette", "otto", "nove", "dieci",
    ];
    let values = [0, 1, 1, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
    if let Some(index) = words.iter().position(|candidate| *candidate == word) {
        return Some(values[index]);
    }
    word.parse::<i64>().ok().filter(|value| (0..=999).contains(value))
}

fn weekday_of(word: &str) -> Option<u32> {
    let plain = word.replace('ì', "i");
    ["domenica", "lunedi", "martedi", "mercoledi", "giovedi", "venerdi", "sabato"]
        .iter()
        .position(|day| *day == plain)
        .map(|index| index as u32)
}

fn month_of(word: &str) -> Option<u32> {
    MONTHS
        .iter()
        .position(|month| *month == word)
        .or_else(|| SHORT_MONTHS.iter().position(|month| *month == word))
        .map(|index| index as u32 + 1)
}

/// `10`, `10:30`, `10.30`, `9,15`: an hour and minute.
fn clock(word: &str) -> Option<(u32, u32)> {
    let (hour, minute) = match word.split_once([':', '.', ',']) {
        Some((hour, minute)) if minute.len() == 2 => (hour.parse().ok()?, minute.parse().ok()?),
        Some(_) => return None,
        None => (word.parse().ok()?, 0),
    };
    (hour < 24 && minute < 60).then_some((hour, minute))
}

/// `5/12`, `5/12/2026`, `5-12`: a day of a month.
fn numeric_date(word: &str, today: Date) -> Option<Date> {
    let parts: Vec<&str> = word.split(['/', '-']).collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let day: u32 = parts[0].parse().ok()?;
    let month: u32 = parts[1].parse().ok()?;
    let year = match parts.get(2) {
        Some(year) => {
            let year: i32 = year.parse().ok()?;
            if year < 100 { 2000 + year } else { year }
        }
        None => next_year_for(today, month, day),
    };
    valid(year, month, day).then_some(Date::new(year, month, day))
}

/// The year in which `month`/`day` comes next, today included.
fn next_year_for(today: Date, month: u32, day: u32) -> i32 {
    if (month, day) < (today.month, today.day) { today.year + 1 } else { today.year }
}

/// Reads when an activity is due from its words: «domani alle 10 chiamare
/// Marco» is «chiamare Marco», due tomorrow at 10. The words about the date
/// leave the text.
pub fn parse_activity(text: &str, now: Moment) -> (String, Option<Due>) {
    let words: Vec<&str> = text.split_whitespace().collect();
    let lower: Vec<String> = words
        .iter()
        .map(|word| word.to_lowercase().trim_matches(|c: char| c == ',' || c == ';' || c == '!' || c == '?').to_string())
        .collect();
    let mut used = vec![false; words.len()];
    let today = now.date;
    let mut date: Option<Date> = None;
    let mut time: Option<(u32, u32)> = None;
    // Morning, afternoon or evening, to place an hour: 0, 12 or none.
    let mut part: Option<(u32, (u32, u32))> = None;
    let mut relative: Option<Moment> = None;

    let mut i = 0;
    while i < words.len() {
        let word = lower[i].as_str();
        let next = lower.get(i + 1).map(String::as_str);
        let after = lower.get(i + 2).map(String::as_str);
        let mut take = 0;
        match word {
            "oggi" => (date, take) = (Some(today), 1),
            "domani" => (date, take) = (Some(today.add_days(1)), 1),
            "dopodomani" => (date, take) = (Some(today.add_days(2)), 1),
            "stamattina" | "stamani" => (date, part, take) = (Some(today), Some((0, (9, 0))), 1),
            "stasera" => (date, part, take) = (Some(today), Some((12, (20, 0))), 1),
            "stanotte" => (date, part, take) = (Some(today), Some((12, (23, 0))), 1),
            "domattina" => (date, part, take) = (Some(today.add_days(1)), Some((0, (9, 0))), 1),
            "mattina" | "mattino" => (part, take) = (Some((0, (9, 0))), 1),
            "pomeriggio" => (part, take) = (Some((12, (15, 0))), 1),
            "sera" => (part, take) = (Some((12, (20, 0))), 1),
            "mezzogiorno" => (time, take) = (Some((12, 0)), 1),
            "prossimo" | "prossima" if next.and_then(weekday_of).is_some() => {
                let target = next.and_then(weekday_of).unwrap_or(0);
                let ahead = (i64::from(target) - i64::from(today.weekday())).rem_euclid(7);
                date = Some(today.add_days(if ahead == 0 { 7 } else { ahead }));
                take = 2;
            }
            "tra" | "fra" => {
                let amount = next.and_then(|next| {
                    if next == "mezz'ora" { Some(30) } else { number(next) }
                });
                let unit = if next == Some("mezz'ora") { Some("minuti") } else { after };
                if let (Some(amount), Some(unit)) = (amount, unit) {
                    let minutes = match unit {
                        "minuto" | "minuti" | "min" => Some(amount),
                        "ora" | "ore" => Some(amount * 60),
                        "giorno" | "giorni" => Some(amount * 1440),
                        "settimana" | "settimane" => Some(amount * 7 * 1440),
                        _ => None,
                    };
                    if let Some(minutes) = minutes {
                        let moment = Moment::from_minutes(now.minutes() + minutes);
                        if minutes < 1440 {
                            relative = Some(moment);
                        } else {
                            date = Some(moment.date);
                        }
                        take = if next == Some("mezz'ora") { 2 } else { 3 };
                    }
                }
            }
            _ => {
                if let Some(weekday) = weekday_of(word) {
                    let ahead = (i64::from(weekday) - i64::from(today.weekday())).rem_euclid(7);
                    date = Some(today.add_days(if ahead == 0 { 7 } else { ahead }));
                    take = 1;
                } else if let (Some(day), Some(month)) = (
                    word.parse::<u32>().ok().filter(|day| (1..=31).contains(day)),
                    next.and_then(month_of),
                ) {
                    // «5 dicembre», «5 dicembre 2027».
                    let year_given = after.and_then(|year| year.parse::<i32>().ok()).filter(|year| *year >= 2000);
                    let year = year_given.unwrap_or_else(|| next_year_for(today, month, day));
                    if valid(year, month, day) {
                        date = Some(Date::new(year, month, day));
                        take = if year_given.is_some() { 3 } else { 2 };
                    }
                } else if word.contains(['/', '-']) && word.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                    if let Some(found) = numeric_date(word, today) {
                        date = Some(found);
                        take = 1;
                    }
                } else if matches!(word, "alle" | "ore" | "h" | "all'una") || word.starts_with("all'") {
                    // «alle 10», «alle 10:30», «alle 10 e mezza», «all'una».
                    let (target, skip) = if let Some(rest) = word.strip_prefix("all'") {
                        (if rest == "una" { Some("1") } else { Some(rest) }, 0)
                    } else {
                        (next, 1)
                    };
                    if let Some(found) = target.and_then(clock).or_else(|| target.and_then(number).filter(|hour| *hour < 24).map(|hour| (hour as u32, 0))) {
                        let mut found = found;
                        take = 1 + skip;
                        let tail = lower.get(i + take).map(String::as_str);
                        let tail2 = lower.get(i + take + 1).map(String::as_str);
                        if tail == Some("e") && matches!(tail2, Some("mezza" | "mezzo")) {
                            found.1 = 30;
                            take += 2;
                        } else if tail == Some("e") && tail2 == Some("un") && lower.get(i + take + 2).map(String::as_str) == Some("quarto") {
                            found.1 = 15;
                            take += 3;
                        }
                        time = Some(found);
                    }
                } else if word.contains(':')
                    && let Some(found) = clock(word)
                {
                    time = Some(found);
                    take = 1;
                }
            }
        }
        if take > 0 {
            let end = (i + take).min(words.len());
            used[i..end].fill(true);
            // The little words that tie it to the sentence go too.
            let mut back = i;
            while back > 0 && !used[back - 1] && TIES.contains(&lower[back - 1].as_str()) {
                used[back - 1] = true;
                back -= 1;
            }
            i += take;
        } else {
            i += 1;
        }
    }

    let rest: Vec<&str> = words
        .iter()
        .zip(&used)
        .filter(|(_, used)| !**used)
        .map(|(word, _)| *word)
        .collect();
    let text = rest.join(" ").trim_matches(|c: char| c == ',' || c == '-' || c.is_whitespace()).to_string();

    if let Some(moment) = relative {
        return (text, Some(Due { date: moment.date, time: Some((moment.hour, moment.minute)) }));
    }
    // A part of the day places the hour: «alle 8 di sera» is 20:00.
    if let Some((shift, default)) = part {
        time = Some(match time {
            Some((hour, minute)) if hour < 12 && shift == 12 => (hour + 12, minute),
            Some(found) => found,
            None => default,
        });
    }
    let due = match (date, time) {
        (Some(date), time) => Some(Due { date, time }),
        // A time alone: today, or tomorrow if it has passed.
        (None, Some((hour, minute))) => {
            let passed = (hour, minute) <= (now.hour, now.minute);
            Some(Due { date: if passed { today.add_days(1) } else { today }, time: Some((hour, minute)) })
        }
        (None, None) => None,
    };
    (text, due)
}

/// What an activity written in words says: its text, when it is due, the
/// list named with `#` and how much it matters, with `!` to `!!!`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Reading {
    pub text: String,
    pub due: Option<Due>,
    pub list: Option<String>,
    pub priority: u8,
}

/// Reads an activity as it is typed: «domani alle 10 chiamare Marco
/// #lavoro !!» is «chiamare Marco», due tomorrow at 10, in the list
/// «lavoro», of priority 2.
pub fn read_activity(text: &str, now: Moment) -> Reading {
    let mut list = None;
    let mut priority = 0u8;
    let mut rest = Vec::new();
    for word in text.split_whitespace() {
        if let Some(name) = word.strip_prefix('#').filter(|name| !name.is_empty() && !name.starts_with('#')) {
            list = Some(name.trim_end_matches([',', ';', '.']).to_string());
        } else if !word.is_empty() && word.chars().all(|c| c == '!') {
            priority = priority.max(word.len().min(3) as u8);
        } else {
            rest.push(word);
        }
    }
    let (text, due) = parse_activity(&rest.join(" "), now);
    Reading { text, due, list, priority }
}

/// A page an activity was written about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub url: String,
    pub title: String,
}

/// An activity of the list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    pub id: u64,
    pub text: String,
    #[serde(default)]
    pub due: Option<Due>,
    #[serde(default)]
    pub done: bool,
    /// The list it belongs to; none is the inbox.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<String>,
    /// 0 none, 1 low, 2 medium, 3 high.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub priority: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<Page>,
}

fn is_zero(value: &u8) -> bool {
    *value == 0
}

/// Where an activity goes in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Overdue,
    Today,
    Tomorrow,
    Later,
    Someday,
    Done,
}

impl Group {
    pub const ALL: [Group; 6] = [Group::Overdue, Group::Today, Group::Tomorrow, Group::Later, Group::Someday, Group::Done];

    pub fn title(self) -> &'static str {
        match self {
            Group::Overdue => "Scadute",
            Group::Today => "Oggi",
            Group::Tomorrow => "Domani",
            Group::Later => "Più avanti",
            Group::Someday => "Senza data",
            Group::Done => "Fatte",
        }
    }
}

impl Activity {
    pub fn group(&self, now: Moment) -> Group {
        if self.done {
            return Group::Done;
        }
        let Some(due) = self.due else { return Group::Someday };
        if due.moment() < now {
            Group::Overdue
        } else if due.date == now.date {
            Group::Today
        } else if due.date == now.date.add_days(1) {
            Group::Tomorrow
        } else {
            Group::Later
        }
    }

    /// Earlier first, the more important first at the same time; those
    /// without a date last.
    pub fn order_key(&self) -> (bool, i64, std::cmp::Reverse<u8>, u64) {
        match self.due {
            Some(due) => (false, due.moment().minutes(), std::cmp::Reverse(self.priority), self.id),
            None => (true, 0, std::cmp::Reverse(self.priority), self.id),
        }
    }
}

/// The same, as the composer's chip shows it: «Domani 10:00».
pub fn due_chip(due: Due, today: Date) -> String {
    let label = due_label(due, today);
    let mut chars = label.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => label,
    }
}

/// When an activity is due, in words: «oggi 10:00», «domani», «lun 1 dic».
pub fn due_label(due: Due, today: Date) -> String {
    let day = match due.date.days() - today.days() {
        0 => "oggi".to_string(),
        1 => "domani".to_string(),
        -1 => "ieri".to_string(),
        _ => due.date.short(),
    };
    match due.time {
        Some((hour, minute)) => format!("{day} {hour:02}:{minute:02}"),
        None => day,
    }
}

// MARK: Time on each site

/// Seconds spent on each site, day by day (`2026-11-27`), and in each hour
/// of the day.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SiteTime {
    pub days: BTreeMap<String, BTreeMap<String, u64>>,
    /// The day's seconds hour by hour, 24 of them.
    #[serde(default)]
    pub hours: BTreeMap<String, Vec<u64>>,
}

impl SiteTime {
    /// Counts `seconds` on `site`, in the `hour` (0–23) of `day`.
    pub fn add(&mut self, day: Date, hour: u32, site: &str, seconds: u64) {
        *self.days.entry(day.key()).or_default().entry(site.to_string()).or_default() += seconds;
        let hours = self.hours.entry(day.key()).or_insert_with(|| vec![0; 24]);
        hours.resize(24, 0);
        hours[(hour as usize).min(23)] += seconds;
    }

    /// The day's seconds in each of its 24 hours.
    pub fn hours(&self, day: Date) -> [u64; 24] {
        let mut hours = [0; 24];
        if let Some(kept) = self.hours.get(&day.key()) {
            for (hour, seconds) in kept.iter().take(24).enumerate() {
                hours[hour] = *seconds;
            }
        }
        hours
    }

    /// The sites of the seven days up to `day`, the most visited first.
    pub fn week_sites(&self, day: Date) -> Vec<(String, u64)> {
        let mut sum: BTreeMap<String, u64> = BTreeMap::new();
        for back in 0..7 {
            for (site, seconds) in self.sites(day.add_days(-back)) {
                *sum.entry(site).or_default() += seconds;
            }
        }
        let mut sites: Vec<(String, u64)> = sum.into_iter().collect();
        sites.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        sites
    }

    /// The seven days' seconds together.
    pub fn week_total(&self, day: Date) -> u64 {
        self.week(day).iter().map(|(_, seconds)| seconds).sum()
    }

    /// The day's sites, the most visited first.
    pub fn sites(&self, day: Date) -> Vec<(String, u64)> {
        let mut sites: Vec<(String, u64)> = self
            .days
            .get(&day.key())
            .map(|sites| sites.iter().map(|(site, seconds)| (site.clone(), *seconds)).collect())
            .unwrap_or_default();
        sites.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        sites
    }

    pub fn total(&self, day: Date) -> u64 {
        self.days.get(&day.key()).map(|sites| sites.values().sum()).unwrap_or_default()
    }

    /// The seven days up to `day`, the oldest first.
    pub fn week(&self, day: Date) -> Vec<(Date, u64)> {
        (0..7).rev().map(|back| day.add_days(-back)).map(|day| (day, self.total(day))).collect()
    }

    /// Forgets the days older than `keep` days before `day`.
    pub fn prune(&mut self, day: Date, keep: i64) {
        let oldest = day.add_days(-keep).key();
        self.days.retain(|key, _| *key >= oldest);
        self.hours.retain(|key, _| *key >= oldest);
    }
}

/// `45 s`, `12 min`, `1 h 05 min`.
pub fn duration_label(seconds: u64) -> String {
    match seconds {
        0..=59 => format!("{seconds} s"),
        60..=3599 => format!("{} min", seconds / 60),
        _ => format!("{} h {:02} min", seconds / 3600, seconds % 3600 / 60),
    }
}

/// Whether `host` is `site` or one of its parts (`m.youtube.com` for
/// `youtube.com`).
pub fn host_matches(host: &str, site: &str) -> bool {
    let host = host.trim_start_matches("www.");
    let site = site.trim().trim_start_matches("www.");
    !site.is_empty() && (host == site || host.ends_with(&format!(".{site}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Friday 27 November 2026, 15:30.
    fn now() -> Moment {
        Moment { date: Date::new(2026, 11, 27), hour: 15, minute: 30 }
    }

    /// The text left, and the day (`2026-11-28`) and time read.
    type Read = (String, Option<(String, Option<(u32, u32)>)>);

    fn due(text: &str) -> Read {
        let (text, due) = parse_activity(text, now());
        (text, due.map(|due| (due.date.key(), due.time)))
    }

    #[test]
    fn dates_count_days() {
        assert_eq!(Date::new(1970, 1, 1).days(), 0);
        assert_eq!(Date::from_days(Date::new(2026, 11, 27).days()), Date::new(2026, 11, 27));
        assert_eq!(Date::new(2026, 11, 27).weekday(), 5);
        assert_eq!(Date::new(2026, 12, 31).add_days(1), Date::new(2027, 1, 1));
        assert_eq!(Date::new(2028, 2, 28).add_days(1), Date::new(2028, 2, 29));
        assert_eq!(Date::from_key("2026-11-27"), Some(Date::new(2026, 11, 27)));
        assert_eq!(Date::from_key("2026-02-30"), None);
        assert_eq!(Date::new(2026, 11, 27).short(), "ven 27 nov");
    }

    #[test]
    fn reads_days_and_times() {
        assert_eq!(due("domani alle 10 chiamare Marco"), ("chiamare Marco".into(), Some(("2026-11-28".into(), Some((10, 0))))));
        assert_eq!(due("Pagare la bolletta oggi"), ("Pagare la bolletta".into(), Some(("2026-11-27".into(), None))));
        assert_eq!(due("dentista lunedì alle 9:30"), ("dentista".into(), Some(("2026-11-30".into(), Some((9, 30))))));
        assert_eq!(due("venerdì riunione"), ("riunione".into(), Some(("2026-12-04".into(), None))));
        assert_eq!(due("regalo per il 5 dicembre"), ("regalo".into(), Some(("2026-12-05".into(), None))));
        assert_eq!(due("rinnovo il 3 gennaio"), ("rinnovo".into(), Some(("2027-01-03".into(), None))));
        assert_eq!(due("treno 2/12 alle 7.45"), ("treno".into(), Some(("2026-12-02".into(), Some((7, 45))))));
        assert_eq!(due("cena alle 8 di sera"), ("cena".into(), Some(("2026-11-27".into(), Some((20, 0))))));
        assert_eq!(due("palestra domani pomeriggio"), ("palestra".into(), Some(("2026-11-28".into(), Some((15, 0))))));
        assert_eq!(due("stasera film"), ("film".into(), Some(("2026-11-27".into(), Some((20, 0))))));
        assert_eq!(due("tra 2 ore richiamare"), ("richiamare".into(), Some(("2026-11-27".into(), Some((17, 30))))));
        assert_eq!(due("fra mezz'ora tè"), ("tè".into(), Some(("2026-11-27".into(), Some((16, 0))))));
        assert_eq!(due("tra 3 giorni consegna"), ("consegna".into(), Some(("2026-11-30".into(), None))));
        assert_eq!(due("alle 9 caffè"), ("caffè".into(), Some(("2026-11-28".into(), Some((9, 0))))));
        assert_eq!(due("alle 10 e mezza dopodomani"), ("".into(), Some(("2026-11-29".into(), Some((10, 30))))));
        assert_eq!(due("comprare il latte"), ("comprare il latte".into(), None));
    }

    #[test]
    fn reads_lists_and_priorities() {
        let reading = read_activity("domani alle 10 chiamare Marco #lavoro !!", now());
        assert_eq!(reading.text, "chiamare Marco");
        assert_eq!(reading.list.as_deref(), Some("lavoro"));
        assert_eq!(reading.priority, 2);
        assert_eq!(reading.due.map(|due| due.date.key()), Some("2026-11-28".into()));
        let plain = read_activity("comprare il latte", now());
        assert_eq!((plain.list, plain.priority), (None, 0));
        assert_eq!(read_activity("!!!!! urgente", now()).priority, 3);
        // A lone «#» or «##» is a word like the others.
        assert_eq!(read_activity("punto # due", now()).text, "punto # due");
        assert_eq!(due_chip(Due { date: now().date.add_days(1), time: Some((10, 0)) }, now().date), "Domani 10:00");
    }

    #[test]
    fn groups_activities() {
        let activity = |due: Option<Due>, done| Activity {
            id: 1,
            text: "x".into(),
            due,
            done,
            list: None,
            priority: 0,
            page: None,
        };
        let at = |date: Date, time| Some(Due { date, time });
        let today = now().date;
        assert_eq!(activity(at(today, Some((9, 0))), false).group(now()), Group::Overdue);
        assert_eq!(activity(at(today, Some((18, 0))), false).group(now()), Group::Today);
        assert_eq!(activity(at(today, None), false).group(now()), Group::Today);
        assert_eq!(activity(at(today.add_days(1), None), false).group(now()), Group::Tomorrow);
        assert_eq!(activity(at(today.add_days(5), None), false).group(now()), Group::Later);
        assert_eq!(activity(None, false).group(now()), Group::Someday);
        assert_eq!(activity(None, true).group(now()), Group::Done);
        assert_eq!(due_label(Due { date: today, time: Some((9, 5)) }, today), "oggi 09:05");
        assert_eq!(due_label(Due { date: today.add_days(3), time: None }, today), "lun 30 nov");
    }

    #[test]
    fn counts_time_on_sites() {
        let mut time = SiteTime::default();
        let today = now().date;
        time.add(today, 9, "youtube.com", 600);
        time.add(today, 15, "github.com", 1200);
        time.add(today, 15, "youtube.com", 60);
        time.add(today.add_days(-1), 22, "github.com", 30);
        assert_eq!(time.sites(today)[0], ("github.com".into(), 1200));
        assert_eq!(time.total(today), 1860);
        assert_eq!(time.week(today).last().copied(), Some((today, 1860)));
        assert_eq!(time.week(today)[5].1, 30);
        assert_eq!(time.hours(today)[15], 1260);
        assert_eq!(time.hours(today)[9], 600);
        assert_eq!(time.hours(today.add_days(-1))[22], 30);
        assert_eq!(time.week_sites(today)[0], ("github.com".into(), 1230));
        assert_eq!(time.week_total(today), 1890);
        // Kept from before the hours: the days still read.
        let old: SiteTime = serde_json::from_str(r#"{"days":{"2026-11-27":{"a.it":5}}}"#).unwrap();
        assert_eq!((old.total(today), old.hours(today)[0]), (5, 0));
        time.prune(today, 0);
        assert_eq!((time.days.len(), time.hours.len()), (1, 1));
        assert_eq!(duration_label(42), "42 s");
        assert_eq!(duration_label(754), "12 min");
        assert_eq!(duration_label(3900), "1 h 05 min");
        assert!(host_matches("m.youtube.com", "youtube.com"));
        assert!(host_matches("www.youtube.com", "youtube.com"));
        assert!(!host_matches("notyoutube.com", "youtube.com"));
    }
}
