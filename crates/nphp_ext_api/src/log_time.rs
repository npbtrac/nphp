//! The date at the start of a line of a PHP log: `error_log()`, the error
//! log of `log_errors`, `mail.log`.

/// `[01-Jan-2026 10:00:00 UTC] ` for a log line written now.
pub fn format_current_log_time() -> String {
    let elapsed_seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed_time| elapsed_time.as_secs() as i64);
    format_log_time(elapsed_seconds)
}

/// `[01-Jan-2026 10:00:00 UTC] ` for a log line.
pub fn format_log_time(elapsed_seconds: i64) -> String {
    const MONTH_ITEMS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let day_count = elapsed_seconds.div_euclid(86_400);
    let day_seconds = elapsed_seconds.rem_euclid(86_400);
    // Civil date from days since 1970 (Howard Hinnant's algorithm).
    let shifted_days = day_count + 719_468;
    let era_number = shifted_days.div_euclid(146_097);
    let day_of_era = shifted_days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day_number = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month_number = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year_number = year_of_era + era_number * 400 + i64::from(month_number <= 2);
    format!(
        "[{day_number:02}-{}-{year_number} {:02}:{:02}:{:02} UTC] ",
        MONTH_ITEMS[(month_number - 1) as usize],
        day_seconds / 3600,
        day_seconds % 3600 / 60,
        day_seconds % 60
    )
}
