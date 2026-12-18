//! `strftime`-style formatting of millisecond Unix timestamps, in UTC, without any
//! external dependency.
//!
//! Supported specifiers:
//!
//! | Spec   | Meaning                              | Example      |
//! | ------ | ------------------------------------ | ------------ |
//! | `%Y`   | year                                 | `2026`       |
//! | `%C`   | century (year / 100)                 | `20`         |
//! | `%y`   | year, last two digits                | `26`         |
//! | `%m`   | month                                | `03`         |
//! | `%b` `%h` | abbreviated month name            | `Mar`        |
//! | `%B`   | full month name                      | `March`      |
//! | `%d`   | day of the month                     | `07`         |
//! | `%e`   | day of the month, space-padded       | ` 7`         |
//! | `%j`   | day of the year                      | `066`        |
//! | `%a`   | abbreviated weekday name             | `Sat`        |
//! | `%A`   | full weekday name                    | `Saturday`   |
//! | `%u`   | weekday, Monday = 1 … Sunday = 7     | `6`          |
//! | `%w`   | weekday, Sunday = 0 … Saturday = 6   | `6`          |
//! | `%H`   | hour (24h)                           | `09`         |
//! | `%k`   | hour (24h), space-padded             | ` 9`         |
//! | `%I`   | hour (12h)                           | `09`         |
//! | `%l`   | hour (12h), space-padded             | ` 9`         |
//! | `%p` `%P` | `AM` / `PM`, `am` / `pm`          | `AM`         |
//! | `%M`   | minute                               | `05`         |
//! | `%S`   | second                               | `02`         |
//! | `%f`   | nanoseconds since the last second    | `026000000`  |
//! | `%3f` `%6f` `%9f` | fraction with 3 / 6 / 9 digits | `026`   |
//! | `%.3f` `%.6f` `%.9f` | same, with a leading dot  | `.026`       |
//! | `%s`   | Unix timestamp in seconds            | `1772874302` |
//! | `%F`   | `%Y-%m-%d`                           |              |
//! | `%T` `%X` | `%H:%M:%S`                        |              |
//! | `%R`   | `%H:%M`                              |              |
//! | `%L`   | time in the system hour format: `%H:%M` (`H24`) or `%I:%M %p` (`H12`) | `09:05` |
//! | `%D` `%x` | `%m/%d/%y`                        |              |
//! | `%c`   | `%a %b %e %H:%M:%S %Y`               |              |
//! | `%n` `%t` `%%` | newline, tab, `%`            |              |
//!
//! Numeric specifiers accept a padding flag: `%-d` (no padding), `%_d` (spaces),
//! `%0e` (zeros).

use apica_common::constants::system::hour_format::ApicaHourFormat;

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September",
    "October", "November", "December",
];
const WEEKDAYS: [&str; 7] = [
    "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday",
];

/// Calendar fields of a UTC instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTime {
    pub year: i64,
    /// 1 to 12.
    pub month: u32,
    /// 1 to 31.
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub millisecond: u32,
    /// Sunday = 0 … Saturday = 6.
    pub weekday: u32,
    /// 1 to 366.
    pub day_of_year: u32,
    pub unix_seconds: u64,
}

/// `(year, month, day)` of a number of days since 1970-01-01
/// (Howard Hinnant's `civil_from_days`).
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = i64::from(yoe) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[inline]
fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn day_of_year(year: i64, month: u32, day: u32) -> u32 {
    const CUMULATIVE: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let leap = u32::from(month > 2 && is_leap_year(year));
    CUMULATIVE[(month - 1) as usize] + day + leap
}

impl DateTime {
    pub fn from_millis(timestamp_ms: u64) -> Self {
        let unix_seconds = timestamp_ms / 1000;
        let millisecond = (timestamp_ms % 1000) as u32;
        // `u64::MAX / 86_400_000` fits in an `i64`.
        let days = (unix_seconds / 86_400) as i64;
        let secs_of_day = (unix_seconds % 86_400) as u32;
        let (year, month, day) = civil_from_days(days);
        Self {
            year,
            month,
            day,
            hour: secs_of_day / 3600,
            minute: secs_of_day / 60 % 60,
            second: secs_of_day % 60,
            millisecond,
            // 1970-01-01 was a Thursday.
            weekday: ((days + 4) % 7) as u32,
            day_of_year: day_of_year(year, month, day),
            unix_seconds,
        }
    }
}

#[derive(Clone, Copy)]
enum Pad {
    Default,
    None,
    Space,
    Zero,
}

fn push_num(out: &mut String, value: i64, width: usize, default_pad: char, pad: Pad) {
    let fill = match pad {
        Pad::Default => default_pad,
        Pad::Zero => '0',
        Pad::Space => ' ',
        Pad::None => {
            out.push_str(&value.to_string());
            return;
        }
    };
    let digits = value.unsigned_abs().to_string();
    if value < 0 {
        out.push('-');
    }
    for _ in digits.len()..width {
        out.push(fill);
    }
    out.push_str(&digits);
}

/// Formats `timestamp_ms` (milliseconds since the Unix epoch, UTC) with a
/// `strftime`-style `format`; `hour_format` (`12` or `24`, see `ApicaHourFormat`) is
/// the system hour format used by `%L`. Returns an error message for an unknown or
/// incomplete specifier.
pub fn format_datetime(timestamp_ms: u64, format: &str, hour_format: u64) -> Result<String, String> {
    let dt = DateTime::from_millis(timestamp_ms);
    let nanos = dt.millisecond * 1_000_000;
    let mut out = String::with_capacity(format.len() + 16);
    let mut chars = format.chars().peekable();

    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }

        let pad = match chars.peek() {
            Some('-') => Pad::None,
            Some('_') => Pad::Space,
            Some('0') => Pad::Zero,
            _ => Pad::Default,
        };
        if !matches!(pad, Pad::Default) {
            chars.next();
        }

        let Some(spec) = chars.next() else {
            return Err(String::from("Incomplete format specifier at the end of the format"));
        };

        let hour12 = match dt.hour % 12 {
            0 => 12,
            h => h,
        };
        match spec {
            'Y' => push_num(&mut out, dt.year, 4, '0', pad),
            'C' => push_num(&mut out, dt.year.div_euclid(100), 2, '0', pad),
            'y' => push_num(&mut out, dt.year.rem_euclid(100), 2, '0', pad),
            'm' => push_num(&mut out, i64::from(dt.month), 2, '0', pad),
            'b' | 'h' => out.push_str(&MONTHS[(dt.month - 1) as usize][..3]),
            'B' => out.push_str(MONTHS[(dt.month - 1) as usize]),
            'd' => push_num(&mut out, i64::from(dt.day), 2, '0', pad),
            'e' => push_num(&mut out, i64::from(dt.day), 2, ' ', pad),
            'j' => push_num(&mut out, i64::from(dt.day_of_year), 3, '0', pad),
            'a' => out.push_str(&WEEKDAYS[dt.weekday as usize][..3]),
            'A' => out.push_str(WEEKDAYS[dt.weekday as usize]),
            'u' => out.push_str(&(if dt.weekday == 0 { 7 } else { dt.weekday }).to_string()),
            'w' => out.push_str(&dt.weekday.to_string()),
            'H' => push_num(&mut out, i64::from(dt.hour), 2, '0', pad),
            'k' => push_num(&mut out, i64::from(dt.hour), 2, ' ', pad),
            'I' => push_num(&mut out, i64::from(hour12), 2, '0', pad),
            'l' => push_num(&mut out, i64::from(hour12), 2, ' ', pad),
            'p' => out.push_str(if dt.hour < 12 { "AM" } else { "PM" }),
            'P' => out.push_str(if dt.hour < 12 { "am" } else { "pm" }),
            'M' => push_num(&mut out, i64::from(dt.minute), 2, '0', pad),
            'S' => push_num(&mut out, i64::from(dt.second), 2, '0', pad),
            'f' => out.push_str(&format!("{nanos:09}")),
            '3' | '6' | '9' | '.' => {
                let dot = spec == '.';
                let digits = if dot { chars.next() } else { Some(spec) };
                let width = match digits {
                    Some('3') => 3,
                    Some('6') => 6,
                    Some('9') => 9,
                    _ => return Err(format!("Unknown format specifier `%{spec}`")),
                };
                if chars.next() != Some('f') {
                    return Err(format!(
                        "Unknown format specifier `%{}{width}`",
                        if dot { "." } else { "" }
                    ));
                }
                if dot {
                    out.push('.');
                }
                let full = format!("{nanos:09}");
                out.push_str(&full[..width]);
            }
            's' => out.push_str(&dt.unix_seconds.to_string()),
            'F' => out.push_str(&format!("{:04}-{:02}-{:02}", dt.year, dt.month, dt.day)),
            'T' | 'X' => out.push_str(&format!("{:02}:{:02}:{:02}", dt.hour, dt.minute, dt.second)),
            'R' => out.push_str(&format!("{:02}:{:02}", dt.hour, dt.minute)),
            'L' if hour_format == ApicaHourFormat::H12 as u64 => out.push_str(&format!(
                "{hour12:02}:{:02} {}",
                dt.minute,
                if dt.hour < 12 { "AM" } else { "PM" }
            )),
            'L' => out.push_str(&format!("{:02}:{:02}", dt.hour, dt.minute)),
            'D' | 'x' => out.push_str(&format!(
                "{:02}/{:02}/{:02}",
                dt.month,
                dt.day,
                dt.year.rem_euclid(100)
            )),
            'c' => out.push_str(&format!(
                "{} {} {:>2} {:02}:{:02}:{:02} {:04}",
                &WEEKDAYS[dt.weekday as usize][..3],
                &MONTHS[(dt.month - 1) as usize][..3],
                dt.day,
                dt.hour,
                dt.minute,
                dt.second,
                dt.year
            )),
            'n' => out.push('\n'),
            't' => out.push('\t'),
            '%' => out.push('%'),
            other => return Err(format!("Unknown format specifier `%{other}`")),
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-03-07 09:05:02.026 UTC, a Saturday.
    const TS: u64 = 1_772_874_302_026;

    fn fmt(format: &str) -> String {
        format_datetime(TS, format, 24).unwrap()
    }

    #[test]
    fn system_hour_format() {
        let ts = 1_772_874_302_026 + 5 * 3_600_000; // 14:05:02 UTC
        assert_eq!(format_datetime(ts, "%L", 24).unwrap(), "14:05");
        assert_eq!(format_datetime(ts, "%L", 12).unwrap(), "02:05 PM");
        assert_eq!(format_datetime(1_772_874_302_026, "%L", 12).unwrap(), "09:05 AM");
    }

    #[test]
    fn epoch() {
        assert_eq!(format_datetime(0, "%F %T %A", 24).unwrap(), "1970-01-01 00:00:00 Thursday");
    }

    #[test]
    fn date_and_time_fields() {
        assert_eq!(fmt("%Y-%m-%d %H:%M:%S"), "2026-03-07 09:05:02");
        assert_eq!(fmt("%y %C %j"), "26 20 066");
        assert_eq!(fmt("%a %A %b %B %h"), "Sat Saturday Mar March Mar");
        assert_eq!(fmt("%u %w"), "6 6");
        assert_eq!(fmt("%e|%k|%I|%l|%p|%P"), " 7| 9|09| 9|AM|am");
        assert_eq!(fmt("%s"), "1772874302");
    }

    #[test]
    fn fractions() {
        assert_eq!(fmt("%f"), "026000000");
        assert_eq!(fmt("%3f %6f %9f"), "026 026000 026000000");
        assert_eq!(fmt("%S%.3f"), "02.026");
    }

    #[test]
    fn composites_and_literals() {
        assert_eq!(fmt("%F"), "2026-03-07");
        assert_eq!(fmt("%T %X %R"), "09:05:02 09:05:02 09:05");
        assert_eq!(fmt("%D %x"), "03/07/26 03/07/26");
        assert_eq!(fmt("%c"), "Sat Mar  7 09:05:02 2026");
        assert_eq!(fmt("100%% %n%t"), "100% \n\t");
        assert_eq!(fmt("Le %d/%m à %Hh"), "Le 07/03 à 09h");
    }

    #[test]
    fn padding_flags() {
        assert_eq!(fmt("%-d/%-m %-H"), "7/3 9");
        assert_eq!(fmt("%_d %_H"), " 7  9");
        assert_eq!(fmt("%0e %0k"), "07 09");
    }

    #[test]
    fn noon_and_midnight_in_12h() {
        assert_eq!(format_datetime(0, "%I %p", 24).unwrap(), "12 AM");
        assert_eq!(format_datetime(12 * 3_600_000, "%I %p", 24).unwrap(), "12 PM");
    }

    #[test]
    fn leap_years() {
        // 2024-12-31 (leap year) and 2000-02-29.
        assert_eq!(format_datetime(1_735_603_200_000, "%F %j", 24).unwrap(), "2024-12-31 366");
        assert_eq!(format_datetime(951_782_400_000, "%F %j", 24).unwrap(), "2000-02-29 060");
    }

    #[test]
    fn huge_timestamp_does_not_panic() {
        assert!(format_datetime(u64::MAX, "%c %j %s", 24).is_ok());
    }

    #[test]
    fn invalid_specifiers() {
        assert!(format_datetime(TS, "%Q", 24).is_err());
        assert!(format_datetime(TS, "%", 24).is_err());
        assert!(format_datetime(TS, "%-", 24).is_err());
        assert!(format_datetime(TS, "%4f", 24).is_err());
        assert!(format_datetime(TS, "%.3", 24).is_err());
    }
}
