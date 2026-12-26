//! Times are milliseconds since 1970 UTC. In JSON they are ISO 8601 texts.

use std::fmt;
use std::sync::atomic::{AtomicI64, Ordering};

/// Milliseconds since 1970 UTC. A length of time is an `i64` in milliseconds too.
pub type Time = i64;

pub const SECOND: i64 = 1000;
pub const MINUTE: i64 = 60 * SECOND;
pub const HOUR: i64 = 60 * MINUTE;
pub const DAY: i64 = 24 * HOUR;

/// The start of the year 1. In files and messages it stands for a time that was never set.
pub const MIN: Time = -62_135_596_800_000;
/// The last moment of the year 9999.
pub const MAX: Time = 253_402_300_799_999;

/// A time that was never set, for serde.
pub fn never() -> Time {
    MIN
}

pub const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
pub const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

pub trait Clock: Send + Sync {
    fn now(&self) -> Time;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Time {
        now()
    }
}

/// For tests: stands still until it is told to move.
pub struct FakeClock(AtomicI64);

impl FakeClock {
    pub fn new(at: Time) -> Self {
        FakeClock(AtomicI64::new(at))
    }

    pub fn set(&self, at: Time) {
        self.0.store(at, Ordering::Relaxed);
    }

    pub fn add(&self, ms: i64) {
        self.0.fetch_add(ms, Ordering::Relaxed);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Time {
        self.0.load(Ordering::Relaxed)
    }
}

/// The page of the plugin asks the browser. See `plugin/page/room.js`.
#[cfg(target_family = "wasm")]
mod browser {
    #[link(wasm_import_module = "page")]
    unsafe extern "C" {
        /// Milliseconds since 1970 UTC.
        pub safe fn now() -> f64;
        /// How far the local time is ahead of UTC at that moment, in milliseconds.
        pub safe fn local_offset(at: f64) -> f64;
    }
}

/// The time of this computer's clock.
#[cfg(target_family = "wasm")]
pub fn now() -> Time {
    (browser::now() as Time).clamp(MIN, MAX)
}

/// How far this computer's local time is ahead of UTC at that moment.
#[cfg(target_family = "wasm")]
pub fn local_offset(at: Time) -> i64 {
    (browser::local_offset(at as f64) as i64).clamp(-DAY, DAY)
}

/// The time of this computer's clock.
#[cfg(not(target_family = "wasm"))]
pub fn now() -> Time {
    use std::time::{SystemTime, UNIX_EPOCH};
    let ms = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_millis()).unwrap_or(MAX),
        Err(before) => i64::try_from(before.duration().as_millis()).map_or(MIN, |ms| -ms),
    };
    ms.clamp(MIN, MAX)
}

/// A time as people write it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DateTime {
    pub year: i32,
    /// 1 to 12
    pub month: u32,
    /// 1 to 31
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub ms: u32,
    /// 0 is Monday. See `WEEKDAYS`.
    pub weekday: u32,
    /// Counts the days, to compare dates.
    pub day_number: i64,
}

pub fn utc(at: Time) -> DateTime {
    // A day more on both sides, because a local time can lie outside.
    let at = at.clamp(MIN - DAY, MAX + DAY);
    let (days, rest) = (at.div_euclid(DAY), at.rem_euclid(DAY));
    // Howard Hinnant's calendar: years start in March, and 400 years are always equally long.
    let z = days + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    DateTime {
        year: (yoe + era * 400 + i64::from(month <= 2)) as i32,
        month: month as u32,
        day: (doy - (153 * mp + 2) / 5 + 1) as u32,
        hour: (rest / HOUR) as u32,
        minute: (rest % HOUR / MINUTE) as u32,
        second: (rest % MINUTE / SECOND) as u32,
        ms: (rest % SECOND) as u32,
        weekday: (days + 3).rem_euclid(7) as u32,
        day_number: days,
    }
}

/// On the clock on this computer's wall.
pub fn local(at: Time) -> DateTime {
    utc(at.clamp(MIN, MAX) + local_offset(at))
}

/// How far this computer's local time is ahead of UTC at that moment. 0 if the system does not know.
#[cfg(unix)]
pub fn local_offset(at: Time) -> i64 {
    use std::ffi::{c_char, c_int, c_long};
    // The same on Linux (glibc and musl) and macOS.
    #[repr(C)]
    struct Tm {
        numbers: [c_int; 9],
        gmtoff: c_long,
        zone: *const c_char,
    }
    unsafe extern "C" {
        fn localtime_r(time: *const i64, result: *mut Tm) -> *mut Tm;
    }
    let seconds = at.clamp(MIN, MAX).div_euclid(SECOND);
    let mut tm = Tm { numbers: [0; 9], gmtoff: 0, zone: std::ptr::null() };
    // SAFETY: both pointers are valid for the call, and `Tm` has the layout of `struct tm`.
    if unsafe { localtime_r(&seconds, &mut tm) }.is_null() {
        return 0;
    }
    #[allow(clippy::useless_conversion)] // c_long is smaller on some systems.
    let offset = i64::from(tm.gmtoff);
    if offset.abs() > 24 * 3600 { 0 } else { offset * SECOND }
}

/// How far this computer's local time is ahead of UTC at that moment. 0 if the system does not know.
#[cfg(windows)]
pub fn local_offset(at: Time) -> i64 {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        weekday: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        ms: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SystemTimeToTzSpecificLocalTime(zone: *const u8, utc: *const SystemTime, local: *mut SystemTime) -> i32;
    }
    // Windows counts from 1601.
    let at = at.clamp(-11_644_473_600_000 + DAY, MAX - DAY);
    let t = utc(at);
    let from = SystemTime {
        year: t.year as u16,
        month: t.month as u16,
        weekday: 0,
        day: t.day as u16,
        hour: t.hour as u16,
        minute: t.minute as u16,
        second: t.second as u16,
        ms: t.ms as u16,
    };
    let mut to = SystemTime::default();
    // SAFETY: both pointers are valid for the call. No zone means the current one, with
    // this year's rules. That is right for the days that we show, and the function that knows older rules is missing in Wine.
    if unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &from, &mut to) } == 0 {
        return 0;
    }
    from_parts(to.year.into(), to.month.into(), to.day.into(), to.hour.into(), to.minute.into(), to.second.into(), to.ms.into()).map_or(0, |l| l - at)
}

/// The moment of a date and time in UTC. None if there is no such date.
pub fn from_parts(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32, ms: u32) -> Option<Time> {
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 || ms > 999 {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let length = match month {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if !(1..=length).contains(&day) {
        return None;
    }
    let y = i64::from(year) - i64::from(month <= 2);
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * ((i64::from(month) + 9) % 12) + 2) / 5 + i64::from(day) - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    Some(days * DAY + i64::from(hour) * HOUR + i64::from(minute) * MINUTE + i64::from(second) * SECOND + i64::from(ms))
}

/// As it is in files and messages: `2026-01-01T12:00:00.123+00:00`, without zeros at the end of the fraction.
pub fn format(at: Time) -> String {
    Iso(at).to_string()
}

struct Iso(Time);

impl fmt::Display for Iso {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let t = utc(self.0.clamp(MIN, MAX));
        write!(f, "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", t.year, t.month, t.day, t.hour, t.minute, t.second)?;
        match t.ms {
            0 => {}
            ms if ms % 100 == 0 => write!(f, ".{}", ms / 100)?,
            ms if ms % 10 == 0 => write!(f, ".{:02}", ms / 10)?,
            ms => write!(f, ".{ms:03}")?,
        }
        f.write_str("+00:00")
    }
}

/// Reads ISO 8601 with any number of digits in the fraction, and `Z`, an offset or nothing (UTC).
pub fn parse(text: &str) -> Option<Time> {
    let mut rest = text.as_bytes();
    let year = digits(&mut rest, 4)?;
    skip(&mut rest, b'-')?;
    let month = digits(&mut rest, 2)?;
    skip(&mut rest, b'-')?;
    let day = digits(&mut rest, 2)?;
    if rest.is_empty() {
        return from_parts(year as i32, month, day, 0, 0, 0, 0);
    }
    skip(&mut rest, b'T')?;
    let hour = digits(&mut rest, 2)?;
    skip(&mut rest, b':')?;
    let minute = digits(&mut rest, 2)?;
    let (mut second, mut ms) = (0, 0);
    if skip(&mut rest, b':').is_some() {
        second = digits(&mut rest, 2)?;
        if skip(&mut rest, b'.').is_some() {
            let length = rest.iter().take_while(|b| b.is_ascii_digit()).count();
            if length == 0 {
                return None;
            }
            for i in 0..3 {
                ms = ms * 10 + rest.get(i).filter(|_| i < length).map_or(0, |b| u32::from(b - b'0'));
            }
            rest = rest.get(length..)?;
        }
    }
    let at = from_parts(year as i32, month, day, hour, minute, second, ms)?;
    let sign = match rest {
        [] | [b'Z'] => return Some(at),
        [b'+', ..] => 1,
        [b'-', ..] => -1,
        _ => return None,
    };
    rest = rest.get(1..)?;
    let hours = digits(&mut rest, 2)?;
    let minutes = if skip(&mut rest, b':').is_some() { digits(&mut rest, 2)? } else { 0 };
    if !rest.is_empty() || hours > 14 || minutes > 59 {
        return None;
    }
    let at = at - sign * (i64::from(hours) * HOUR + i64::from(minutes) * MINUTE);
    (MIN..=MAX).contains(&at).then_some(at)
}

fn digits(rest: &mut &[u8], count: usize) -> Option<u32> {
    let (number, after) = rest.split_at_checked(count)?;
    *rest = after;
    number.iter().try_fold(0, |sum, b| b.is_ascii_digit().then(|| sum * 10 + u32::from(b - b'0')))
}

fn skip(rest: &mut &[u8], what: u8) -> Option<()> {
    *rest = rest.strip_prefix(&[what])?;
    Some(())
}

/// For `#[serde(with = "time::iso")]`.
pub mod iso {
    use super::{Iso, Time};
    use serde::{Deserializer, Serializer};

    struct Reader;

    impl serde::de::Visitor<'_> for Reader {
        type Value = Time;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a time in ISO 8601")
        }
        fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<Time, E> {
            super::parse(text).ok_or_else(|| E::custom("not a time"))
        }
    }

    pub fn serialize<S: Serializer>(at: &Time, to: S) -> Result<S::Ok, S::Error> {
        to.collect_str(&Iso(*at))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Time, D::Error> {
        from.deserialize_str(Reader)
    }

    /// For `Option<Time>`. Add `default` and `skip_serializing_if = "Option::is_none"`.
    pub mod option {
        use super::{Iso, Time};
        use serde::{Deserialize, Deserializer, Serializer};

        struct Moment(Time);

        impl<'de> Deserialize<'de> for Moment {
            fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
                super::deserialize(from).map(Moment)
            }
        }

        pub fn serialize<S: Serializer>(at: &Option<Time>, to: S) -> Result<S::Ok, S::Error> {
            match at {
                Some(at) => to.collect_str(&Iso(*at)),
                None => to.serialize_none(),
            }
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Time>, D::Error> {
            Ok(Option::<Moment>::deserialize(from)?.map(|m| m.0))
        }
    }
}
