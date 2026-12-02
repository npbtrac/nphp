//! timelib as PHP 8.5 bundles it: the 2022.17 sources of php-src's
//! `ext/date/lib` with its built-in time zone database 2026.6 (from the
//! `php-8.5.13` tag), built by `build.rs` with PHP's settings and linked
//! statically. Using PHP's own copy means dates parse, compute and convert
//! between time zones exactly as in the reference PHP.
//!
//! nphp reaches it through a small C API, `shim/nphp_date_shim.c`, so
//! Rust never depends on timelib's struct layouts: `timelib_time`,
//! `timelib_rel_time` and `timelib_tzinfo` are opaque here, and their
//! fields travel in [`TimeFieldSet`] and [`IntervalFieldSet`], which the
//! shim defines. timelib's own functions are bound directly where they
//! take only those pointers and numbers. To update timelib, replace
//! `timelib/` with the copy of the PHP version the test environment image
//! runs (`docker/Dockerfile`).

use std::ffi::{c_char, c_double, c_int, c_long, c_void};

/// timelib's date and time (`timelib_time`), opaque.
#[repr(C)]
pub struct timelib_time {
    _opaque_data: [u8; 0],
}

/// A relative time or interval (`timelib_rel_time`), opaque.
#[repr(C)]
pub struct timelib_rel_time {
    _opaque_data: [u8; 0],
}

/// A parsed time zone (`timelib_tzinfo`), opaque. The shim's cache keeps
/// each for the life of the process.
#[repr(C)]
pub struct timelib_tzinfo {
    _opaque_data: [u8; 0],
}

/// The warnings and errors of a parse (`timelib_error_container`), opaque.
#[repr(C)]
pub struct timelib_error_container {
    _opaque_data: [u8; 0],
}

/// timelib's version (`TIMELIB_ASCII_VERSION`).
pub const TIMELIB_ASCII_VERSION: &str = "2022.17";

/// The kinds of time zone a time can have (`TIMELIB_ZONETYPE_*`).
pub const TIMELIB_ZONETYPE_NONE: u32 = 0;
pub const TIMELIB_ZONETYPE_OFFSET: u32 = 1;
pub const TIMELIB_ZONETYPE_ABBR: u32 = 2;
pub const TIMELIB_ZONETYPE_ID: u32 = 3;

/// The value of a field the parser didn't set (`TIMELIB_UNSET`).
pub const TIMELIB_UNSET: i64 = -9_999_999;

/// `timelib_fill_holes()` options.
pub const TIMELIB_NONE: c_int = 0x00;
pub const TIMELIB_OVERRIDE_TIME: c_int = 0x01;
pub const TIMELIB_NO_CLONE: c_int = 0x02;

/// Relative-time specials (`timelib_private.h`).
pub const TIMELIB_SPECIAL_WEEKDAY: u32 = 0x01;
pub const TIMELIB_SPECIAL_FIRST_DAY_OF_MONTH: i32 = 0x01;
pub const TIMELIB_SPECIAL_LAST_DAY_OF_MONTH: i32 = 0x02;

/// The fields of a `timelib_time`, except its relative part, time zone
/// and abbreviation (the shim's `nphp_time_fields`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TimeFieldSet {
    pub year_number: i64,
    pub month_number: i64,
    pub day_number: i64,
    pub hour_number: i64,
    pub minute_number: i64,
    pub second_number: i64,
    pub microsecond_number: i64,
    pub epoch_second: i64,
    pub utc_offset: i32,
    pub dst_flag: i32,
    pub zone_type: u32,
    pub have_time: u32,
    pub have_date: u32,
    pub have_zone: u32,
    pub have_relative: u32,
    pub have_weeknr_day: u32,
    pub sse_uptodate: u32,
    pub tim_uptodate: u32,
    pub is_localtime: u32,
}

/// The fields of a `timelib_rel_time` (the shim's `nphp_interval_fields`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IntervalFieldSet {
    pub year_number: i64,
    pub month_number: i64,
    pub day_number: i64,
    pub hour_number: i64,
    pub minute_number: i64,
    pub second_number: i64,
    pub microsecond_number: i64,
    pub weekday_number: i32,
    pub weekday_behavior: i32,
    pub first_last_day_of: i32,
    pub invert_flag: i32,
    pub day_total: i64,
    pub special_type: u32,
    pub special_amount: i64,
    pub have_weekday_relative: u32,
    pub have_special_relative: u32,
}

/// Receives one time zone transition: the context, the timestamp, the
/// offset, whether it is DST and the abbreviation.
pub type TransitionFn = unsafe extern "C" fn(
    transition_context: *mut c_void,
    transition_time: i64,
    utc_offset: i32,
    is_dst: c_int,
    zone_abbr: *const c_char,
);

unsafe extern "C" {
    // timelib's own functions (timelib.h).
    pub fn timelib_time_ctor() -> *mut timelib_time;
    pub fn timelib_time_dtor(target_time: *mut timelib_time);
    pub fn timelib_time_clone(source_time: *mut timelib_time) -> *mut timelib_time;
    pub fn timelib_rel_time_dtor(target_rel: *mut timelib_rel_time);
    pub fn timelib_error_container_dtor(error_container: *mut timelib_error_container);
    pub fn timelib_time_compare(
        left_time: *mut timelib_time,
        right_time: *mut timelib_time,
    ) -> c_int;
    pub fn timelib_update_ts(target_time: *mut timelib_time, zone_info: *mut timelib_tzinfo);
    pub fn timelib_update_from_sse(target_time: *mut timelib_time);
    pub fn timelib_unixtime2gmt(target_time: *mut timelib_time, timestamp_value: i64);
    pub fn timelib_unixtime2local(target_time: *mut timelib_time, timestamp_value: i64);
    pub fn timelib_unixtime2date(
        timestamp_value: i64,
        year_number: *mut i64,
        month_number: *mut i64,
        day_number: *mut i64,
    );
    pub fn timelib_set_timezone_from_offset(target_time: *mut timelib_time, utc_offset: i64);
    pub fn timelib_set_timezone(target_time: *mut timelib_time, zone_info: *mut timelib_tzinfo);
    pub fn timelib_fill_holes(
        parsed_time: *mut timelib_time,
        now_time: *mut timelib_time,
        fill_option: c_int,
    );
    pub fn timelib_date_to_int(source_time: *mut timelib_time, error_flag: *mut c_int) -> i64;
    pub fn timelib_get_current_offset(source_time: *mut timelib_time) -> i64;
    pub fn timelib_diff(
        left_time: *mut timelib_time,
        right_time: *mut timelib_time,
    ) -> *mut timelib_rel_time;
    pub fn timelib_add(
        source_time: *mut timelib_time,
        interval_rel: *mut timelib_rel_time,
    ) -> *mut timelib_time;
    pub fn timelib_add_wall(
        source_time: *mut timelib_time,
        interval_rel: *mut timelib_rel_time,
    ) -> *mut timelib_time;
    pub fn timelib_sub(
        source_time: *mut timelib_time,
        interval_rel: *mut timelib_rel_time,
    ) -> *mut timelib_time;
    pub fn timelib_sub_wall(
        source_time: *mut timelib_time,
        interval_rel: *mut timelib_rel_time,
    ) -> *mut timelib_time;
    pub fn timelib_day_of_week(year_number: i64, month_number: i64, day_number: i64) -> i64;
    pub fn timelib_iso_day_of_week(year_number: i64, month_number: i64, day_number: i64) -> i64;
    pub fn timelib_day_of_year(year_number: i64, month_number: i64, day_number: i64) -> i64;
    pub fn timelib_daynr_from_weeknr(iso_year: i64, iso_week: i64, iso_day: i64) -> i64;
    pub fn timelib_days_in_month(year_number: i64, month_number: i64) -> i64;
    pub fn timelib_isoweek_from_date(
        year_number: i64,
        month_number: i64,
        day_number: i64,
        iso_week: *mut i64,
        iso_year: *mut i64,
    );
    pub fn timelib_valid_date(year_number: i64, month_number: i64, day_number: i64) -> c_int;
    pub fn timelib_timezone_id_from_abbr(
        zone_abbr: *const c_char,
        gmt_offset: i64,
        is_dst: c_int,
    ) -> *const c_char;
    pub fn timelib_astro_rise_set_altitude(
        source_time: *mut timelib_time,
        longitude_value: c_double,
        latitude_value: c_double,
        altitude_value: c_double,
        upper_limb: c_int,
        hour_rise: *mut c_double,
        hour_set: *mut c_double,
        timestamp_rise: *mut i64,
        timestamp_set: *mut i64,
        timestamp_transit: *mut i64,
    ) -> c_int;

    // nphp's shim (shim/nphp_date_shim.c).
    pub fn nphp_find_tzinfo(zone_name: *const c_char) -> *mut timelib_tzinfo;
    pub fn nphp_read_time_fields(source_time: *const timelib_time, field_output: *mut TimeFieldSet);
    pub fn nphp_write_time_fields(target_time: *mut timelib_time, field_input: *const TimeFieldSet);
    pub fn nphp_read_time_relative(
        source_time: *const timelib_time,
        field_output: *mut IntervalFieldSet,
    );
    pub fn nphp_write_time_relative(
        target_time: *mut timelib_time,
        field_input: *const IntervalFieldSet,
    );
    pub fn nphp_read_time_abbr(source_time: *const timelib_time) -> *const c_char;
    pub fn nphp_write_time_abbr(target_time: *mut timelib_time, zone_abbr: *const c_char);
    pub fn nphp_read_time_zone(source_time: *const timelib_time) -> *mut timelib_tzinfo;
    pub fn nphp_write_time_zone(target_time: *mut timelib_time, zone_info: *mut timelib_tzinfo);
    pub fn nphp_set_timezone_from_abbr(
        target_time: *mut timelib_time,
        utc_offset: i64,
        dst_flag: c_int,
        zone_abbr: *const c_char,
    );
    pub fn nphp_create_rel_time(field_input: *const IntervalFieldSet) -> *mut timelib_rel_time;
    pub fn nphp_read_rel_time(
        source_rel: *const timelib_rel_time,
        field_output: *mut IntervalFieldSet,
    );
    pub fn nphp_parse_time_text(
        input_text: *const c_char,
        input_length: usize,
        format_text: *const c_char,
        error_output: *mut *mut timelib_error_container,
    ) -> *mut timelib_time;
    pub fn nphp_count_parse_messages(
        error_container: *const timelib_error_container,
        is_warning: c_int,
    ) -> c_int;
    pub fn nphp_read_parse_message(
        error_container: *const timelib_error_container,
        is_warning: c_int,
        message_index: c_int,
        message_position: *mut c_int,
        message_character: *mut c_char,
    ) -> *const c_char;
    pub fn nphp_parse_zone_text(
        zone_text: *const c_char,
        zone_type: *mut u32,
        utc_offset: *mut i64,
        dst_flag: *mut c_int,
        zone_info: *mut *mut timelib_tzinfo,
        abbr_buffer: *mut c_char,
        buffer_size: usize,
    ) -> c_int;
    pub fn nphp_parse_interval_text(
        input_text: *const c_char,
        input_length: usize,
        begin_time: *mut *mut timelib_time,
        end_time: *mut *mut timelib_time,
        has_period: *mut c_int,
        period_fields: *mut IntervalFieldSet,
        recurrence_count: *mut c_int,
    ) -> *mut timelib_error_container;
    pub fn nphp_read_tzinfo_name(zone_info: *const timelib_tzinfo) -> *const c_char;
    pub fn nphp_read_tzinfo_location(
        zone_info: *const timelib_tzinfo,
        country_code: *mut c_char,
        latitude_value: *mut c_double,
        longitude_value: *mut c_double,
    ) -> *const c_char;
    pub fn nphp_read_zone_offset(
        timestamp_value: i64,
        zone_info: *mut timelib_tzinfo,
        utc_offset: *mut i32,
        is_dst: *mut c_int,
        transition_time: *mut i64,
        abbr_buffer: *mut c_char,
        buffer_size: usize,
    );
    pub fn nphp_check_timezone_id(zone_name: *const c_char) -> c_int;
    pub fn nphp_read_tzdb_version() -> *const c_char;
    pub fn nphp_count_timezone_ids() -> c_int;
    pub fn nphp_read_timezone_id(
        id_index: c_int,
        is_current: *mut c_int,
        country_code: *mut c_char,
    ) -> *const c_char;
    pub fn nphp_count_abbreviations() -> c_int;
    pub fn nphp_read_abbreviation(
        entry_index: c_int,
        abbr_name: *mut *const c_char,
        dst_type: *mut c_int,
        gmt_offset: *mut c_double,
        full_name: *mut *const c_char,
    );
    pub fn nphp_collect_transitions(
        zone_info: *mut timelib_tzinfo,
        timestamp_begin: i64,
        timestamp_end: i64,
        is_begin_minimum: c_int,
        add_transition: TransitionFn,
        transition_context: *mut c_void,
    );
    pub fn nphp_format_strftime(
        format_text: *const c_char,
        tm_field_items: *const i64,
        gmt_offset: c_long,
        zone_abbr: *const c_char,
        output_buffer: *mut c_char,
        buffer_size: usize,
    ) -> usize;
}
