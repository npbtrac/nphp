//! The DNS functions of php-src's `ext/standard/dns.c` (PHP 8.5.13):
//! `dns_check_record()`/`checkdnsrr()`, `dns_get_record()` and
//! `dns_get_mx()`/`getmxrr()`. The query goes through the system
//! resolver as php-src's does on Linux (`c/nphp_dns_shim.c`); the answer
//! is parsed in Rust (`dns_record.rs`).

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpValue,
    make_string_value,
};

use crate::dns_record::{
    ANSWER_BUFFER_SIZE, DNS_TYPE_A, DNS_TYPE_A6, DNS_TYPE_AAAA, DNS_TYPE_ANY, DNS_TYPE_CAA,
    DNS_TYPE_CNAME, DNS_TYPE_HINFO, DNS_TYPE_MX, DNS_TYPE_NAPTR, DNS_TYPE_NS, DNS_TYPE_PTR,
    DNS_TYPE_SOA, DNS_TYPE_SRV, DNS_TYPE_TXT, HEADER_FIXED_SIZE, NAME_BUFFER_SIZE,
    QUESTION_FIXED_SIZE, RecordField, RecordFieldList, expand_domain_name, parse_resource_record,
    read_short_number, skip_domain_name,
};

/// `dns_check_record(string $hostname, string $type = "MX"): bool`, and
/// its alias `checkdnsrr()`.
pub fn run_dns_check_record(native_context: &mut dyn NativeContext) -> NativeResult {
    let host_name = read_host_name_argument(native_context)?;
    if host_name.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "hostname",
            "must not be empty",
        ));
    }
    let mut record_type = DNS_TYPE_MX;
    if native_context.is_argument_passed(1) {
        let type_name = native_context.read_string_argument(1);
        record_type = match find_check_record_type(type_name.get_byte_slice()) {
            Some(record_type) => record_type,
            None => {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    2,
                    "type",
                    "must be a valid DNS record type",
                ));
            }
        };
    }
    let mut answer_buffer = vec![0u8; ANSWER_BUFFER_SIZE];
    match search_dns_answer(&host_name, record_type, &mut answer_buffer) {
        SearchOutcome::AnswerLength(_) => {
            Ok(PhpValue::Bool(read_short_number(&answer_buffer, 6) != 0))
        }
        SearchOutcome::SearchFailure(_) | SearchOutcome::NoResolver => Ok(PhpValue::Bool(false)),
    }
}

/// `dns_get_record(string $hostname, int $type = DNS_ANY,
/// &$authoritative_name_servers = null, &$additional_records = null,
/// bool $raw = false): array|false`
pub fn run_dns_get_record(native_context: &mut dyn NativeContext) -> NativeResult {
    let host_name = read_host_name_argument(native_context)?;
    let type_parameter = native_context.read_int_argument(1);
    let has_authority = native_context.is_argument_passed(2);
    let has_additional = native_context.is_argument_passed(3);
    let is_raw = native_context.read_bool_argument(4);
    // zend_try_array_init(): the by-reference arrays are reset first.
    if has_authority {
        native_context.write_reference_argument(2, PhpValue::Array(PhpArray::create_empty()));
    }
    if has_additional {
        native_context.write_reference_argument(3, PhpValue::Array(PhpArray::create_empty()));
    }
    if !is_raw {
        if type_parameter & !PHP_DNS_ALL != 0 && type_parameter != PHP_DNS_ANY {
            return Err(native_context.create_argument_error(
                "ValueError",
                2,
                "type",
                "must be a DNS_* constant",
            ));
        }
    } else if !(1..=0xffff).contains(&type_parameter) {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "type",
            "must be between 1 and 65535 when argument #5 ($raw) is true",
        ));
    }
    let mut record_lookup = RecordLookup {
        answer_record_items: Vec::new(),
        authority_record_items: Vec::new(),
        additional_record_items: Vec::new(),
    };
    let lookup_result = record_lookup.run_record_lookup(
        native_context,
        &host_name,
        type_parameter,
        has_authority,
        has_additional,
        is_raw,
    );
    if has_authority {
        let authority_array = convert_record_items(&record_lookup.authority_record_items);
        native_context.write_reference_argument(2, PhpValue::Array(authority_array));
    }
    if has_additional {
        let additional_array = convert_record_items(&record_lookup.additional_record_items);
        native_context.write_reference_argument(3, PhpValue::Array(additional_array));
    }
    Ok(match lookup_result {
        Some(()) => PhpValue::Array(convert_record_items(&record_lookup.answer_record_items)),
        None => PhpValue::Bool(false),
    })
}

/// `dns_get_mx(string $hostname, &$hosts, &$weights = null): bool`, and
/// its alias `getmxrr()`.
pub fn run_dns_get_mx(native_context: &mut dyn NativeContext) -> NativeResult {
    let host_name = read_host_name_argument(native_context)?;
    let has_weights = native_context.is_argument_passed(2);
    native_context.write_reference_argument(1, PhpValue::Array(PhpArray::create_empty()));
    if has_weights {
        native_context.write_reference_argument(2, PhpValue::Array(PhpArray::create_empty()));
    }
    let mut answer_buffer = vec![0u8; ANSWER_BUFFER_SIZE];
    let SearchOutcome::AnswerLength(answer_length) =
        search_dns_answer(&host_name, DNS_TYPE_MX, &mut answer_buffer)
    else {
        return Ok(PhpValue::Bool(false));
    };
    let mut exchange_name_items = Vec::new();
    let mut weight_items = Vec::new();
    let is_complete = collect_mail_exchange_items(
        &answer_buffer,
        answer_length,
        &mut exchange_name_items,
        &mut weight_items,
    );
    let has_exchange = !exchange_name_items.is_empty();
    native_context.write_reference_argument(
        1,
        PhpValue::Array(PhpArray::create_list(
            exchange_name_items
                .iter()
                .map(|exchange_name| make_string_value(exchange_name))
                .collect(),
        )),
    );
    if has_weights {
        native_context.write_reference_argument(
            2,
            PhpValue::Array(PhpArray::create_list(
                weight_items
                    .iter()
                    .map(|exchange_weight| PhpValue::Int(i64::from(*exchange_weight)))
                    .collect(),
            )),
        );
    }
    Ok(PhpValue::Bool(is_complete && has_exchange))
}

/// php-src's `PHP_DNS_*` flags of `dns_get_record()`'s `$type`.
const PHP_DNS_A: i64 = 0x0000_0001;
const PHP_DNS_NS: i64 = 0x0000_0002;
const PHP_DNS_CNAME: i64 = 0x0000_0010;
const PHP_DNS_SOA: i64 = 0x0000_0020;
const PHP_DNS_PTR: i64 = 0x0000_0800;
const PHP_DNS_HINFO: i64 = 0x0000_1000;
const PHP_DNS_CAA: i64 = 0x0000_2000;
const PHP_DNS_MX: i64 = 0x0000_4000;
const PHP_DNS_TXT: i64 = 0x0000_8000;
const PHP_DNS_A6: i64 = 0x0100_0000;
const PHP_DNS_SRV: i64 = 0x0200_0000;
const PHP_DNS_NAPTR: i64 = 0x0400_0000;
const PHP_DNS_AAAA: i64 = 0x0800_0000;
const PHP_DNS_ANY: i64 = 0x1000_0000;
const PHP_DNS_ALL: i64 = PHP_DNS_A
    | PHP_DNS_NS
    | PHP_DNS_CNAME
    | PHP_DNS_SOA
    | PHP_DNS_PTR
    | PHP_DNS_HINFO
    | PHP_DNS_CAA
    | PHP_DNS_MX
    | PHP_DNS_TXT
    | PHP_DNS_A6
    | PHP_DNS_SRV
    | PHP_DNS_NAPTR
    | PHP_DNS_AAAA;

/// `dns_get_record()`'s steps 0 to `PHP_DNS_NUM_TYPES - 1`: the flag
/// each step checks and the type it queries, in php-src's order.
const TYPE_STEP_ITEMS: &[(i64, i64)] = &[
    (PHP_DNS_A, DNS_TYPE_A),
    (PHP_DNS_NS, DNS_TYPE_NS),
    (PHP_DNS_CNAME, DNS_TYPE_CNAME),
    (PHP_DNS_SOA, DNS_TYPE_SOA),
    (PHP_DNS_PTR, DNS_TYPE_PTR),
    (PHP_DNS_HINFO, DNS_TYPE_HINFO),
    (PHP_DNS_MX, DNS_TYPE_MX),
    (PHP_DNS_TXT, DNS_TYPE_TXT),
    (PHP_DNS_AAAA, DNS_TYPE_AAAA),
    (PHP_DNS_SRV, DNS_TYPE_SRV),
    (PHP_DNS_NAPTR, DNS_TYPE_NAPTR),
    (PHP_DNS_A6, DNS_TYPE_A6),
    (PHP_DNS_CAA, DNS_TYPE_CAA),
];

/// `PHP_DNS_NUM_TYPES`.
const TYPE_STEP_COUNT: i64 = 13;

/// `C_IN`.
const CLASS_INTERNET: i32 = 1;

/// The resolver's `h_errno` values (the same in glibc and musl).
const HOST_NOT_FOUND: i32 = 1;
const TRY_AGAIN: i32 = 2;
const NO_RECOVERY: i32 = 3;
const NO_DATA: i32 = 4;

/// How a resolver search ended.
enum SearchOutcome {
    /// The answer's length in the buffer.
    AnswerLength(usize),
    /// The search failed, with the resolver's `h_errno`.
    SearchFailure(i32),
    /// The resolver couldn't be set up (php-src's failing `res_ninit()`).
    NoResolver,
}

/// The records `dns_get_record()` collects, section by section.
struct RecordLookup {
    answer_record_items: Vec<RecordFieldList>,
    authority_record_items: Vec<RecordFieldList>,
    additional_record_items: Vec<RecordFieldList>,
}

impl RecordLookup {
    /// php-src's query loop: one query per type in `$type`'s mask, then
    /// a `DNS_T_ANY` query for the additional records when they are
    /// wanted; `DNS_ANY` queries `DNS_T_ANY` once. `None` is a failed
    /// query (php-src returns `false`, keeping what the by-reference
    /// arrays got).
    fn run_record_lookup(
        &mut self,
        native_context: &mut dyn NativeContext,
        host_name: &[u8],
        type_parameter: i64,
        has_authority: bool,
        has_additional: bool,
        is_raw: bool,
    ) -> Option<()> {
        let mut answer_buffer = vec![0u8; ANSWER_BUFFER_SIZE];
        let mut loop_step: i64 = if is_raw {
            -1
        } else if type_parameter == PHP_DNS_ANY {
            TYPE_STEP_COUNT + 1
        } else {
            0
        };
        let step_limit = if has_additional {
            TYPE_STEP_COUNT + 2
        } else {
            TYPE_STEP_COUNT
        };
        let mut is_first_query = true;
        let mut should_store = true;
        while loop_step < step_limit || is_first_query {
            is_first_query = false;
            let current_step = loop_step;
            loop_step += 1;
            let type_to_fetch = match current_step {
                -1 => {
                    // Raw: the asked type, then straight to the
                    // additional records.
                    loop_step = TYPE_STEP_COUNT;
                    type_parameter
                }
                TYPE_STEP_COUNT => {
                    should_store = false;
                    continue;
                }
                0..TYPE_STEP_COUNT => {
                    let (type_flag, record_type) = TYPE_STEP_ITEMS[current_step as usize];
                    if type_parameter & type_flag != 0 {
                        record_type
                    } else {
                        0
                    }
                }
                _ => DNS_TYPE_ANY,
            };
            if type_to_fetch == 0 {
                continue;
            }
            let answer_length =
                match search_dns_answer(host_name, type_to_fetch, &mut answer_buffer) {
                    SearchOutcome::AnswerLength(answer_length) => answer_length,
                    SearchOutcome::NoResolver => return None,
                    SearchOutcome::SearchFailure(NO_DATA | HOST_NOT_FOUND) => continue,
                    SearchOutcome::SearchFailure(error_number) => {
                        native_context.report_warning(match error_number {
                            NO_RECOVERY => "An unexpected server failure occurred.",
                            TRY_AGAIN => "A temporary server error occurred.",
                            _ => "DNS Query failed",
                        });
                        return None;
                    }
                };
            self.parse_answer_sections(
                native_context,
                &answer_buffer,
                answer_length,
                type_to_fetch,
                should_store,
                has_authority,
                has_additional,
                is_raw,
            )?;
        }
        Some(())
    }

    /// Reads one answer: skips the questions, then collects the answer
    /// records and, when asked for, the authority and additional ones.
    #[allow(clippy::too_many_arguments)]
    fn parse_answer_sections(
        &mut self,
        native_context: &mut dyn NativeContext,
        answer_buffer: &[u8],
        end_offset: usize,
        type_to_fetch: i64,
        should_store: bool,
        has_authority: bool,
        has_additional: bool,
        is_raw: bool,
    ) -> Option<()> {
        let question_count = read_short_number(answer_buffer, 4);
        let mut answer_count = read_short_number(answer_buffer, 6);
        let mut authority_count = read_short_number(answer_buffer, 8);
        let mut additional_count = read_short_number(answer_buffer, 10);
        let mut cursor_offset = Some(HEADER_FIXED_SIZE);
        // The questions are only there for the names' pointers.
        for _ in 0..question_count {
            let question_offset = cursor_offset.unwrap_or(0);
            let Some(name_length) = skip_domain_name(answer_buffer, question_offset, end_offset)
            else {
                native_context.report_warning("Unable to parse DNS data received");
                return None;
            };
            cursor_offset = Some(question_offset + name_length + QUESTION_FIXED_SIZE);
        }
        while answer_count > 0 {
            answer_count -= 1;
            let Some(record_offset) =
                cursor_offset.filter(|record_offset| *record_offset < end_offset)
            else {
                break;
            };
            let record_parse = parse_resource_record(
                answer_buffer,
                end_offset,
                record_offset,
                type_to_fetch,
                should_store,
                is_raw,
            );
            cursor_offset = record_parse.next_offset;
            if let Some(record_fields) = record_parse.record_fields
                && should_store
            {
                self.answer_record_items.push(record_fields);
            }
        }
        if has_authority || has_additional {
            // The authority records are walked when only the additional
            // ones are wanted, to get past them.
            while authority_count > 0 {
                authority_count -= 1;
                let Some(record_offset) =
                    cursor_offset.filter(|record_offset| *record_offset < end_offset)
                else {
                    break;
                };
                let record_parse = parse_resource_record(
                    answer_buffer,
                    end_offset,
                    record_offset,
                    DNS_TYPE_ANY,
                    has_authority,
                    is_raw,
                );
                cursor_offset = record_parse.next_offset;
                if let Some(record_fields) = record_parse.record_fields {
                    self.authority_record_items.push(record_fields);
                }
            }
        }
        if has_additional {
            while additional_count > 0 {
                additional_count -= 1;
                let Some(record_offset) =
                    cursor_offset.filter(|record_offset| *record_offset < end_offset)
                else {
                    break;
                };
                let record_parse = parse_resource_record(
                    answer_buffer,
                    end_offset,
                    record_offset,
                    DNS_TYPE_ANY,
                    true,
                    is_raw,
                );
                cursor_offset = record_parse.next_offset;
                if let Some(record_fields) = record_parse.record_fields {
                    self.additional_record_items.push(record_fields);
                }
            }
        }
        Some(())
    }
}

/// `$hostname`, a path parameter (`Z_PARAM_PATH`): no NUL bytes.
fn read_host_name_argument(native_context: &mut dyn NativeContext) -> Result<Vec<u8>, NativeError> {
    let host_name = native_context.read_string_argument(0);
    if host_name.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "hostname",
            "must not contain any null bytes",
        ));
    }
    Ok(host_name.get_byte_slice().to_vec())
}

/// `dns_check_record()`'s `$type` names, matched case-insensitively.
fn find_check_record_type(type_name: &[u8]) -> Option<i64> {
    const TYPE_NAME_ITEMS: &[(&[u8], i64)] = &[
        (b"A", DNS_TYPE_A),
        (b"NS", DNS_TYPE_NS),
        (b"MX", DNS_TYPE_MX),
        (b"PTR", DNS_TYPE_PTR),
        (b"ANY", DNS_TYPE_ANY),
        (b"SOA", DNS_TYPE_SOA),
        (b"CAA", DNS_TYPE_CAA),
        (b"TXT", DNS_TYPE_TXT),
        (b"CNAME", DNS_TYPE_CNAME),
        (b"AAAA", DNS_TYPE_AAAA),
        (b"SRV", DNS_TYPE_SRV),
        (b"NAPTR", DNS_TYPE_NAPTR),
        (b"A6", DNS_TYPE_A6),
    ];
    TYPE_NAME_ITEMS
        .iter()
        .find(|(known_name, _)| known_name.eq_ignore_ascii_case(type_name))
        .map(|(_, record_type)| *record_type)
}

/// `dns_get_mx()`'s walk over the answer (PHP 8.5.13's): the mail
/// exchanges' names and weights. `false` where php-src returns `false`
/// midway (what was collected stays in `$hosts`). PHP 8.5.13 reads each
/// record's type, length and weight without checking them against the
/// answer's end, and moves past an exchange by its name's length; those
/// reads see the zeroed buffer here too, and past the buffer read as zero.
fn collect_mail_exchange_items(
    answer_buffer: &[u8],
    end_offset: usize,
    exchange_name_items: &mut Vec<Vec<u8>>,
    weight_items: &mut Vec<u16>,
) -> bool {
    let mut cursor_offset = HEADER_FIXED_SIZE;
    for _ in 0..read_short_number(answer_buffer, 4) {
        let Some(name_length) = skip_domain_name(answer_buffer, cursor_offset, end_offset) else {
            return false;
        };
        cursor_offset += name_length + QUESTION_FIXED_SIZE;
    }
    let mut answer_count = read_short_number(answer_buffer, 6);
    while answer_count > 0 && cursor_offset < end_offset {
        answer_count -= 1;
        let Some(name_length) = skip_domain_name(answer_buffer, cursor_offset, end_offset) else {
            return false;
        };
        cursor_offset += name_length;
        let record_type = i64::from(read_short_number(answer_buffer, cursor_offset));
        let data_length = usize::from(read_short_number(answer_buffer, cursor_offset + 8));
        cursor_offset += 10;
        if record_type != DNS_TYPE_MX {
            cursor_offset += data_length;
            continue;
        }
        let exchange_weight = read_short_number(answer_buffer, cursor_offset);
        cursor_offset += 2;
        let Some((name_length, exchange_name)) = expand_domain_name(
            answer_buffer,
            end_offset,
            cursor_offset,
            NAME_BUFFER_SIZE - 1,
        ) else {
            return false;
        };
        cursor_offset += name_length;
        exchange_name_items.push(exchange_name);
        weight_items.push(exchange_weight);
    }
    true
}

/// The records as PHP arrays.
fn convert_record_items(record_items: &[RecordFieldList]) -> PhpArray {
    PhpArray::create_list(
        record_items
            .iter()
            .map(|record_fields| {
                let mut record_array = PhpArray::create_empty();
                for (field_name, field_value) in record_fields {
                    record_array.set_value((*field_name).into(), convert_record_field(field_value));
                }
                PhpValue::Array(record_array)
            })
            .collect(),
    )
}

fn convert_record_field(field_value: &RecordField) -> PhpValue {
    match field_value {
        RecordField::TextValue(field_text) => make_string_value(field_text),
        RecordField::NumberValue(field_number) => PhpValue::Int(*field_number),
        RecordField::TextList(text_items) => PhpValue::Array(PhpArray::create_list(
            text_items
                .iter()
                .map(|text_item| make_string_value(text_item))
                .collect(),
        )),
    }
}

#[cfg(unix)]
unsafe extern "C" {
    fn nphp_search_dns_answer(
        host_name: *const libc::c_char,
        record_class: libc::c_int,
        record_type: libc::c_int,
        answer_buffer: *mut u8,
        buffer_length: libc::c_int,
        error_number: *mut libc::c_int,
    ) -> libc::c_int;
}

/// The system resolver's answer for `host_name`'s records of
/// `record_type`, written to `answer_buffer`.
#[cfg(unix)]
fn search_dns_answer(
    host_name: &[u8],
    record_type: i64,
    answer_buffer: &mut [u8],
) -> SearchOutcome {
    let Ok(host_text) = std::ffi::CString::new(host_name) else {
        return SearchOutcome::SearchFailure(HOST_NOT_FOUND);
    };
    let buffer_length = answer_buffer.len().min(i32::MAX as usize);
    let mut error_number: libc::c_int = 0;
    // SAFETY: the name is NUL-terminated, the buffer is writable for
    // `buffer_length` bytes and the shim writes only there and to
    // `error_number`.
    let answer_length = unsafe {
        nphp_search_dns_answer(
            host_text.as_ptr(),
            CLASS_INTERNET,
            record_type as libc::c_int,
            answer_buffer.as_mut_ptr(),
            buffer_length as libc::c_int,
            &mut error_number,
        )
    };
    match answer_length {
        -2 => SearchOutcome::NoResolver,
        // A truncated answer's length can be the whole message's: only
        // what is in the buffer is read.
        answer_length if answer_length >= 0 => {
            SearchOutcome::AnswerLength((answer_length as usize).min(buffer_length))
        }
        _ => SearchOutcome::SearchFailure(error_number),
    }
}

/// No system resolver: every search fails as a host that isn't found.
#[cfg(not(unix))]
fn search_dns_answer(
    _host_name: &[u8],
    _record_type: i64,
    _answer_buffer: &mut [u8],
) -> SearchOutcome {
    SearchOutcome::SearchFailure(HOST_NOT_FOUND)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An MX answer for `test.example` with `answer_count` in its header
    /// and these records, in a zeroed buffer as the resolver leaves it.
    fn build_mx_answer(answer_count: u16, record_items: &[(u16, &[u8])]) -> (Vec<u8>, usize) {
        let mut answer_bytes = vec![0, 0, 0x81, 0x80, 0, 1];
        answer_bytes.extend_from_slice(&answer_count.to_be_bytes());
        answer_bytes.extend_from_slice(&[0, 0, 0, 0]);
        answer_bytes.extend_from_slice(b"\x04test\x07example\x00\x00\x0f\x00\x01");
        for (record_type, data_bytes) in record_items {
            answer_bytes.extend_from_slice(b"\xc0\x0c");
            answer_bytes.extend_from_slice(&record_type.to_be_bytes());
            answer_bytes.extend_from_slice(&[0, 1, 0, 0, 0x0e, 0x10]);
            answer_bytes.extend_from_slice(&(data_bytes.len() as u16).to_be_bytes());
            answer_bytes.extend_from_slice(data_bytes);
        }
        let end_offset = answer_bytes.len();
        answer_bytes.resize(ANSWER_BUFFER_SIZE, 0);
        (answer_bytes, end_offset)
    }

    fn collect_mx_result(answer_bytes: &[u8], end_offset: usize) -> (bool, Vec<Vec<u8>>, Vec<u16>) {
        let mut exchange_name_items = Vec::new();
        let mut weight_items = Vec::new();
        let is_complete = collect_mail_exchange_items(
            answer_bytes,
            end_offset,
            &mut exchange_name_items,
            &mut weight_items,
        );
        (is_complete, exchange_name_items, weight_items)
    }

    #[test]
    fn collects_mail_exchanges_between_other_records() {
        let (answer_bytes, end_offset) = build_mx_answer(
            4,
            &[
                (1, b"\x01\x01\x01\x01"),
                (15, b"\x00\x1e\x01c\x02mx\x00"),
                (16, b"\x02hi"),
                (15, b"\xff\xff\x01b\xc0\x0c"),
            ],
        );
        assert_eq!(
            collect_mx_result(&answer_bytes, end_offset),
            (
                true,
                vec![b"c.mx".to_vec(), b"b.test.example".to_vec()],
                vec![30, 65535]
            )
        );
    }

    #[test]
    fn keeps_exchanges_found_before_a_broken_record() {
        // PHP 8.5.13 reads the one-byte record's weight past its data and
        // expands the next record's owner as its name.
        let (answer_bytes, end_offset) = build_mx_answer(
            3,
            &[
                (15, b"\x00\x0a\x01a\x02mx\x00"),
                (15, b"\x01"),
                (15, b"\x00\x05\x01z\x02mx\x00"),
            ],
        );
        let (is_complete, exchange_name_items, weight_items) =
            collect_mx_result(&answer_bytes, end_offset);
        assert!(is_complete);
        assert_eq!(exchange_name_items[0], b"a.mx");
        assert_eq!(weight_items[0], 10);
        assert_eq!(exchange_name_items.len(), 2);
        // A name pointing past the answer stops with `false`.
        let (answer_bytes, end_offset) = build_mx_answer(
            2,
            &[(15, b"\x00\x0a\x01a\x02mx\x00"), (15, b"\x00\x07\xc3\xff")],
        );
        assert_eq!(
            collect_mx_result(&answer_bytes, end_offset),
            (false, vec![b"a.mx".to_vec()], vec![10])
        );
    }

    #[test]
    fn stops_at_the_answer_end_whatever_the_counts_say() {
        let (answer_bytes, end_offset) =
            build_mx_answer(65535, &[(15, b"\x00\x0a\x01a\x02mx\x00")]);
        assert_eq!(
            collect_mx_result(&answer_bytes, end_offset),
            (true, vec![b"a.mx".to_vec()], vec![10])
        );
        // A question count past the questions there are.
        let (mut answer_bytes, end_offset) = build_mx_answer(0, &[]);
        answer_bytes[4] = 0xff;
        assert!(!collect_mx_result(&answer_bytes, end_offset).0);
        // Reads at the end of the whole buffer.
        let mut answer_bytes = vec![0u8; 16];
        answer_bytes[7] = 1;
        answer_bytes[12] = 0xc0;
        answer_bytes[15] = 15;
        let end_offset = answer_bytes.len();
        assert!(!collect_mx_result(&answer_bytes, end_offset).0);
        let mut answer_bytes = vec![0u8; 13];
        answer_bytes[7] = 1;
        let end_offset = answer_bytes.len();
        assert_eq!(
            collect_mx_result(&answer_bytes, end_offset),
            (true, Vec::new(), Vec::new())
        );
    }

    #[test]
    fn matches_check_record_type_names_case_insensitively() {
        assert_eq!(find_check_record_type(b"mx"), Some(DNS_TYPE_MX));
        assert_eq!(find_check_record_type(b"Naptr"), Some(DNS_TYPE_NAPTR));
        assert_eq!(find_check_record_type(b"a6"), Some(DNS_TYPE_A6));
        assert_eq!(find_check_record_type(b"HINFO"), None);
        assert_eq!(find_check_record_type(b""), None);
    }
}
