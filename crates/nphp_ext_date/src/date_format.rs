//! php-src's `date_format()`, `php_idate()`, `date_interval_format()` and
//! the offset strings, character for character.

use nphp_timelib_sys::{
    TIMELIB_UNSET, TIMELIB_ZONETYPE_ABBR, TIMELIB_ZONETYPE_ID, TIMELIB_ZONETYPE_OFFSET,
};

use crate::timelib_bridge::{
    IntervalFieldSet, TimeHolder, ZoneOffset, find_iso_week, get_day_of_week, get_day_of_year,
    get_days_in_month, get_iso_day_of_week,
};

pub const MONTH_FULL_NAME_ITEMS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub const MONTH_SHORT_NAME_ITEMS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub const DAY_FULL_NAME_ITEMS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

const DAY_SHORT_NAME_ITEMS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// `"x-m-d H:i:s.u"`: the `date` of `var_dump()` and serialization.
pub const SHOWN_DATE_FORMAT: &[u8] = b"x-m-d H:i:s.u";

fn find_english_suffix(day_number: i64) -> &'static str {
    if (10..=19).contains(&day_number) {
        return "th";
    }
    match day_number % 10 {
        1 => "st",
        2 => "nd",
        3 => "rd",
        _ => "th",
    }
}

pub fn get_full_day_name(year_number: i64, month_number: i64, day_number: i64) -> &'static str {
    let day_of_week = get_day_of_week(year_number, month_number, day_number);
    usize::try_from(day_of_week)
        .ok()
        .and_then(|day_index| DAY_FULL_NAME_ITEMS.get(day_index))
        .copied()
        .unwrap_or("Unknown")
}

fn get_short_day_name(year_number: i64, month_number: i64, day_number: i64) -> &'static str {
    let day_of_week = get_day_of_week(year_number, month_number, day_number);
    usize::try_from(day_of_week)
        .ok()
        .and_then(|day_index| DAY_SHORT_NAME_ITEMS.get(day_index))
        .copied()
        .unwrap_or("Unknown")
}

/// The month's name; C indexes the table with `m - 1` unchecked, nphp
/// gives an empty name for a month out of range.
pub fn get_month_name(month_number: i64, is_full: bool) -> &'static str {
    let name_table: &[&str; 12] = if is_full {
        &MONTH_FULL_NAME_ITEMS
    } else {
        &MONTH_SHORT_NAME_ITEMS
    };
    usize::try_from(month_number - 1)
        .ok()
        .and_then(|month_index| name_table.get(month_index))
        .copied()
        .unwrap_or("")
}

fn is_leap_year(year_number: i32) -> bool {
    year_number % 4 == 0 && (year_number % 100 != 0 || year_number % 400 == 0)
}

/// `"%c%02d%02d"`-style offsets: the sign, hours and minutes.
fn split_offset(utc_offset: i32) -> (char, i32, i32) {
    (
        if utc_offset < 0 { '-' } else { '+' },
        (utc_offset / 3600).abs(),
        ((utc_offset % 3600) / 60).abs(),
    )
}

/// The offset `date_format()` uses for a local time (php-src builds a
/// `timelib_time_offset` from the time's zone).
pub fn find_time_offset(time_holder: &TimeHolder) -> ZoneOffset {
    let field_set = time_holder.read_fields();
    match field_set.zone_type {
        TIMELIB_ZONETYPE_ABBR => {
            let utc_offset = field_set
                .utc_offset
                .wrapping_add(field_set.dst_flag.wrapping_mul(3600));
            ZoneOffset {
                utc_offset,
                is_dst: field_set.dst_flag != 0,
                transition_time: 0,
                zone_abbr: time_holder.read_abbr().unwrap_or_default(),
            }
        }
        TIMELIB_ZONETYPE_OFFSET => {
            let utc_offset = field_set.utc_offset;
            let (sign_char, hour_part, minute_part) = split_offset(utc_offset);
            let mut zone_abbr = format!("GMT{sign_char}{hour_part:02}{minute_part:02}");
            zone_abbr.truncate(8);
            ZoneOffset {
                utc_offset,
                is_dst: false,
                transition_time: 0,
                zone_abbr,
            }
        }
        TIMELIB_ZONETYPE_ID => match time_holder.read_zone() {
            Some(zone_info) => zone_info.find_offset(field_set.epoch_second),
            None => ZoneOffset {
                utc_offset: 0,
                is_dst: false,
                transition_time: 0,
                zone_abbr: String::new(),
            },
        },
        _ => ZoneOffset {
            utc_offset: 0,
            is_dst: false,
            transition_time: 0,
            zone_abbr: String::new(),
        },
    }
}

/// php-src's `date_create_tz_offset_str()`: `+05:00`, or `+05:00:01`
/// with seconds (as fixed after PHP 8.5.13, without truncating an offset
/// of 100 hours or more).
pub fn make_offset_text(utc_offset: i64) -> String {
    let second_part = (utc_offset % 60) as i32;
    let sign_char = if utc_offset < 0 { '-' } else { '+' };
    let hour_part = ((utc_offset / 3600) as i32).abs();
    let minute_part = (((utc_offset % 3600) as i32) / 60).abs();
    if second_part == 0 {
        format!("{sign_char}{hour_part:02}:{minute_part:02}")
    } else {
        format!(
            "{sign_char}{hour_part:02}:{minute_part:02}:{:02}",
            second_part.abs()
        )
    }
}

/// Swatch Internet time (`B`), computed as php-src does.
fn compute_swatch_beat(epoch_second: i64) -> i32 {
    let mut beat_value =
        (((epoch_second - (epoch_second - ((epoch_second % 86400) + 3600))) * 10) as i32) as i64;
    if beat_value < 0 {
        beat_value += 864_000;
    }
    ((beat_value / 864) % 1000) as i32
}

/// php-src's `date_format()`.
pub fn format_date(format_bytes: &[u8], time_holder: &TimeHolder, is_localtime: bool) -> Vec<u8> {
    let mut output_bytes: Vec<u8> = Vec::new();
    if format_bytes.is_empty() {
        return output_bytes;
    }
    let field_set = time_holder.read_fields();
    let year_number = field_set.year_number;
    let month_number = field_set.month_number;
    let day_number = field_set.day_number;
    let hour_number = field_set.hour_number;
    let zone_offset = if is_localtime {
        Some(find_time_offset(time_holder))
    } else {
        None
    };
    let offset_value = zone_offset
        .as_ref()
        .map_or(0, |offset_item| offset_item.utc_offset);
    let mut iso_week_cache: Option<(i64, i64)> = None;
    let mut format_index = 0;
    while format_index < format_bytes.len() {
        let format_char = format_bytes[format_index];
        let piece_text: String = match format_char {
            b'd' => format!("{:02}", day_number as i32),
            b'D' => get_short_day_name(year_number, month_number, day_number).to_string(),
            b'j' => format!("{}", day_number as i32),
            b'l' => get_full_day_name(year_number, month_number, day_number).to_string(),
            b'S' => find_english_suffix(day_number).to_string(),
            b'w' => format!(
                "{}",
                get_day_of_week(year_number, month_number, day_number) as i32
            ),
            b'N' => format!(
                "{}",
                get_iso_day_of_week(year_number, month_number, day_number) as i32
            ),
            b'z' => format!(
                "{}",
                get_day_of_year(year_number, month_number, day_number) as i32
            ),
            b'W' => {
                let (iso_week, _) = *iso_week_cache
                    .get_or_insert_with(|| find_iso_week(year_number, month_number, day_number));
                format!("{:02}", iso_week as i32)
            }
            b'o' => {
                let (_, iso_year) = *iso_week_cache
                    .get_or_insert_with(|| find_iso_week(year_number, month_number, day_number));
                format!("{iso_year}")
            }
            b'F' => get_month_name(month_number, true).to_string(),
            b'm' => format!("{:02}", month_number as i32),
            b'M' => get_month_name(month_number, false).to_string(),
            b'n' => format!("{}", month_number as i32),
            b't' => format!("{}", get_days_in_month(year_number, month_number) as i32),
            b'L' => format!("{}", i32::from(is_leap_year(year_number as i32))),
            b'y' => format!("{:02}", (year_number % 100) as i32),
            b'Y' => format!(
                "{}{:04}",
                if year_number < 0 { "-" } else { "" },
                year_number.unsigned_abs()
            ),
            b'x' => format!(
                "{}{:04}",
                if year_number < 0 {
                    "-"
                } else if year_number >= 10000 {
                    "+"
                } else {
                    ""
                },
                year_number.unsigned_abs()
            ),
            b'X' => format!(
                "{}{:04}",
                if year_number < 0 { "-" } else { "+" },
                year_number.unsigned_abs()
            ),
            b'a' => (if hour_number >= 12 { "pm" } else { "am" }).to_string(),
            b'A' => (if hour_number >= 12 { "PM" } else { "AM" }).to_string(),
            b'B' => format!("{:03}", compute_swatch_beat(field_set.epoch_second)),
            b'g' => format!("{}", find_twelve_hour(hour_number)),
            b'G' => format!("{}", hour_number as i32),
            b'h' => format!("{:02}", find_twelve_hour(hour_number)),
            b'H' => format!("{:02}", hour_number as i32),
            b'i' => format!("{:02}", field_set.minute_number as i32),
            b's' => format!("{:02}", field_set.second_number as i32),
            b'u' => format!("{:06}", field_set.microsecond_number as i32),
            b'v' => format!("{:03}", (field_set.microsecond_number / 1000) as i32),
            b'I' => format!(
                "{}",
                i32::from(
                    zone_offset
                        .as_ref()
                        .is_some_and(|offset_item| offset_item.is_dst)
                )
            ),
            b'p' | b'P' | b'O' => {
                let is_zulu = format_char == b'p'
                    && zone_offset.as_ref().is_none_or(|offset_item| {
                        matches!(offset_item.zone_abbr.as_str(), "UTC" | "Z" | "GMT+0000")
                    });
                if is_zulu {
                    "Z".to_string()
                } else {
                    let (sign_char, hour_part, minute_part) = split_offset(offset_value);
                    format!(
                        "{}{hour_part:02}{}{minute_part:02}",
                        if is_localtime { sign_char } else { '+' },
                        if format_char == b'O' { "" } else { ":" }
                    )
                }
            }
            b'T' => match &zone_offset {
                Some(offset_item) => offset_item.zone_abbr.clone(),
                None => "GMT".to_string(),
            },
            b'e' => match &zone_offset {
                None => "UTC".to_string(),
                Some(offset_item) => match field_set.zone_type {
                    TIMELIB_ZONETYPE_ID => time_holder
                        .read_zone()
                        .map(|zone_info| zone_info.get_zone_name())
                        .unwrap_or_default(),
                    TIMELIB_ZONETYPE_ABBR => offset_item.zone_abbr.clone(),
                    TIMELIB_ZONETYPE_OFFSET => {
                        let second_part = offset_item.utc_offset % 60;
                        let (sign_char, hour_part, minute_part) =
                            split_offset(offset_item.utc_offset);
                        if second_part == 0 {
                            format!("{sign_char}{hour_part:02}:{minute_part:02}")
                        } else {
                            format!(
                                "{sign_char}{hour_part:02}:{minute_part:02}:{:02}",
                                second_part.abs()
                            )
                        }
                    }
                    _ => String::new(),
                },
            },
            b'Z' => format!("{offset_value}"),
            b'c' => {
                let (sign_char, hour_part, minute_part) = split_offset(offset_value);
                format!(
                    "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}{hour_part:02}:{minute_part:02}",
                    year_number,
                    month_number as i32,
                    day_number as i32,
                    hour_number as i32,
                    field_set.minute_number as i32,
                    field_set.second_number as i32,
                    if is_localtime { sign_char } else { '+' },
                )
            }
            b'r' => {
                let (sign_char, hour_part, minute_part) = split_offset(offset_value);
                format!(
                    "{:>3}, {:02} {:>3} {:04} {:02}:{:02}:{:02} {}{hour_part:02}{minute_part:02}",
                    get_short_day_name(year_number, month_number, day_number),
                    day_number as i32,
                    get_month_name(month_number, false),
                    year_number,
                    hour_number as i32,
                    field_set.minute_number as i32,
                    field_set.second_number as i32,
                    if is_localtime { sign_char } else { '+' },
                )
            }
            b'U' => format!("{}", field_set.epoch_second),
            b'\\' => {
                format_index += 1;
                output_bytes.push(format_bytes.get(format_index).copied().unwrap_or(0));
                format_index += 1;
                continue;
            }
            _ => {
                output_bytes.push(format_char);
                format_index += 1;
                continue;
            }
        };
        output_bytes.extend_from_slice(piece_text.as_bytes());
        format_index += 1;
    }
    output_bytes
}

fn find_twelve_hour(hour_number: i64) -> i32 {
    let hour_value = hour_number as i32;
    if hour_number % 12 != 0 {
        hour_value % 12
    } else {
        12
    }
}

/// php-src's `php_idate()` on a local time: `None` for an unknown
/// format character (or a result of -1, as in PHP).
pub fn compute_idate(format_char: u8, time_holder: &TimeHolder) -> Option<i64> {
    let field_set = time_holder.read_fields();
    let year_number = field_set.year_number;
    let month_number = field_set.month_number;
    let day_number = field_set.day_number;
    let zone_offset = find_time_offset(time_holder);
    let (iso_week, iso_year) = find_iso_week(year_number, month_number, day_number);
    let result_value: i32 = match format_char {
        b'd' | b'j' => day_number as i32,
        b'N' => get_iso_day_of_week(year_number, month_number, day_number) as i32,
        b'w' => get_day_of_week(year_number, month_number, day_number) as i32,
        b'z' => get_day_of_year(year_number, month_number, day_number) as i32,
        b'W' => iso_week as i32,
        b'm' | b'n' => month_number as i32,
        b't' => get_days_in_month(year_number, month_number) as i32,
        b'L' => i32::from(is_leap_year(year_number as i32)),
        b'y' => (year_number % 100) as i32,
        b'Y' => year_number as i32,
        b'o' => iso_year as i32,
        b'B' => compute_swatch_beat(field_set.epoch_second),
        b'g' | b'h' => find_twelve_hour(field_set.hour_number),
        b'H' | b'G' => field_set.hour_number as i32,
        b'i' => field_set.minute_number as i32,
        b's' => field_set.second_number as i32,
        b'I' => i32::from(zone_offset.is_dst),
        b'Z' => zone_offset.utc_offset,
        b'U' => field_set.epoch_second as i32,
        _ => -1,
    };
    (result_value != -1).then_some(i64::from(result_value))
}

/// php-src's `date_interval_format()`.
pub fn format_interval(format_bytes: &[u8], interval_fields: &IntervalFieldSet) -> Vec<u8> {
    let mut output_bytes: Vec<u8> = Vec::new();
    let mut has_format_spec = false;
    for &format_char in format_bytes {
        if !has_format_spec {
            if format_char == b'%' {
                has_format_spec = true;
            } else {
                output_bytes.push(format_char);
            }
            continue;
        }
        has_format_spec = false;
        let piece_text = match format_char {
            b'Y' => format!("{:02}", interval_fields.year_number as i32),
            b'y' => format!("{}", interval_fields.year_number as i32),
            b'M' => format!("{:02}", interval_fields.month_number as i32),
            b'm' => format!("{}", interval_fields.month_number as i32),
            b'D' => format!("{:02}", interval_fields.day_number as i32),
            b'd' => format!("{}", interval_fields.day_number as i32),
            b'H' => format!("{:02}", interval_fields.hour_number as i32),
            b'h' => format!("{}", interval_fields.hour_number as i32),
            b'I' => format!("{:02}", interval_fields.minute_number as i32),
            b'i' => format!("{}", interval_fields.minute_number as i32),
            b'S' => format!("{:02}", interval_fields.second_number),
            b's' => format!("{}", interval_fields.second_number),
            b'F' => format!("{:06}", interval_fields.microsecond_number),
            b'f' => format!("{}", interval_fields.microsecond_number),
            b'a' => {
                if interval_fields.day_total as i32 != TIMELIB_UNSET as i32 {
                    format!("{}", interval_fields.day_total as i32)
                } else {
                    "(unknown)".to_string()
                }
            }
            b'r' => (if interval_fields.invert_flag != 0 {
                "-"
            } else {
                ""
            })
            .to_string(),
            b'R' => (if interval_fields.invert_flag != 0 {
                "-"
            } else {
                "+"
            })
            .to_string(),
            b'%' => "%".to_string(),
            _ => {
                output_bytes.push(b'%');
                output_bytes.push(format_char);
                continue;
            }
        };
        output_bytes.extend_from_slice(piece_text.as_bytes());
    }
    output_bytes
}
