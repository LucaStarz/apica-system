//! System settings kept between two runs, in `settings.cfg` next to `apps/`: one
//! `key=value` per line. Unknown keys and invalid values are ignored, so a damaged
//! file falls back to the defaults.

use crate::host::types::{DEFAULT_FAVORITE_COLOR, DEFAULT_HOUR_FORMAT};
use apica_common::constants::system::hour_format::ApicaHourFormat;
use std::fs;
use std::path::Path;

pub const SETTINGS_FILE_NAME: &str = "settings.cfg";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemSettings {
    /// Two lowercase letters.
    pub language: String,
    /// `(month, day)`, `None` until set.
    pub birthday: Option<(u8, u8)>,
    /// A member of `APICA::HourFormat` (`ApicaHourFormat`).
    pub hour_format: u64,
    /// `0xRRGGBB`.
    pub favorite_color: u64,
}

impl Default for SystemSettings {
    fn default() -> Self {
        Self {
            language: String::from("fr"),
            birthday: None,
            hour_format: DEFAULT_HOUR_FORMAT,
            favorite_color: DEFAULT_FAVORITE_COLOR,
        }
    }
}

pub fn is_valid_language(lang: &str) -> bool {
    lang.len() == 2 && lang.bytes().all(|b| b.is_ascii_lowercase())
}

/// `"MM-DD"` as `(month, day)`, `None` unless it is a day of the year (`02-29` included).
pub fn parse_birthday(text: &str) -> Option<(u8, u8)> {
    let bytes = text.as_bytes();
    if bytes.len() != 5 || bytes[2] != b'-' {
        return None;
    }
    let number = |range: std::ops::Range<usize>| -> Option<u8> {
        let part = &text[range];
        part.bytes().all(|b| b.is_ascii_digit()).then(|| part.parse().ok())?
    };
    let (month, day) = (number(0..2)?, number(3..5)?);
    let days_in_month = match month {
        2 => 29,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    (1..=days_in_month).contains(&day).then_some((month, day))
}

pub fn format_birthday((month, day): (u8, u8)) -> String {
    format!("{month:02}-{day:02}")
}

impl SystemSettings {
    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "language" if is_valid_language(value) => settings.language = value.to_string(),
                "birthday" => settings.birthday = parse_birthday(value),
                "hour_format" => {
                    if let Some(format) = value.parse().ok().and_then(ApicaHourFormat::from_u64) {
                        settings.hour_format = format as u64;
                    }
                }
                "favorite_color" => {
                    let hex = value.strip_prefix("0x").or_else(|| value.strip_prefix('#')).unwrap_or(value);
                    if let Some(color) = u64::from_str_radix(hex, 16).ok().filter(|c| *c <= 0xFF_FFFF) {
                        settings.favorite_color = color;
                    }
                }
                _ => {}
            }
        }
        settings
    }

    pub fn to_text(&self) -> String {
        let mut text = format!("language={}\n", self.language);
        if let Some(birthday) = self.birthday {
            text.push_str(&format!("birthday={}\n", format_birthday(birthday)));
        }
        text.push_str(&format!("hour_format={}\n", self.hour_format));
        text.push_str(&format!("favorite_color=0x{:06X}\n", self.favorite_color));
        text
    }

    /// The settings of `path`, the defaults if the file is missing.
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path).map(|text| Self::parse(&text)).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        fs::write(path, self.to_text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        let settings = SystemSettings {
            language: String::from("en"),
            birthday: Some((2, 29)),
            hour_format: 12,
            favorite_color: 0xFF8800,
        };
        assert_eq!(SystemSettings::parse(&settings.to_text()), settings);
    }

    #[test]
    fn invalid_values_fall_back_to_the_defaults() {
        let parsed = SystemSettings::parse("language=EN\nbirthday=02-30\nhour_format=13\nfavorite_color=0x1000000\nnoise\nother=1\n");
        assert_eq!(parsed, SystemSettings::default());
        let parsed = SystemSettings::parse(" language = de \nfavorite_color=#00ff00\n");
        assert_eq!(parsed.language, "de");
        assert_eq!(parsed.favorite_color, 0x00FF00);
    }

    #[test]
    fn birthdays() {
        assert_eq!(parse_birthday("12-25"), Some((12, 25)));
        assert_eq!(parse_birthday("02-29"), Some((2, 29)));
        for bad in ["2-29", "02-30", "13-01", "00-10", "04-31", "12-00", "12/25", "+1-01", ""] {
            assert_eq!(parse_birthday(bad), None, "{bad}");
        }
        assert_eq!(format_birthday((3, 7)), "03-07");
    }
}
