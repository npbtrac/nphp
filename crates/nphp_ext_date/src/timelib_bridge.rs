//! Safe wrappers over `nphp_timelib_sys`: an owned `timelib_time`, time
//! zones, parse results and relative times.

use std::ffi::{CStr, CString, c_char, c_int, c_void};

use nphp_timelib_sys as timelib_sys;
pub use nphp_timelib_sys::{IntervalFieldSet, TimeFieldSet};

/// A time zone of the built-in database. The shim's cache keeps it for
/// the life of the process, so it can be copied freely.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZoneInfo {
    zone_pointer: *mut timelib_sys::timelib_tzinfo,
}

impl ZoneInfo {
    /// The zone of this name (any case), `None` when the database has no
    /// such zone.
    pub fn find_zone(zone_name: &[u8]) -> Option<ZoneInfo> {
        let name_text = make_c_text(zone_name)?;
        // SAFETY: the name is NUL-terminated; the cache returns a zone it
        // keeps alive, or null.
        let zone_pointer = unsafe { timelib_sys::nphp_find_tzinfo(name_text.as_ptr()) };
        (!zone_pointer.is_null()).then_some(ZoneInfo { zone_pointer })
    }

    pub fn get_zone_name(self) -> String {
        // SAFETY: the zone is alive and its name NUL-terminated.
        unsafe { read_c_text(timelib_sys::nphp_read_tzinfo_name(self.zone_pointer)) }
    }

    /// The offset, DST flag, transition time and abbreviation at a
    /// timestamp (`timelib_get_time_zone_info()`).
    pub fn find_offset(self, timestamp_value: i64) -> ZoneOffset {
        let mut utc_offset: i32 = 0;
        let mut is_dst: c_int = 0;
        let mut transition_time: i64 = 0;
        let mut abbr_buffer = [0 as c_char; 64];
        // SAFETY: the zone is alive, and the buffer has the size passed.
        unsafe {
            timelib_sys::nphp_read_zone_offset(
                timestamp_value,
                self.zone_pointer,
                &mut utc_offset,
                &mut is_dst,
                &mut transition_time,
                abbr_buffer.as_mut_ptr(),
                abbr_buffer.len(),
            );
        }
        ZoneOffset {
            utc_offset,
            is_dst: is_dst != 0,
            transition_time,
            // SAFETY: the shim always NUL-terminates the buffer.
            zone_abbr: unsafe { read_c_text(abbr_buffer.as_ptr()) },
        }
    }

    /// The country code, latitude, longitude and comments.
    pub fn read_location(self) -> (String, f64, f64, String) {
        let mut country_code = [0 as c_char; 3];
        let mut latitude_value = 0.0;
        let mut longitude_value = 0.0;
        // SAFETY: the zone is alive; the code buffer holds 3 bytes.
        let comment_text = unsafe {
            read_c_text(timelib_sys::nphp_read_tzinfo_location(
                self.zone_pointer,
                country_code.as_mut_ptr(),
                &mut latitude_value,
                &mut longitude_value,
            ))
        };
        let code_bytes: Vec<u8> = country_code
            .iter()
            .take_while(|code_byte| **code_byte != 0)
            .map(|code_byte| *code_byte as u8)
            .collect();
        (
            String::from_utf8_lossy(&code_bytes).into_owned(),
            latitude_value,
            longitude_value,
            comment_text,
        )
    }

    /// php-src's `timezone_transitions_get()`: (timestamp, offset, DST,
    /// abbreviation) for each transition.
    pub fn collect_transitions(
        self,
        timestamp_begin: i64,
        timestamp_end: i64,
        is_begin_minimum: bool,
    ) -> Vec<(i64, i32, bool, String)> {
        let mut transition_items: Vec<(i64, i32, bool, String)> = Vec::new();
        // SAFETY: the zone is alive and the callback appends to the list.
        unsafe {
            timelib_sys::nphp_collect_transitions(
                self.zone_pointer,
                timestamp_begin,
                timestamp_end,
                c_int::from(is_begin_minimum),
                append_transition,
                (&raw mut transition_items).cast::<c_void>(),
            );
        }
        transition_items
    }

    fn get_pointer(self) -> *mut timelib_sys::timelib_tzinfo {
        self.zone_pointer
    }
}

unsafe extern "C" fn append_transition(
    transition_context: *mut c_void,
    transition_time: i64,
    utc_offset: i32,
    is_dst: c_int,
    zone_abbr: *const c_char,
) {
    // SAFETY: the context is the list `collect_transitions` passed, and
    // the abbreviation is NUL-terminated.
    unsafe {
        let transition_items = &mut *transition_context.cast::<Vec<(i64, i32, bool, String)>>();
        transition_items.push((
            transition_time,
            utc_offset,
            is_dst != 0,
            read_c_text(zone_abbr),
        ));
    }
}

/// A zone's offset at a moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneOffset {
    pub utc_offset: i32,
    pub is_dst: bool,
    pub transition_time: i64,
    pub zone_abbr: String,
}

/// An owned `timelib_time`.
pub struct TimeHolder {
    time_pointer: *mut timelib_sys::timelib_time,
}

impl TimeHolder {
    /// `timelib_time_ctor()`: every field zero.
    pub fn create_empty() -> TimeHolder {
        // SAFETY: the constructor returns a new zeroed time.
        TimeHolder {
            time_pointer: unsafe { timelib_sys::timelib_time_ctor() },
        }
    }

    /// `timelib_time_clone()`: the same fields, its own abbreviation and
    /// the same time zone.
    pub fn clone_time(&self) -> TimeHolder {
        // SAFETY: the time is alive.
        TimeHolder {
            time_pointer: unsafe { timelib_sys::timelib_time_clone(self.time_pointer) },
        }
    }

    pub fn read_fields(&self) -> TimeFieldSet {
        let mut field_set = TimeFieldSet::default();
        // SAFETY: the time is alive.
        unsafe { timelib_sys::nphp_read_time_fields(self.time_pointer, &mut field_set) };
        field_set
    }

    pub fn write_fields(&mut self, field_set: &TimeFieldSet) {
        // SAFETY: the time is alive.
        unsafe { timelib_sys::nphp_write_time_fields(self.time_pointer, field_set) };
    }

    /// Changes the fields through `update_fields`.
    pub fn update_fields(&mut self, update_fields: impl FnOnce(&mut TimeFieldSet)) {
        let mut field_set = self.read_fields();
        update_fields(&mut field_set);
        self.write_fields(&field_set);
    }

    pub fn read_relative(&self) -> IntervalFieldSet {
        let mut field_set = IntervalFieldSet::default();
        // SAFETY: the time is alive.
        unsafe { timelib_sys::nphp_read_time_relative(self.time_pointer, &mut field_set) };
        field_set
    }

    pub fn write_relative(&mut self, field_set: &IntervalFieldSet) {
        // SAFETY: the time is alive.
        unsafe { timelib_sys::nphp_write_time_relative(self.time_pointer, field_set) };
    }

    pub fn read_abbr(&self) -> Option<String> {
        // SAFETY: the time is alive; its abbreviation is null or a
        // NUL-terminated string it owns.
        unsafe {
            let abbr_pointer = timelib_sys::nphp_read_time_abbr(self.time_pointer);
            (!abbr_pointer.is_null()).then(|| read_c_text(abbr_pointer))
        }
    }

    pub fn write_abbr(&mut self, zone_abbr: Option<&str>) {
        let abbr_text = zone_abbr.and_then(|abbr_value| make_c_text(abbr_value.as_bytes()));
        // SAFETY: the time is alive; the shim copies the text.
        unsafe {
            timelib_sys::nphp_write_time_abbr(
                self.time_pointer,
                abbr_text
                    .as_ref()
                    .map_or(std::ptr::null(), |abbr_value| abbr_value.as_ptr()),
            );
        }
    }

    pub fn read_zone(&self) -> Option<ZoneInfo> {
        // SAFETY: the time is alive.
        let zone_pointer = unsafe { timelib_sys::nphp_read_time_zone(self.time_pointer) };
        (!zone_pointer.is_null()).then_some(ZoneInfo { zone_pointer })
    }

    pub fn write_zone(&mut self, zone_info: Option<ZoneInfo>) {
        // SAFETY: the time is alive; zones live for the whole process.
        unsafe {
            timelib_sys::nphp_write_time_zone(
                self.time_pointer,
                zone_info.map_or(std::ptr::null_mut(), ZoneInfo::get_pointer),
            );
        }
    }

    /// `timelib_update_ts()`.
    pub fn update_timestamp(&mut self, zone_info: Option<ZoneInfo>) {
        // SAFETY: the time is alive.
        unsafe {
            timelib_sys::timelib_update_ts(
                self.time_pointer,
                zone_info.map_or(std::ptr::null_mut(), ZoneInfo::get_pointer),
            );
        }
    }

    /// `timelib_update_from_sse()`.
    pub fn update_from_timestamp(&mut self) {
        // SAFETY: the time is alive.
        unsafe { timelib_sys::timelib_update_from_sse(self.time_pointer) };
    }

    /// `timelib_unixtime2gmt()`.
    pub fn set_gmt_timestamp(&mut self, timestamp_value: i64) {
        // SAFETY: the time is alive.
        unsafe { timelib_sys::timelib_unixtime2gmt(self.time_pointer, timestamp_value) };
    }

    /// `timelib_unixtime2local()`.
    pub fn set_local_timestamp(&mut self, timestamp_value: i64) {
        // SAFETY: the time is alive.
        unsafe { timelib_sys::timelib_unixtime2local(self.time_pointer, timestamp_value) };
    }

    /// `timelib_set_timezone_from_offset()`.
    pub fn set_zone_offset(&mut self, utc_offset: i64) {
        // SAFETY: the time is alive.
        unsafe { timelib_sys::timelib_set_timezone_from_offset(self.time_pointer, utc_offset) };
    }

    /// `timelib_set_timezone_from_abbr()`.
    pub fn set_zone_abbr(&mut self, utc_offset: i64, dst_flag: i32, zone_abbr: &str) {
        let abbr_text = make_c_text(zone_abbr.as_bytes()).unwrap_or_default();
        // SAFETY: the time is alive; timelib copies the abbreviation.
        unsafe {
            timelib_sys::nphp_set_timezone_from_abbr(
                self.time_pointer,
                utc_offset,
                dst_flag,
                abbr_text.as_ptr(),
            );
        }
    }

    /// `timelib_set_timezone()`.
    pub fn set_zone_info(&mut self, zone_info: ZoneInfo) {
        // SAFETY: the time is alive; zones live for the whole process.
        unsafe { timelib_sys::timelib_set_timezone(self.time_pointer, zone_info.get_pointer()) };
    }

    /// `timelib_fill_holes()`.
    pub fn fill_holes(&mut self, now_time: &TimeHolder, fill_option: i32) {
        // SAFETY: both times are alive; with TIMELIB_NO_CLONE the parsed
        // time is filled in place.
        unsafe {
            timelib_sys::timelib_fill_holes(self.time_pointer, now_time.time_pointer, fill_option)
        };
    }

    /// `timelib_date_to_int()`: `None` when the epoch doesn't fit.
    pub fn convert_to_int(&self) -> Option<i64> {
        let mut error_flag: c_int = 0;
        // SAFETY: the time is alive.
        let timestamp_value =
            unsafe { timelib_sys::timelib_date_to_int(self.time_pointer, &mut error_flag) };
        (error_flag == 0).then_some(timestamp_value)
    }

    /// `timelib_get_current_offset()`.
    pub fn get_current_offset(&self) -> i64 {
        // SAFETY: the time is alive.
        unsafe { timelib_sys::timelib_get_current_offset(self.time_pointer) }
    }

    /// `timelib_time_compare()`.
    pub fn compare_time(&self, other_time: &TimeHolder) -> i32 {
        // SAFETY: both times are alive.
        unsafe { timelib_sys::timelib_time_compare(self.time_pointer, other_time.time_pointer) }
    }

    /// `timelib_diff()`.
    pub fn diff_time(&self, other_time: &TimeHolder) -> IntervalFieldSet {
        // SAFETY: both times are alive; the result is read and freed.
        unsafe {
            let diff_rel = timelib_sys::timelib_diff(self.time_pointer, other_time.time_pointer);
            let mut field_set = IntervalFieldSet::default();
            timelib_sys::nphp_read_rel_time(diff_rel, &mut field_set);
            timelib_sys::timelib_rel_time_dtor(diff_rel);
            field_set
        }
    }

    /// `timelib_add()`/`timelib_add_wall()`/`timelib_sub()`/
    /// `timelib_sub_wall()`: a new time.
    pub fn apply_interval(
        &self,
        interval_fields: &IntervalFieldSet,
        is_subtract: bool,
        is_wall: bool,
    ) -> TimeHolder {
        // SAFETY: the time is alive; the relative time is made and freed
        // here.
        unsafe {
            let interval_rel = timelib_sys::nphp_create_rel_time(interval_fields);
            let new_pointer = match (is_subtract, is_wall) {
                (false, false) => timelib_sys::timelib_add(self.time_pointer, interval_rel),
                (false, true) => timelib_sys::timelib_add_wall(self.time_pointer, interval_rel),
                (true, false) => timelib_sys::timelib_sub(self.time_pointer, interval_rel),
                (true, true) => timelib_sys::timelib_sub_wall(self.time_pointer, interval_rel),
            };
            timelib_sys::timelib_rel_time_dtor(interval_rel);
            TimeHolder {
                time_pointer: new_pointer,
            }
        }
    }

    /// `timelib_astro_rise_set_altitude()`: the result code, the rise and
    /// set hours, and the rise, set and transit timestamps.
    pub fn compute_rise_set(
        &mut self,
        longitude_value: f64,
        latitude_value: f64,
        altitude_value: f64,
        upper_limb: bool,
    ) -> (i32, f64, f64, i64, i64, i64) {
        let mut hour_rise = 0.0;
        let mut hour_set = 0.0;
        let mut timestamp_rise = 0;
        let mut timestamp_set = 0;
        let mut timestamp_transit = 0;
        // SAFETY: the time is alive.
        let rise_result = unsafe {
            timelib_sys::timelib_astro_rise_set_altitude(
                self.time_pointer,
                longitude_value,
                latitude_value,
                altitude_value,
                c_int::from(upper_limb),
                &mut hour_rise,
                &mut hour_set,
                &mut timestamp_rise,
                &mut timestamp_set,
                &mut timestamp_transit,
            )
        };
        (
            rise_result,
            hour_rise,
            hour_set,
            timestamp_rise,
            timestamp_set,
            timestamp_transit,
        )
    }

    fn take_ownership(time_pointer: *mut timelib_sys::timelib_time) -> Option<TimeHolder> {
        (!time_pointer.is_null()).then(|| TimeHolder { time_pointer })
    }
}

impl Drop for TimeHolder {
    fn drop(&mut self) {
        // SAFETY: the time is owned here and freed once.
        unsafe { timelib_sys::timelib_time_dtor(self.time_pointer) };
    }
}

/// One warning or error of a parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseMessage {
    pub message_position: i32,
    pub message_character: u8,
    pub message_text: String,
}

/// The warnings and errors of a parse (php-src's
/// `timelib_error_container`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParseMessageSet {
    pub warning_items: Vec<ParseMessage>,
    pub error_items: Vec<ParseMessage>,
}

impl ParseMessageSet {
    fn read_container(
        error_container: *mut timelib_sys::timelib_error_container,
    ) -> ParseMessageSet {
        let mut message_set = ParseMessageSet::default();
        if error_container.is_null() {
            return message_set;
        }
        for (is_warning, message_items) in [
            (true, &mut message_set.warning_items),
            (false, &mut message_set.error_items),
        ] {
            // SAFETY: the container is alive; each index is below the
            // count it reports.
            unsafe {
                let message_count = timelib_sys::nphp_count_parse_messages(
                    error_container,
                    c_int::from(is_warning),
                );
                for message_index in 0..message_count {
                    let mut message_position: c_int = 0;
                    let mut message_character: c_char = 0;
                    let message_text = timelib_sys::nphp_read_parse_message(
                        error_container,
                        c_int::from(is_warning),
                        message_index,
                        &mut message_position,
                        &mut message_character,
                    );
                    message_items.push(ParseMessage {
                        message_position,
                        message_character: message_character as u8,
                        message_text: read_c_text(message_text),
                    });
                }
            }
        }
        // SAFETY: the container is owned here and freed once.
        unsafe { timelib_sys::timelib_error_container_dtor(error_container) };
        message_set
    }
}

/// `timelib_strtotime()`, or `timelib_parse_from_format()` with a format
/// (which, like a C string, ends at its first NUL byte).
pub fn parse_time_text(
    input_text: &[u8],
    format_text: Option<&[u8]>,
) -> (TimeHolder, ParseMessageSet) {
    let format_buffer = format_text.map(make_truncated_c_text);
    // timelib reads PHP's strings up to their terminating NUL byte, past
    // the length it is given, so the input gets one too.
    let input_buffer = make_terminated_buffer(input_text);
    let mut error_container: *mut timelib_sys::timelib_error_container = std::ptr::null_mut();
    // SAFETY: the input has the length passed; the format is
    // NUL-terminated; timelib always returns a time.
    let time_pointer = unsafe {
        timelib_sys::nphp_parse_time_text(
            input_buffer.as_ptr().cast::<c_char>(),
            input_text.len(),
            format_buffer
                .as_ref()
                .map_or(std::ptr::null(), |format_value| format_value.as_ptr()),
            &mut error_container,
        )
    };
    let time_holder =
        TimeHolder::take_ownership(time_pointer).unwrap_or_else(TimeHolder::create_empty);
    (
        time_holder,
        ParseMessageSet::read_container(error_container),
    )
}

/// The parts of an ISO 8601 interval (`timelib_strtointerval()`).
pub struct IntervalParseResult {
    pub begin_time: Option<TimeHolder>,
    pub end_time: Option<TimeHolder>,
    pub period_fields: Option<IntervalFieldSet>,
    pub recurrence_count: i32,
    pub message_set: ParseMessageSet,
}

pub fn parse_interval_text(input_text: &[u8]) -> IntervalParseResult {
    let mut begin_pointer: *mut timelib_sys::timelib_time = std::ptr::null_mut();
    let mut end_pointer: *mut timelib_sys::timelib_time = std::ptr::null_mut();
    let mut has_period: c_int = 0;
    let mut period_fields = IntervalFieldSet::default();
    let mut recurrence_count: c_int = 0;
    let input_buffer = make_terminated_buffer(input_text);
    // SAFETY: the input has the length passed; the times returned are
    // owned by the caller.
    let error_container = unsafe {
        timelib_sys::nphp_parse_interval_text(
            input_buffer.as_ptr().cast::<c_char>(),
            input_text.len(),
            &mut begin_pointer,
            &mut end_pointer,
            &mut has_period,
            &mut period_fields,
            &mut recurrence_count,
        )
    };
    IntervalParseResult {
        begin_time: TimeHolder::take_ownership(begin_pointer),
        end_time: TimeHolder::take_ownership(end_pointer),
        period_fields: (has_period != 0).then_some(period_fields),
        recurrence_count,
        message_set: ParseMessageSet::read_container(error_container),
    }
}

/// A parsed time zone specification (php-src's `timezone_initialize()`).
#[derive(Debug, Clone, PartialEq)]
pub enum ZoneParseResult {
    Parsed {
        zone_type: u32,
        utc_offset: i64,
        dst_flag: i32,
        zone_info: Option<ZoneInfo>,
        zone_abbr: String,
    },
    OutOfRange,
    UnknownZone,
}

pub fn parse_zone_text(zone_text: &[u8]) -> ZoneParseResult {
    let Some(zone_buffer) = make_c_text(zone_text) else {
        return ZoneParseResult::UnknownZone;
    };
    let mut zone_type: u32 = 0;
    let mut utc_offset: i64 = 0;
    let mut dst_flag: c_int = 0;
    let mut zone_pointer: *mut timelib_sys::timelib_tzinfo = std::ptr::null_mut();
    let mut abbr_buffer = [0 as c_char; 128];
    // SAFETY: the text is NUL-terminated and the buffer has the size
    // passed.
    let parse_result = unsafe {
        timelib_sys::nphp_parse_zone_text(
            zone_buffer.as_ptr(),
            &mut zone_type,
            &mut utc_offset,
            &mut dst_flag,
            &mut zone_pointer,
            abbr_buffer.as_mut_ptr(),
            abbr_buffer.len(),
        )
    };
    match parse_result {
        0 => ZoneParseResult::Parsed {
            zone_type,
            utc_offset,
            dst_flag,
            zone_info: (!zone_pointer.is_null()).then_some(ZoneInfo { zone_pointer }),
            // SAFETY: the shim always NUL-terminates the buffer.
            zone_abbr: unsafe { read_c_text(abbr_buffer.as_ptr()) },
        },
        1 => ZoneParseResult::OutOfRange,
        _ => ZoneParseResult::UnknownZone,
    }
}

/// `timelib_timezone_id_is_valid()` on the built-in database.
pub fn check_timezone_id(zone_name: &[u8]) -> bool {
    let Some(name_text) = make_c_text(zone_name) else {
        return false;
    };
    // SAFETY: the name is NUL-terminated.
    unsafe { timelib_sys::nphp_check_timezone_id(name_text.as_ptr()) != 0 }
}

pub fn read_tzdb_version() -> String {
    // SAFETY: the version is a static NUL-terminated string.
    unsafe { read_c_text(timelib_sys::nphp_read_tzdb_version()) }
}

/// Every identifier of the database: its name, whether it is current
/// (not only for backward compatibility) and its country code.
pub fn collect_timezone_ids() -> Vec<(String, bool, [u8; 2])> {
    // SAFETY: the database is static; each index is below its count.
    unsafe {
        let id_count = timelib_sys::nphp_count_timezone_ids();
        (0..id_count)
            .map(|id_index| {
                let mut is_current: c_int = 0;
                let mut country_code = [0 as c_char; 2];
                let id_text = timelib_sys::nphp_read_timezone_id(
                    id_index,
                    &mut is_current,
                    country_code.as_mut_ptr(),
                );
                (
                    read_c_text(id_text),
                    is_current != 0,
                    [country_code[0] as u8, country_code[1] as u8],
                )
            })
            .collect()
    }
}

/// timelib's abbreviation table: name, DST flag, offset and the zone.
pub fn collect_abbreviations() -> Vec<(String, bool, f64, Option<String>)> {
    // SAFETY: the table is static; each index is below its count.
    let entry_count = unsafe { timelib_sys::nphp_count_abbreviations() };
    (0..entry_count)
        .map(|entry_index| {
            let mut abbr_name: *const c_char = std::ptr::null();
            let mut dst_type: c_int = 0;
            let mut gmt_offset = 0.0;
            let mut full_name: *const c_char = std::ptr::null();
            // SAFETY: the index is in range; the table's strings are
            // static and NUL-terminated.
            unsafe {
                timelib_sys::nphp_read_abbreviation(
                    entry_index,
                    &mut abbr_name,
                    &mut dst_type,
                    &mut gmt_offset,
                    &mut full_name,
                );
                (
                    read_c_text(abbr_name),
                    dst_type != 0,
                    gmt_offset,
                    (!full_name.is_null()).then(|| read_c_text(full_name)),
                )
            }
        })
        .collect()
}

/// `timelib_timezone_id_from_abbr()`.
pub fn find_timezone_id_from_abbr(
    zone_abbr: &[u8],
    gmt_offset: i64,
    is_dst: i64,
) -> Option<String> {
    let abbr_text = make_truncated_c_text(zone_abbr);
    // SAFETY: the abbreviation is NUL-terminated; the result is static.
    unsafe {
        let id_text = timelib_sys::timelib_timezone_id_from_abbr(
            abbr_text.as_ptr(),
            gmt_offset,
            is_dst as c_int,
        );
        (!id_text.is_null()).then(|| read_c_text(id_text))
    }
}

pub fn get_day_of_week(year_number: i64, month_number: i64, day_number: i64) -> i64 {
    // SAFETY: a pure computation.
    unsafe { timelib_sys::timelib_day_of_week(year_number, month_number, day_number) }
}

pub fn get_iso_day_of_week(year_number: i64, month_number: i64, day_number: i64) -> i64 {
    // SAFETY: a pure computation.
    unsafe { timelib_sys::timelib_iso_day_of_week(year_number, month_number, day_number) }
}

pub fn get_day_of_year(year_number: i64, month_number: i64, day_number: i64) -> i64 {
    // SAFETY: a pure computation.
    unsafe { timelib_sys::timelib_day_of_year(year_number, month_number, day_number) }
}

pub fn get_days_in_month(year_number: i64, month_number: i64) -> i64 {
    // SAFETY: a pure computation.
    unsafe { timelib_sys::timelib_days_in_month(year_number, month_number) }
}

pub fn find_day_from_week(iso_year: i64, iso_week: i64, iso_day: i64) -> i64 {
    // SAFETY: a pure computation.
    unsafe { timelib_sys::timelib_daynr_from_weeknr(iso_year, iso_week, iso_day) }
}

/// (ISO week, ISO year).
pub fn find_iso_week(year_number: i64, month_number: i64, day_number: i64) -> (i64, i64) {
    let mut iso_week = 0;
    let mut iso_year = 0;
    // SAFETY: a pure computation into the two locals.
    unsafe {
        timelib_sys::timelib_isoweek_from_date(
            year_number,
            month_number,
            day_number,
            &mut iso_week,
            &mut iso_year,
        );
    }
    (iso_week, iso_year)
}

pub fn is_valid_date(year_number: i64, month_number: i64, day_number: i64) -> bool {
    // SAFETY: a pure computation.
    unsafe { timelib_sys::timelib_valid_date(year_number, month_number, day_number) != 0 }
}

/// The C library's `strftime()` with the `struct tm` fields (sec, min,
/// hour, mday, mon, year, wday, yday, isdst): `None` when the result is
/// empty or too long.
pub fn format_strftime(
    format_text: &[u8],
    tm_field_items: &[i64; 9],
    gmt_offset: i64,
    zone_abbr: &str,
) -> Option<Vec<u8>> {
    let format_buffer = make_truncated_c_text(format_text);
    let abbr_buffer = make_c_text(zone_abbr.as_bytes()).unwrap_or_default();
    let mut buffer_size: usize = 256;
    for _ in 0..5 {
        let mut output_buffer = vec![0u8; buffer_size];
        // SAFETY: the buffer has the size passed; the texts are
        // NUL-terminated.
        let written_length = unsafe {
            timelib_sys::nphp_format_strftime(
                format_buffer.as_ptr(),
                tm_field_items.as_ptr(),
                gmt_offset as std::ffi::c_long,
                abbr_buffer.as_ptr(),
                output_buffer.as_mut_ptr().cast::<c_char>(),
                buffer_size,
            )
        };
        if written_length != 0 && written_length != buffer_size {
            output_buffer.truncate(written_length);
            return Some(output_buffer);
        }
        buffer_size *= 2;
    }
    None
}

/// The text up to its first NUL byte, as C reads it, NUL-terminated.
pub fn make_truncated_c_text(input_bytes: &[u8]) -> CString {
    let end_index = input_bytes
        .iter()
        .position(|input_byte| *input_byte == 0)
        .unwrap_or(input_bytes.len());
    CString::new(&input_bytes[..end_index]).unwrap_or_default()
}

/// The bytes followed by a NUL byte, as a zend_string keeps them.
fn make_terminated_buffer(input_bytes: &[u8]) -> Vec<u8> {
    let mut terminated_buffer = Vec::with_capacity(input_bytes.len() + 1);
    terminated_buffer.extend_from_slice(input_bytes);
    terminated_buffer.push(0);
    terminated_buffer
}

/// The text NUL-terminated; `None` when it has a NUL byte.
fn make_c_text(input_bytes: &[u8]) -> Option<CString> {
    CString::new(input_bytes).ok()
}

/// # Safety
///
/// `text_pointer` must be null or a NUL-terminated string.
unsafe fn read_c_text(text_pointer: *const c_char) -> String {
    if text_pointer.is_null() {
        return String::new();
    }
    // SAFETY: guaranteed by the caller.
    unsafe { String::from_utf8_lossy(CStr::from_ptr(text_pointer).to_bytes()).into_owned() }
}
