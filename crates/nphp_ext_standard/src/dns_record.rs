//! DNS answers, parsed as php-src's `ext/standard/dns.c` parses them
//! (PHP 8.5.13): `php_parserr()` for `dns_get_record()`, with glibc's
//! `dn_expand()` and `dn_skipname()` (`ns_name_unpack()`,
//! `ns_name_ntop()` and `ns_name_skip()`) for the names. It is PHP
//! 8.5.13's parser: a record whose data runs short is kept as far as it
//! was read, and an A record's four bytes are read past a shorter record
//! (later PHP versions drop such records).
//!
//! php-src walks the answer with a pointer and checks it against the
//! answer's end before each read (`CHECKCP`); here the pointer is an
//! offset into the whole 64 KiB answer buffer, and every read is checked,
//! so a truncated or hostile answer stops the parse where php-src's does
//! and never reads outside the buffer.

/// php-src's `querybuf`: the size of the buffer answers are written to.
pub(crate) const ANSWER_BUFFER_SIZE: usize = 65536;
/// `HFIXEDSZ`: the fixed header before the question section.
pub(crate) const HEADER_FIXED_SIZE: usize = 12;
/// `QFIXEDSZ`: a question's type and class after its name.
pub(crate) const QUESTION_FIXED_SIZE: usize = 4;

pub(crate) const DNS_TYPE_A: i64 = 1;
pub(crate) const DNS_TYPE_NS: i64 = 2;
pub(crate) const DNS_TYPE_CNAME: i64 = 5;
pub(crate) const DNS_TYPE_SOA: i64 = 6;
pub(crate) const DNS_TYPE_PTR: i64 = 12;
pub(crate) const DNS_TYPE_HINFO: i64 = 13;
pub(crate) const DNS_TYPE_MX: i64 = 15;
pub(crate) const DNS_TYPE_TXT: i64 = 16;
pub(crate) const DNS_TYPE_AAAA: i64 = 28;
pub(crate) const DNS_TYPE_SRV: i64 = 33;
pub(crate) const DNS_TYPE_NAPTR: i64 = 35;
pub(crate) const DNS_TYPE_A6: i64 = 38;
pub(crate) const DNS_TYPE_ANY: i64 = 255;
pub(crate) const DNS_TYPE_CAA: i64 = 257;

/// php-src's `MAXHOSTNAMELEN` in `dns.c` (redefined to 1024): the size of
/// the `name` buffer `php_parserr()` expands names into.
pub(crate) const NAME_BUFFER_SIZE: usize = 1024;

/// One value of a record's array.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RecordField {
    TextValue(Vec<u8>),
    NumberValue(i64),
    TextList(Vec<Vec<u8>>),
}

/// A record's array: its keys and values, in php-src's order.
pub(crate) type RecordFieldList = Vec<(&'static str, RecordField)>;

/// What `php_parserr()` returns: where the next record starts (`None` for
/// php-src's `NULL`, which ends the section and the ones after it) and
/// the record's array (`None` for an undefined `subarray`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecordParse {
    pub(crate) next_offset: Option<usize>,
    pub(crate) record_fields: Option<RecordFieldList>,
}

/// Reads a big-endian 16-bit number (`GETSHORT`); bytes past the buffer
/// read as zero, but every caller checks the bounds first.
pub(crate) fn read_short_number(answer_bytes: &[u8], byte_offset: usize) -> u16 {
    let high_byte = read_answer_byte(answer_bytes, byte_offset);
    let low_byte = read_answer_byte(answer_bytes, byte_offset + 1);
    u16::from_be_bytes([high_byte, low_byte])
}

/// glibc's `dn_skipname()`: the length of the (possibly compressed) name
/// at `name_offset`, or `None` when it runs past `end_offset` or has a
/// reserved label type.
pub(crate) fn skip_domain_name(
    answer_bytes: &[u8],
    name_offset: usize,
    end_offset: usize,
) -> Option<usize> {
    let mut cursor_offset = name_offset;
    while cursor_offset < end_offset {
        let label_byte = read_answer_byte(answer_bytes, cursor_offset);
        cursor_offset += 1;
        if label_byte == 0 {
            return Some(cursor_offset - name_offset);
        }
        match label_byte & 0xc0 {
            0 => {
                if end_offset - cursor_offset < usize::from(label_byte) {
                    return None;
                }
                cursor_offset += usize::from(label_byte);
            }
            0xc0 => {
                if cursor_offset == end_offset {
                    return None;
                }
                return Some(cursor_offset + 1 - name_offset);
            }
            _ => return None,
        }
    }
    None
}

/// glibc's `dn_expand()`: the (possibly compressed) name at
/// `name_offset` as text (`ns_name_ntop()`'s escapes, "" for the root),
/// with how many bytes it takes at `name_offset`. `None` when it can't be
/// read: it runs past `end_offset`, a pointer points past it, the
/// pointers loop, it is longer than 255 bytes, or its text doesn't fit in
/// `output_size` bytes (with the terminating NUL).
pub(crate) fn expand_domain_name(
    answer_bytes: &[u8],
    end_offset: usize,
    name_offset: usize,
    output_size: usize,
) -> Option<(usize, Vec<u8>)> {
    let (consumed_length, wire_name) = unpack_wire_name(answer_bytes, end_offset, name_offset)?;
    let mut name_text = convert_wire_name_to_text(&wire_name, output_size)?;
    if name_text.first() == Some(&b'.') {
        // dn_expand() turns the root's "." into "".
        name_text.clear();
    }
    Some((consumed_length, name_text))
}

/// php-src's `php_parserr()`: the resource record at `record_offset`.
/// `type_to_fetch` skips records of other types (unless it is
/// `DNS_TYPE_ANY`), `should_store` skips building the array and `is_raw`
/// gives the record's type number and data instead of its fields.
pub(crate) fn parse_resource_record(
    answer_bytes: &[u8],
    end_offset: usize,
    record_offset: usize,
    type_to_fetch: i64,
    should_store: bool,
    is_raw: bool,
) -> RecordParse {
    const FAILED_PARSE: RecordParse = RecordParse {
        next_offset: None,
        record_fields: None,
    };
    let name_limit = NAME_BUFFER_SIZE - 2;
    let Some((name_length, host_name)) =
        expand_domain_name(answer_bytes, end_offset, record_offset, name_limit)
    else {
        return FAILED_PARSE;
    };
    let mut cursor_offset = record_offset + name_length;
    if cursor_offset + 10 > end_offset {
        return FAILED_PARSE;
    }
    let record_type = i64::from(read_short_number(answer_bytes, cursor_offset));
    let time_to_live = read_long_number(answer_bytes, cursor_offset + 4);
    let data_length = usize::from(read_short_number(answer_bytes, cursor_offset + 8));
    cursor_offset += 10;
    if cursor_offset + data_length > end_offset {
        return FAILED_PARSE;
    }
    if data_length == 0 {
        // No data in the response: php-src stops here.
        return FAILED_PARSE;
    }
    if (type_to_fetch != DNS_TYPE_ANY && record_type != type_to_fetch) || !should_store {
        return RecordParse {
            next_offset: Some(cursor_offset + data_length),
            record_fields: None,
        };
    }
    let mut record_fields: RecordFieldList = vec![
        ("host", RecordField::TextValue(host_name)),
        ("class", RecordField::TextValue(b"IN".to_vec())),
        ("ttl", RecordField::NumberValue(time_to_live)),
    ];
    if is_raw {
        record_fields.push(("type", RecordField::NumberValue(record_type)));
        record_fields.push((
            "data",
            RecordField::TextValue(
                answer_bytes[cursor_offset..cursor_offset + data_length].to_vec(),
            ),
        ));
        return RecordParse {
            next_offset: Some(cursor_offset + data_length),
            record_fields: Some(record_fields),
        };
    }
    let mut record_reader = RecordDataReader {
        answer_bytes,
        end_offset,
        cursor_offset,
        data_length,
        record_fields,
    };
    match record_reader.read_record_data(record_type) {
        Some(true) => RecordParse {
            next_offset: Some(record_reader.cursor_offset),
            record_fields: Some(record_reader.record_fields),
        },
        // php-src's `default:` case: a type it doesn't know is skipped.
        Some(false) => RecordParse {
            next_offset: Some(record_reader.cursor_offset),
            record_fields: None,
        },
        // PHP 8.5.13's `CHECKCP()` and failed name expansions return
        // `NULL` and keep the record built so far, which the caller
        // still adds.
        None => RecordParse {
            next_offset: None,
            record_fields: Some(record_reader.record_fields),
        },
    }
}

/// glibc's `NS_MAXCDNAME`: the longest name in wire form.
const MAX_WIRE_NAME_SIZE: usize = 255;

/// A byte of the answer buffer; php-src reads one byte past its checks
/// in the A6 case, which reads as zero past the buffer here.
fn read_answer_byte(answer_bytes: &[u8], byte_offset: usize) -> u8 {
    answer_bytes.get(byte_offset).copied().unwrap_or(0)
}

/// A big-endian 32-bit number (`GETLONG`), as the `long` php-src stores
/// it in (never negative).
fn read_long_number(answer_bytes: &[u8], byte_offset: usize) -> i64 {
    let high_short = u32::from(read_short_number(answer_bytes, byte_offset));
    let low_short = u32::from(read_short_number(answer_bytes, byte_offset + 2));
    i64::from((high_short << 16) | low_short)
}

/// glibc's `ns_name_unpack()` into a `NS_MAXCDNAME` buffer: the name in
/// wire form with its pointers followed, and how many bytes it takes at
/// `name_offset`.
fn unpack_wire_name(
    answer_bytes: &[u8],
    end_offset: usize,
    name_offset: usize,
) -> Option<(usize, Vec<u8>)> {
    if name_offset >= end_offset {
        return None;
    }
    let mut wire_name = Vec::new();
    let mut source_offset = name_offset;
    let mut consumed_length = None;
    let mut checked_length = 0usize;
    loop {
        let label_byte = read_answer_byte(answer_bytes, source_offset);
        source_offset += 1;
        if label_byte == 0 {
            break;
        }
        match label_byte & 0xc0 {
            0 => {
                let label_length = usize::from(label_byte);
                // `n >= dstlim - dstp || n >= eom - srcp`.
                if label_length >= MAX_WIRE_NAME_SIZE - wire_name.len()
                    || label_length >= end_offset.saturating_sub(source_offset)
                {
                    return None;
                }
                checked_length += label_length + 1;
                wire_name.push(label_byte);
                wire_name
                    .extend_from_slice(&answer_bytes[source_offset..source_offset + label_length]);
                source_offset += label_length;
            }
            0xc0 => {
                if source_offset >= end_offset {
                    return None;
                }
                if consumed_length.is_none() {
                    consumed_length = Some(source_offset - name_offset + 1);
                }
                let target_offset = (usize::from(label_byte & 0x3f) << 8)
                    | usize::from(read_answer_byte(answer_bytes, source_offset));
                if target_offset >= end_offset {
                    return None;
                }
                source_offset = target_offset;
                checked_length += 2;
                // Having looked at the whole message means a loop.
                if checked_length >= end_offset {
                    return None;
                }
            }
            _ => return None,
        }
    }
    if wire_name.len() >= MAX_WIRE_NAME_SIZE {
        return None;
    }
    wire_name.push(0);
    Some((
        consumed_length.unwrap_or_else(|| source_offset - name_offset),
        wire_name,
    ))
}

/// glibc's `ns_name_ntop()`: a wire-form name as text, with `.`, `"`,
/// `;`, `\`, `(`, `)`, `@` and `$` escaped by a backslash and unprintable
/// bytes as `\DDD`; `None` when it doesn't fit in `output_size` bytes.
fn convert_wire_name_to_text(wire_name: &[u8], output_size: usize) -> Option<Vec<u8>> {
    let mut name_text: Vec<u8> = Vec::new();
    let mut wire_offset = 0;
    loop {
        let label_length = usize::from(*wire_name.get(wire_offset)?);
        wire_offset += 1;
        if label_length == 0 {
            break;
        }
        if label_length & 0xc0 == 0xc0 {
            return None;
        }
        if !name_text.is_empty() {
            if name_text.len() >= output_size {
                return None;
            }
            name_text.push(b'.');
        }
        if name_text.len() + label_length >= output_size {
            return None;
        }
        for label_byte in wire_name.get(wire_offset..wire_offset + label_length)? {
            if matches!(
                label_byte,
                b'"' | b'.' | b';' | b'\\' | b'(' | b')' | b'@' | b'$'
            ) {
                if name_text.len() + 1 >= output_size {
                    return None;
                }
                name_text.push(b'\\');
                name_text.push(*label_byte);
            } else if *label_byte <= 0x20 || *label_byte >= 0x7f {
                if name_text.len() + 3 >= output_size {
                    return None;
                }
                name_text.push(b'\\');
                name_text.push(b'0' + label_byte / 100);
                name_text.push(b'0' + (label_byte % 100) / 10);
                name_text.push(b'0' + label_byte % 10);
            } else {
                if name_text.len() >= output_size {
                    return None;
                }
                name_text.push(*label_byte);
            }
        }
        wire_offset += label_length;
    }
    if name_text.is_empty() {
        if output_size == 0 {
            return None;
        }
        name_text.push(b'.');
    }
    if name_text.len() >= output_size {
        return None;
    }
    Some(name_text)
}

/// The record's data, read by php-src's `switch (type)`.
struct RecordDataReader<'answer_data> {
    answer_bytes: &'answer_data [u8],
    end_offset: usize,
    cursor_offset: usize,
    data_length: usize,
    record_fields: RecordFieldList,
}

impl RecordDataReader<'_> {
    /// Adds the fields of a record of `record_type`: `Some(true)` with
    /// fields, `Some(false)` for a type php-src skips, `None` where
    /// php-src returns `NULL` and stops.
    fn read_record_data(&mut self, record_type: i64) -> Option<bool> {
        match record_type {
            DNS_TYPE_A => {
                // Four bytes are read whatever the record's length; the
                // next record starts after its length.
                self.check_room(4)?;
                self.push_text_field("type", b"A");
                let octet_bytes = &self.answer_bytes[self.cursor_offset..self.cursor_offset + 4];
                let address_text = format!(
                    "{}.{}.{}.{}",
                    octet_bytes[0], octet_bytes[1], octet_bytes[2], octet_bytes[3]
                );
                self.push_text_field("ip", address_text.as_bytes());
                self.cursor_offset += self.data_length;
            }
            DNS_TYPE_MX | DNS_TYPE_CNAME | DNS_TYPE_NS | DNS_TYPE_PTR => {
                if record_type == DNS_TYPE_MX {
                    self.check_room(2)?;
                    self.push_text_field("type", b"MX");
                    let mail_priority = self.read_short_field();
                    self.push_number_field("pri", mail_priority);
                } else {
                    let type_name: &[u8] = match record_type {
                        DNS_TYPE_CNAME => b"CNAME",
                        DNS_TYPE_NS => b"NS",
                        _ => b"PTR",
                    };
                    self.push_text_field("type", type_name);
                }
                let target_name = self.read_name_field()?;
                self.push_text_field("target", &target_name);
            }
            DNS_TYPE_HINFO => {
                // See RFC 1010 for the values.
                self.push_text_field("type", b"HINFO");
                let cpu_text = self.read_character_string()?;
                self.push_text_field("cpu", &cpu_text);
                let system_text = self.read_character_string()?;
                self.push_text_field("os", &system_text);
            }
            DNS_TYPE_CAA => {
                // RFC 6844: a flags byte, the tag's length and the tag,
                // then the value up to the record's end.
                self.push_text_field("type", b"CAA");
                self.check_room(1)?;
                let flag_byte = self.read_byte_field();
                self.push_number_field("flags", i64::from(flag_byte));
                let tag_text = self.read_character_string()?;
                self.push_text_field("tag", &tag_text);
                if self.data_length < tag_text.len() + 2 {
                    return None;
                }
                let value_length = self.data_length - tag_text.len() - 2;
                let value_text = self.read_byte_run(value_length)?;
                self.push_text_field("value", &value_text);
            }
            DNS_TYPE_TXT => {
                self.push_text_field("type", b"TXT");
                let data_bytes =
                    &self.answer_bytes[self.cursor_offset..self.cursor_offset + self.data_length];
                let mut joined_text = Vec::new();
                let mut chunk_items = Vec::new();
                let mut chunk_offset = 0;
                while chunk_offset < self.data_length {
                    let mut chunk_length = usize::from(data_bytes[chunk_offset]);
                    if chunk_offset + chunk_length >= self.data_length {
                        // An invalid chunk length: truncated.
                        chunk_length = self.data_length - (chunk_offset + 1);
                    }
                    if chunk_length != 0 {
                        let chunk_bytes =
                            &data_bytes[chunk_offset + 1..chunk_offset + 1 + chunk_length];
                        joined_text.extend_from_slice(chunk_bytes);
                        chunk_items.push(chunk_bytes.to_vec());
                    }
                    chunk_offset += chunk_length + 1;
                }
                self.cursor_offset += self.data_length;
                self.push_text_field("txt", &joined_text);
                self.record_fields
                    .push(("entries", RecordField::TextList(chunk_items)));
            }
            DNS_TYPE_SOA => {
                self.push_text_field("type", b"SOA");
                let primary_name = self.read_name_field()?;
                self.push_text_field("mname", &primary_name);
                let mailbox_name = self.read_name_field()?;
                self.push_text_field("rname", &mailbox_name);
                self.check_room(5 * 4)?;
                for field_name in ["serial", "refresh", "retry", "expire", "minimum-ttl"] {
                    let field_number = read_long_number(self.answer_bytes, self.cursor_offset);
                    self.cursor_offset += 4;
                    self.push_number_field(field_name, field_number);
                }
            }
            DNS_TYPE_AAAA => {
                self.check_room(8 * 2)?;
                let mut address_writer = AddressTextWriter::new();
                for _ in 0..8 {
                    let address_short = self.read_short_field() as u16;
                    address_writer.write_address_short(address_short);
                }
                address_writer.finish_address_text();
                self.push_text_field("type", b"AAAA");
                let address_text = address_writer.read_address_text();
                self.push_text_field("ipv6", &address_text);
            }
            DNS_TYPE_A6 => self.read_a6_data()?,
            DNS_TYPE_SRV => {
                self.check_room(3 * 2)?;
                self.push_text_field("type", b"SRV");
                for field_name in ["pri", "weight", "port"] {
                    let field_number = self.read_short_field();
                    self.push_number_field(field_name, field_number);
                }
                let target_name = self.read_name_field()?;
                self.push_text_field("target", &target_name);
            }
            DNS_TYPE_NAPTR => {
                self.check_room(2 * 2)?;
                self.push_text_field("type", b"NAPTR");
                for field_name in ["order", "pref"] {
                    let field_number = self.read_short_field();
                    self.push_number_field(field_name, field_number);
                }
                for field_name in ["flags", "services", "regex"] {
                    let field_text = self.read_character_string()?;
                    self.push_text_field(field_name, &field_text);
                }
                let replacement_name = self.read_name_field()?;
                self.push_text_field("replacement", &replacement_name);
            }
            _ => {
                self.cursor_offset += self.data_length;
                return Some(false);
            }
        }
        Some(true)
    }

    /// php-src's `DNS_T_A6` case, with its quirks: the partial short of a
    /// mask length of 9 to 15 (mod 16) is read without a bounds check and
    /// written without moving the output pointer.
    fn read_a6_data(&mut self) -> Option<()> {
        let data_start = self.cursor_offset;
        self.push_text_field("type", b"A6");
        self.check_room(1)?;
        let mask_length = usize::from(self.read_byte_field());
        self.push_number_field("masklen", mask_length as i64);
        let mut address_writer = AddressTextWriter::new();
        if mask_length > 15 {
            address_writer.start_address_break();
        }
        if mask_length % 16 > 8 {
            let partial_byte = read_answer_byte(self.answer_bytes, self.cursor_offset);
            address_writer.write_partial_short(partial_byte);
            self.cursor_offset += 1;
        }
        for _ in (mask_length + 8) / 16..8 {
            self.check_room(2)?;
            let address_short = self.read_short_field() as u16;
            address_writer.write_address_short(address_short);
        }
        address_writer.finish_address_text();
        let address_text = address_writer.read_address_text();
        self.push_text_field("ipv6", &address_text);
        if self.cursor_offset < data_start + self.data_length {
            let chain_name = self.read_name_field()?;
            self.push_text_field("chain", &chain_name);
        }
        Some(())
    }

    /// `CHECKCP(n)`.
    fn check_room(&self, byte_count: usize) -> Option<()> {
        (self.cursor_offset + byte_count <= self.end_offset).then_some(())
    }

    fn read_byte_field(&mut self) -> u8 {
        let field_byte = read_answer_byte(self.answer_bytes, self.cursor_offset);
        self.cursor_offset += 1;
        field_byte
    }

    fn read_short_field(&mut self) -> i64 {
        let field_number = read_short_number(self.answer_bytes, self.cursor_offset);
        self.cursor_offset += 2;
        i64::from(field_number)
    }

    /// `byte_count` bytes after a `CHECKCP`.
    fn read_byte_run(&mut self, byte_count: usize) -> Option<Vec<u8>> {
        self.check_room(byte_count)?;
        let byte_run =
            self.answer_bytes[self.cursor_offset..self.cursor_offset + byte_count].to_vec();
        self.cursor_offset += byte_count;
        Some(byte_run)
    }

    /// A length byte and that many bytes, each checked.
    fn read_character_string(&mut self) -> Option<Vec<u8>> {
        self.check_room(1)?;
        let string_length = usize::from(self.read_byte_field());
        self.read_byte_run(string_length)
    }

    /// A name, expanded as php-src expands it into its `name` buffer.
    fn read_name_field(&mut self) -> Option<Vec<u8>> {
        let (name_length, name_text) = expand_domain_name(
            self.answer_bytes,
            self.end_offset,
            self.cursor_offset,
            NAME_BUFFER_SIZE - 2,
        )?;
        self.cursor_offset += name_length;
        Some(name_text)
    }

    fn push_text_field(&mut self, field_name: &'static str, field_text: &[u8]) {
        self.record_fields
            .push((field_name, RecordField::TextValue(field_text.to_vec())));
    }

    fn push_number_field(&mut self, field_name: &'static str, field_number: i64) {
        self.record_fields
            .push((field_name, RecordField::NumberValue(field_number)));
    }
}

/// php-src's IPv6 text for AAAA and A6 records, written into its `name`
/// buffer with a moving pointer `tp`: a run of zero shorts becomes `::`
/// (only the first run), the others print as `%x`. The buffer is kept
/// whole so that the A6 case's write without moving `tp` gives what
/// php-src gives.
struct AddressTextWriter {
    text_buffer: Vec<u8>,
    write_offset: usize,
    has_address_break: bool,
    is_in_address_break: bool,
}

impl AddressTextWriter {
    fn new() -> Self {
        AddressTextWriter {
            text_buffer: vec![0; NAME_BUFFER_SIZE],
            write_offset: 0,
            has_address_break: false,
            is_in_address_break: false,
        }
    }

    /// The `n > 15` start of an A6 address: a zero prefix.
    fn start_address_break(&mut self) {
        self.has_address_break = true;
        self.is_in_address_break = true;
        self.push_text_byte(b':');
    }

    fn write_address_short(&mut self, address_short: u16) {
        if address_short != 0 {
            if self.write_offset > 0 {
                self.is_in_address_break = false;
                self.push_text_byte(b':');
            }
            let hex_length = self.print_hex_number(u32::from(address_short));
            self.write_offset += hex_length;
        } else {
            self.write_zero_short();
        }
    }

    /// The A6 partial short: printed at `tp`, which doesn't move.
    fn write_partial_short(&mut self, partial_byte: u8) {
        if partial_byte != 0 {
            if self.write_offset > 0 {
                self.is_in_address_break = false;
                self.push_text_byte(b':');
            }
            self.print_hex_number(u32::from(partial_byte));
        } else {
            self.write_zero_short();
        }
    }

    fn finish_address_text(&mut self) {
        if self.has_address_break && self.is_in_address_break {
            self.push_text_byte(b':');
        }
        self.store_text_byte(0);
    }

    /// The buffer as the C string it holds.
    fn read_address_text(&self) -> Vec<u8> {
        let text_length = self
            .text_buffer
            .iter()
            .position(|text_byte| *text_byte == 0)
            .unwrap_or(self.text_buffer.len());
        self.text_buffer[..text_length].to_vec()
    }

    fn write_zero_short(&mut self) {
        if !self.has_address_break {
            self.has_address_break = true;
            self.is_in_address_break = true;
            self.push_text_byte(b':');
        } else if !self.is_in_address_break {
            self.push_text_byte(b':');
            self.push_text_byte(b'0');
        }
    }

    /// `snprintf(tp, ..., "%x", number)`: writes the digits and a NUL at
    /// `tp` and returns the digits' count, without moving `tp`.
    fn print_hex_number(&mut self, hex_number: u32) -> usize {
        let hex_text = format!("{hex_number:x}");
        for (digit_index, digit_byte) in hex_text.bytes().enumerate() {
            self.store_byte_at(self.write_offset + digit_index, digit_byte);
        }
        self.store_byte_at(self.write_offset + hex_text.len(), 0);
        hex_text.len()
    }

    fn push_text_byte(&mut self, text_byte: u8) {
        self.store_text_byte(text_byte);
        self.write_offset += 1;
    }

    fn store_text_byte(&mut self, text_byte: u8) {
        self.store_byte_at(self.write_offset, text_byte);
    }

    fn store_byte_at(&mut self, byte_offset: usize, text_byte: u8) {
        if let Some(buffer_byte) = self.text_buffer.get_mut(byte_offset) {
            *buffer_byte = text_byte;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The question's name, `test.example`, at offset 12; `0xc00c`
    /// points at it.
    const QUESTION_NAME: &[u8] = b"\x04test\x07example\x00";
    const QUESTION_POINTER: &[u8] = b"\xc0\x0c";

    /// An answer with one question and the given records; returns it
    /// and the first record's offset.
    fn build_answer_bytes(record_bytes: &[u8]) -> (Vec<u8>, usize) {
        let mut answer_bytes = vec![0, 0, 0x81, 0x80, 0, 1, 0, 1, 0, 0, 0, 0];
        answer_bytes.extend_from_slice(QUESTION_NAME);
        answer_bytes.extend_from_slice(&[0, 1, 0, 1]);
        let record_offset = answer_bytes.len();
        answer_bytes.extend_from_slice(record_bytes);
        (answer_bytes, record_offset)
    }

    /// A record owned by the question's name.
    fn build_record_bytes(record_type: u16, data_bytes: &[u8]) -> Vec<u8> {
        build_owned_record_bytes(QUESTION_POINTER, record_type, data_bytes, data_bytes.len())
    }

    fn build_owned_record_bytes(
        owner_name: &[u8],
        record_type: u16,
        data_bytes: &[u8],
        data_length: usize,
    ) -> Vec<u8> {
        let mut record_bytes = owner_name.to_vec();
        record_bytes.extend_from_slice(&record_type.to_be_bytes());
        record_bytes.extend_from_slice(&1u16.to_be_bytes());
        record_bytes.extend_from_slice(&3600u32.to_be_bytes());
        record_bytes.extend_from_slice(&(data_length as u16).to_be_bytes());
        record_bytes.extend_from_slice(data_bytes);
        record_bytes
    }

    /// Parses the first record as `dns_get_record()` with `DNS_ANY` does.
    fn parse_first_record(record_bytes: &[u8]) -> (Vec<u8>, usize, RecordParse) {
        let (answer_bytes, record_offset) = build_answer_bytes(record_bytes);
        let record_parse = parse_resource_record(
            &answer_bytes,
            answer_bytes.len(),
            record_offset,
            DNS_TYPE_ANY,
            true,
            false,
        );
        (answer_bytes, record_offset, record_parse)
    }

    fn make_text_field(field_name: &'static str, field_text: &[u8]) -> (&'static str, RecordField) {
        (field_name, RecordField::TextValue(field_text.to_vec()))
    }

    fn make_number_field(
        field_name: &'static str,
        field_number: i64,
    ) -> (&'static str, RecordField) {
        (field_name, RecordField::NumberValue(field_number))
    }

    /// The fields every record starts with.
    fn make_common_fields() -> RecordFieldList {
        vec![
            make_text_field("host", b"test.example"),
            make_text_field("class", b"IN"),
            make_number_field("ttl", 3600),
        ]
    }

    fn make_expected_fields(extra_fields: RecordFieldList) -> Option<RecordFieldList> {
        let mut record_fields = make_common_fields();
        record_fields.extend(extra_fields);
        Some(record_fields)
    }

    /// The `ipv6` text of an AAAA record with these 16 bytes.
    fn format_aaaa_text(address_hex: &str) -> Vec<u8> {
        let address_bytes: Vec<u8> = (0..16)
            .map(|byte_index| {
                u8::from_str_radix(&address_hex[byte_index * 2..byte_index * 2 + 2], 16).unwrap()
            })
            .collect();
        let (_, _, record_parse) = parse_first_record(&build_record_bytes(28, &address_bytes));
        let record_fields = record_parse.record_fields.unwrap();
        match &record_fields[4] {
            ("ipv6", RecordField::TextValue(address_text)) => address_text.clone(),
            other_field => panic!("unexpected field {other_field:?}"),
        }
    }

    #[test]
    fn parses_a_record() {
        let record_bytes = build_record_bytes(1, &[192, 0, 2, 1]);
        let (answer_bytes, _, record_parse) = parse_first_record(&record_bytes);
        assert_eq!(record_parse.next_offset, Some(answer_bytes.len()));
        assert_eq!(
            record_parse.record_fields,
            make_expected_fields(vec![
                make_text_field("type", b"A"),
                make_text_field("ip", b"192.0.2.1"),
            ])
        );
    }

    #[test]
    fn reads_short_a_record_past_its_data_like_php_8_5_13() {
        // A two-byte A record reads four bytes and moves on by two.
        let mut record_bytes = build_record_bytes(1, &[1, 2]);
        record_bytes.extend(build_record_bytes(1, &[5, 6, 7, 8]));
        let (_, record_offset, record_parse) = parse_first_record(&record_bytes);
        assert_eq!(record_parse.next_offset, Some(record_offset + 14));
        assert_eq!(
            record_parse.record_fields,
            make_expected_fields(vec![
                make_text_field("type", b"A"),
                make_text_field("ip", b"1.2.192.12"),
            ])
        );
        // At the answer's end it stops, keeping the record so far.
        let (_, _, record_parse) = parse_first_record(&build_record_bytes(1, &[1, 2]));
        assert_eq!(record_parse.next_offset, None);
        assert_eq!(record_parse.record_fields, make_expected_fields(vec![]));
    }

    #[test]
    fn parses_name_records() {
        for (record_type, type_name) in [(2u16, &b"NS"[..]), (5, b"CNAME"), (12, b"PTR")] {
            let (_, _, record_parse) =
                parse_first_record(&build_record_bytes(record_type, b"\x02ns\x03net\x00"));
            assert_eq!(
                record_parse.record_fields,
                make_expected_fields(vec![
                    make_text_field("type", type_name),
                    make_text_field("target", b"ns.net"),
                ])
            );
        }
    }

    #[test]
    fn parses_mx_record_with_compressed_name() {
        let (answer_bytes, _, record_parse) =
            parse_first_record(&build_record_bytes(15, b"\x00\x14\x03mx2\xc0\x0c"));
        assert_eq!(record_parse.next_offset, Some(answer_bytes.len()));
        assert_eq!(
            record_parse.record_fields,
            make_expected_fields(vec![
                make_text_field("type", b"MX"),
                make_number_field("pri", 20),
                make_text_field("target", b"mx2.test.example"),
            ])
        );
    }

    #[test]
    fn parses_soa_record_with_unsigned_numbers() {
        let mut data_bytes = b"\x02ns\x00\x04host\x00".to_vec();
        for field_number in [4_000_000_000u32, 7200, 600, 1_209_600, u32::MAX] {
            data_bytes.extend_from_slice(&field_number.to_be_bytes());
        }
        let (_, _, record_parse) = parse_first_record(&build_record_bytes(6, &data_bytes));
        assert_eq!(
            record_parse.record_fields,
            make_expected_fields(vec![
                make_text_field("type", b"SOA"),
                make_text_field("mname", b"ns"),
                make_text_field("rname", b"host"),
                make_number_field("serial", 4_000_000_000),
                make_number_field("refresh", 7200),
                make_number_field("retry", 600),
                make_number_field("expire", 1_209_600),
                make_number_field("minimum-ttl", 4_294_967_295),
            ])
        );
    }

    #[test]
    fn parses_txt_record_chunks() {
        let (_, _, record_parse) =
            parse_first_record(&build_record_bytes(16, b"\x05hello\x00\x05world"));
        assert_eq!(
            record_parse.record_fields,
            make_expected_fields(vec![
                make_text_field("type", b"TXT"),
                make_text_field("txt", b"helloworld"),
                (
                    "entries",
                    RecordField::TextList(vec![b"hello".to_vec(), b"world".to_vec()])
                ),
            ])
        );
        // A chunk longer than the record is cut at the record's end.
        let (_, _, record_parse) =
            parse_first_record(&build_record_bytes(16, b"\x09abc\x00\x03de"));
        assert_eq!(
            record_parse.record_fields,
            make_expected_fields(vec![
                make_text_field("type", b"TXT"),
                make_text_field("txt", b"abc\x00\x03de"),
                (
                    "entries",
                    RecordField::TextList(vec![b"abc\x00\x03de".to_vec()])
                ),
            ])
        );
    }

    #[test]
    fn parses_hinfo_caa_srv_and_naptr_records() {
        let (_, _, record_parse) =
            parse_first_record(&build_record_bytes(13, b"\x05INTEL\x05LINUX"));
        assert_eq!(
            record_parse.record_fields,
            make_expected_fields(vec![
                make_text_field("type", b"HINFO"),
                make_text_field("cpu", b"INTEL"),
                make_text_field("os", b"LINUX"),
            ])
        );
        let (_, _, record_parse) =
            parse_first_record(&build_record_bytes(257, b"\x80\x05issueletsencrypt.org"));
        assert_eq!(
            record_parse.record_fields,
            make_expected_fields(vec![
                make_text_field("type", b"CAA"),
                make_number_field("flags", 128),
                make_text_field("tag", b"issue"),
                make_text_field("value", b"letsencrypt.org"),
            ])
        );
        let (_, _, record_parse) = parse_first_record(&build_record_bytes(
            33,
            b"\x00\x01\x00\x05\x13\xc4\x03sip\x03org\x00",
        ));
        assert_eq!(
            record_parse.record_fields,
            make_expected_fields(vec![
                make_text_field("type", b"SRV"),
                make_number_field("pri", 1),
                make_number_field("weight", 5),
                make_number_field("port", 5060),
                make_text_field("target", b"sip.org"),
            ])
        );
        let (_, _, record_parse) = parse_first_record(&build_record_bytes(
            35,
            b"\x00\x64\x00\x0a\x01U\x07E2U+sip\x03!x!\x00",
        ));
        assert_eq!(
            record_parse.record_fields,
            make_expected_fields(vec![
                make_text_field("type", b"NAPTR"),
                make_number_field("order", 100),
                make_number_field("pref", 10),
                make_text_field("flags", b"U"),
                make_text_field("services", b"E2U+sip"),
                make_text_field("regex", b"!x!"),
                make_text_field("replacement", b""),
            ])
        );
    }

    #[test]
    fn formats_aaaa_addresses_as_php_does() {
        assert_eq!(
            format_aaaa_text("20010db8000000000000000000000001"),
            b"2001:db8::1"
        );
        assert_eq!(format_aaaa_text("00000000000000000000000000000001"), b"::1");
        assert_eq!(format_aaaa_text("00010000000000000000000000000000"), b"1::");
        assert_eq!(format_aaaa_text("00000000000000000000000000000000"), b"::");
        // Only the first run of zeros is shortened.
        assert_eq!(
            format_aaaa_text("00010000000000020000000000000003"),
            b"1::2:0:0:0:3"
        );
        assert_eq!(
            format_aaaa_text("fe800000000000000202b3fffe1e8329"),
            b"fe80::202:b3ff:fe1e:8329"
        );
    }

    #[test]
    fn reads_short_aaaa_record_past_its_data() {
        let mut record_bytes = build_record_bytes(28, &[0x20, 0x01, 0, 0]);
        record_bytes.extend(build_record_bytes(1, &[5, 6, 7, 8]));
        record_bytes.extend(build_record_bytes(1, &[9, 9, 9, 9]));
        let (_, record_offset, record_parse) = parse_first_record(&record_bytes);
        assert_eq!(record_parse.next_offset, Some(record_offset + 12 + 16));
        assert_eq!(
            record_parse.record_fields,
            make_expected_fields(vec![
                make_text_field("type", b"AAAA"),
                make_text_field("ipv6", b"2001::c00c:1:1:0:e10:4"),
            ])
        );
    }

    #[test]
    fn parses_a6_records_with_php_quirks() {
        // The record's data, its address text and its chain name.
        type A6Case<'case_data> = (&'case_data [u8], &'case_data [u8], Option<&'case_data [u8]>);
        let a6_cases: &[A6Case] = &[
            (
                b"\x00\x20\x01\x0d\xb8\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x01",
                b"2001:db8::1",
                None,
            ),
            (
                b"\x40\x00\x00\x00\x00\x00\x00\x00\x01\x05chain\x00",
                b"::1",
                Some(b"chain"),
            ),
            // A mask of 12: the partial byte is printed without moving
            // the pointer, so later output overwrites it.
            (
                b"\x0c\xab\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x01",
                b"::1",
                None,
            ),
            (
                b"\x0c\x00\x00\x01\x00\x02\x00\x03\x00\x04\x00\x05\x00\x06\x00\x07",
                b"::1:2:3:4:5:6:7",
                None,
            ),
            (b"\x80\x04only\x05chain\x00", b"::", Some(b"only.chain")),
            (
                b"\x0a\x12\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\xff",
                b"::ff",
                None,
            ),
        ];
        for (data_bytes, address_text, chain_name) in a6_cases {
            let (answer_bytes, _, record_parse) =
                parse_first_record(&build_record_bytes(38, data_bytes));
            assert_eq!(record_parse.next_offset, Some(answer_bytes.len()));
            let mask_length = i64::from(data_bytes[0]);
            let mut extra_fields = vec![
                make_text_field("type", b"A6"),
                make_number_field("masklen", mask_length),
                make_text_field("ipv6", address_text),
            ];
            if let Some(chain_name) = chain_name {
                extra_fields.push(make_text_field("chain", chain_name));
            }
            assert_eq!(
                record_parse.record_fields,
                make_expected_fields(extra_fields)
            );
        }
    }

    #[test]
    fn reads_a6_partial_byte_past_the_answer_without_crashing() {
        // The partial byte is read unchecked: past the answer it is the
        // buffer's zero, and the shorts after it fail the bounds check.
        let (answer_bytes, record_offset) = build_answer_bytes(&build_record_bytes(38, b"\x0a"));
        let record_parse = parse_resource_record(
            &answer_bytes,
            answer_bytes.len(),
            record_offset,
            DNS_TYPE_ANY,
            true,
            false,
        );
        assert_eq!(record_parse.next_offset, None);
        assert_eq!(
            record_parse.record_fields,
            make_expected_fields(vec![
                make_text_field("type", b"A6"),
                make_number_field("masklen", 10),
            ])
        );
    }

    #[test]
    fn gives_raw_data_and_skips_other_types() {
        let record_bytes = build_record_bytes(99, b"\x04spf1");
        let (answer_bytes, record_offset) = build_answer_bytes(&record_bytes);
        let end_offset = answer_bytes.len();
        let raw_parse =
            parse_resource_record(&answer_bytes, end_offset, record_offset, 99, true, true);
        assert_eq!(raw_parse.next_offset, Some(end_offset));
        assert_eq!(
            raw_parse.record_fields,
            make_expected_fields(vec![
                make_number_field("type", 99),
                make_text_field("data", b"\x04spf1"),
            ])
        );
        // An unknown type is skipped without a record.
        let unknown_parse = parse_resource_record(
            &answer_bytes,
            end_offset,
            record_offset,
            DNS_TYPE_ANY,
            true,
            false,
        );
        assert_eq!(
            unknown_parse,
            RecordParse {
                next_offset: Some(end_offset),
                record_fields: None,
            }
        );
        // So is a record of another type, or one that isn't stored.
        for (type_to_fetch, should_store) in [(DNS_TYPE_A, true), (DNS_TYPE_ANY, false)] {
            let skip_parse = parse_resource_record(
                &answer_bytes,
                end_offset,
                record_offset,
                type_to_fetch,
                should_store,
                false,
            );
            assert_eq!(skip_parse.next_offset, Some(end_offset));
            assert_eq!(skip_parse.record_fields, None);
        }
    }

    #[test]
    fn stops_at_empty_and_truncated_records() {
        // No data: php-src stops without a record.
        let mut record_bytes = build_record_bytes(1, b"");
        record_bytes.extend(build_record_bytes(1, &[5, 6, 7, 8]));
        let (_, _, record_parse) = parse_first_record(&record_bytes);
        assert_eq!(
            record_parse,
            RecordParse {
                next_offset: None,
                record_fields: None,
            }
        );
        // A data length past the answer's end.
        let record_bytes = build_owned_record_bytes(QUESTION_POINTER, 16, b"\x05hello", 200);
        let (_, _, record_parse) = parse_first_record(&record_bytes);
        assert_eq!(record_parse.next_offset, None);
        assert_eq!(record_parse.record_fields, None);
        // A header cut short.
        for cut_length in 0..12 {
            let record_bytes = build_record_bytes(1, &[1, 2, 3, 4]);
            let (_, _, record_parse) = parse_first_record(&record_bytes[..cut_length]);
            assert_eq!(record_parse.next_offset, None);
            assert_eq!(record_parse.record_fields, None);
        }
    }

    #[test]
    fn keeps_partial_records_that_run_short_like_php_8_5_13() {
        let partial_cases: &[(u16, &[u8], RecordFieldList)] = &[
            (15, b"\x00", vec![]),
            (
                15,
                b"\x00\x01\xc3\xff",
                vec![make_text_field("type", b"MX"), make_number_field("pri", 1)],
            ),
            (5, b"\x41abc\x00", vec![make_text_field("type", b"CNAME")]),
            (13, b"\x05INT", vec![make_text_field("type", b"HINFO")]),
            (
                257,
                b"\x00\x09ab",
                vec![
                    make_text_field("type", b"CAA"),
                    make_number_field("flags", 0),
                ],
            ),
            (
                6,
                b"\x01a\x00\x01b\x00\x00\x00",
                vec![
                    make_text_field("type", b"SOA"),
                    make_text_field("mname", b"a"),
                    make_text_field("rname", b"b"),
                ],
            ),
            (33, b"\x00\x01\x00", vec![]),
            (
                35,
                b"\x00\x01\x00\x02\x05ab",
                vec![
                    make_text_field("type", b"NAPTR"),
                    make_number_field("order", 1),
                    make_number_field("pref", 2),
                ],
            ),
        ];
        for (record_type, data_bytes, extra_fields) in partial_cases {
            let (_, _, record_parse) =
                parse_first_record(&build_record_bytes(*record_type, data_bytes));
            assert_eq!(record_parse.next_offset, None, "type {record_type}");
            assert_eq!(
                record_parse.record_fields,
                make_expected_fields(extra_fields.clone()),
                "type {record_type}"
            );
        }
    }

    #[test]
    fn expands_names_with_escapes() {
        let record_bytes = build_record_bytes(
            5,
            b"\x03a.b\x0fc\"d;e\\f(g)h@i$j\x05\x00\x01 \x7f\xff\x03end\x00",
        );
        let (_, _, record_parse) = parse_first_record(&record_bytes);
        assert_eq!(
            record_parse.record_fields.unwrap()[4],
            make_text_field(
                "target",
                b"a\\.b.c\\\"d\\;e\\\\f\\(g\\)h\\@i\\$j.\\000\\001\\032\\127\\255.end"
            )
        );
        // The root is "".
        let (_, _, record_parse) = parse_first_record(&build_record_bytes(12, b"\x00"));
        assert_eq!(
            record_parse.record_fields.unwrap()[4],
            make_text_field("target", b"")
        );
    }

    #[test]
    fn limits_names_to_255_bytes() {
        let mut name_bytes = Vec::new();
        for (label_byte, label_length) in [(b'x', 63), (b'y', 63), (b'z', 63), (b'w', 61)] {
            name_bytes.push(label_length as u8);
            name_bytes.extend(std::iter::repeat_n(label_byte, label_length));
        }
        name_bytes.push(0);
        let mut answer_bytes = name_bytes.clone();
        answer_bytes.push(0);
        let (consumed_length, name_text) =
            expand_domain_name(&answer_bytes, answer_bytes.len(), 0, NAME_BUFFER_SIZE - 2).unwrap();
        assert_eq!(consumed_length, 255);
        assert_eq!(name_text.len(), 253);
        // One byte longer is refused.
        name_bytes[192] = 62;
        name_bytes.insert(193, b'w');
        let mut answer_bytes = name_bytes;
        answer_bytes.push(0);
        assert_eq!(
            expand_domain_name(&answer_bytes, answer_bytes.len(), 0, NAME_BUFFER_SIZE - 2),
            None
        );
    }

    #[test]
    fn refuses_hostile_names() {
        // A pointer to itself, a pointer loop, a pointer past the end, a
        // reserved label type, a label past the end, a lone pointer byte.
        let hostile_cases: &[&[u8]] = &[
            b"\xc0\x00",
            b"\xc0\x02\xc0\x00",
            b"\x01a\xc3\xff",
            b"\x41abc\x00",
            b"\x81abc\x00",
            b"\x05ab",
            b"\x01a\xc0",
            b"",
        ];
        for name_bytes in hostile_cases {
            assert_eq!(
                expand_domain_name(name_bytes, name_bytes.len(), 0, NAME_BUFFER_SIZE - 2),
                None,
                "{name_bytes:?}"
            );
        }
        // Labels that each point to the next, through the whole
        // message, are a loop too.
        let mut chain_bytes = Vec::new();
        for chain_index in 0..100u16 {
            chain_bytes.extend_from_slice(&(0xc000 | ((chain_index + 1) * 2)).to_be_bytes());
        }
        chain_bytes.extend_from_slice(b"\xc0\x00");
        assert_eq!(
            expand_domain_name(&chain_bytes, chain_bytes.len(), 0, NAME_BUFFER_SIZE - 2),
            None
        );
        // A name's text that doesn't fit the output.
        assert_eq!(expand_domain_name(b"\x03abc\x00", 5, 0, 3), None);
        assert_eq!(
            expand_domain_name(b"\x03abc\x00", 5, 0, 4),
            Some((5, b"abc".to_vec()))
        );
    }

    #[test]
    fn skips_names_as_dn_skipname_does() {
        assert_eq!(skip_domain_name(b"\x01a\x00", 0, 3), Some(3));
        assert_eq!(skip_domain_name(b"\x01a\xc0\x00", 0, 4), Some(4));
        assert_eq!(skip_domain_name(b"\xc0", 0, 1), None);
        assert_eq!(skip_domain_name(b"\x05ab", 0, 3), None);
        assert_eq!(skip_domain_name(b"\x41ab", 0, 3), None);
        assert_eq!(skip_domain_name(b"\x01a", 0, 2), None);
        assert_eq!(skip_domain_name(b"\x00", 5, 1), None);
    }

    #[test]
    fn never_panics_on_any_cut_or_corrupted_answer() {
        let mut record_bytes = Vec::new();
        for (record_type, data_bytes) in [
            (1u16, &b"\x01\x02\x03\x04"[..]),
            (15, b"\x00\x0a\x02mx\xc0\x0c"),
            (16, b"\x02hi\x03all"),
            (6, b"\x01a\x00\x01b\x00\x00\x00\x00\x01\x00\x00\x00\x02\x00\x00\x00\x03\x00\x00\x00\x04\x00\x00\x00\x05"),
            (28, &[0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]),
            (38, b"\x0c\xab\x00\x01\x00\x02\x00\x03\x00\x04\x00\x05\x00\x06\x00\x07\x01x\x00"),
            (13, b"\x01a\x01b"),
            (257, b"\x00\x03tagvalue"),
            (33, b"\x00\x01\x00\x02\x00\x03\x01s\x00"),
            (35, b"\x00\x01\x00\x02\x01a\x01b\x01c\x01r\x00"),
        ] {
            record_bytes.extend(build_record_bytes(record_type, data_bytes));
        }
        let (answer_bytes, record_offset) = build_answer_bytes(&record_bytes);
        for end_offset in 0..=answer_bytes.len() {
            for corrupt_offset in [None, Some(record_offset + 5), Some(answer_bytes.len() - 3)] {
                let mut corrupt_bytes = answer_bytes[..end_offset].to_vec();
                if let Some(corrupt_offset) = corrupt_offset
                    && corrupt_offset < corrupt_bytes.len()
                {
                    corrupt_bytes[corrupt_offset] ^= 0xff;
                }
                let mut cursor_offset = Some(record_offset);
                let mut record_count = 0;
                while let Some(current_offset) =
                    cursor_offset.filter(|current_offset| *current_offset < corrupt_bytes.len())
                {
                    for is_raw in [false, true] {
                        parse_resource_record(
                            &corrupt_bytes,
                            corrupt_bytes.len(),
                            current_offset,
                            DNS_TYPE_ANY,
                            true,
                            is_raw,
                        );
                    }
                    cursor_offset = parse_resource_record(
                        &corrupt_bytes,
                        corrupt_bytes.len(),
                        current_offset,
                        DNS_TYPE_ANY,
                        true,
                        false,
                    )
                    .next_offset;
                    record_count += 1;
                    assert!(record_count < 100);
                }
            }
        }
    }
}
