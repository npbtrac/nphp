//! php-src's exif parser (`exif.c`): `image_info_type` is [`ExifReader`],
//! and each `exif_*` function of the parse is a method of the same name
//! in words (`exif_process_IFD_TAG()` is `process_ifd_tag()`, ...).
//!
//! php-src keeps every section of the file it reads (`file_section_list`)
//! and works on pointers into them; here they are the buffers of
//! `buffer_items` and a pointer is a [`BytePointer`] (buffer and offset).
//! php-src's `exif_offset_info` is [`OffsetWindow`], with the same checks.
//! Every read of a buffer goes through a checked accessor that gives 0
//! past the end, so a corrupt file can't make it panic.

use nphp_ext_api::nphp_runtime::allocation_counter::{
    has_pending_limit_error, reserve_memory_room, reserve_required_room,
};
use nphp_ext_api::{DiagnosticLevel, NativeContext};
use nphp_ext_standard::image_size::{
    IMAGE_FILETYPE_HEIF, IMAGE_FILETYPE_JPEG, IMAGE_FILETYPE_TIFF_II, IMAGE_FILETYPE_TIFF_MM,
    IMAGE_FILETYPE_UNKNOWN,
};

use crate::tag_table::{
    GPS_TAG_ITEMS, IFD_TAG_ITEMS, IOP_TAG_ITEMS, VND_CANON_TAG_ITEMS, VND_CASIO_TAG_ITEMS,
    VND_DJI_TAG_ITEMS, VND_FUJI_TAG_ITEMS, VND_KYOCERA_TAG_ITEMS, VND_MINOLTA_TAG_ITEMS,
    VND_NIKON_990_TAG_ITEMS, VND_NIKON_TAG_ITEMS, VND_OLYMPUS_TAG_ITEMS, VND_PANASONIC_TAG_ITEMS,
    VND_PENTAX_TAG_ITEMS, VND_RICOH_TAG_ITEMS, VND_SAMSUNG_TAG_ITEMS, VND_SIGMA_TAG_ITEMS,
    VND_SONY_TAG_ITEMS,
};
use crate::{
    DECODE_JIS_INTEL_SETTING, DECODE_JIS_MOTOROLA_SETTING, DECODE_UNICODE_INTEL_SETTING,
    DECODE_UNICODE_MOTOROLA_SETTING, ENCODE_JIS_SETTING, ENCODE_UNICODE_SETTING, cut_at_nul,
    text_encoding,
};

/// A tag table: tag number and name.
pub(crate) type TagTable = &'static [(u16, &'static str)];

pub(crate) const SECTION_FILE: usize = 0;
pub(crate) const SECTION_COMPUTED: usize = 1;
pub(crate) const SECTION_ANY_TAG: usize = 2;
pub(crate) const SECTION_IFD0: usize = 3;
pub(crate) const SECTION_THUMBNAIL: usize = 4;
pub(crate) const SECTION_COMMENT: usize = 5;
pub(crate) const SECTION_APP0: usize = 6;
pub(crate) const SECTION_EXIF: usize = 7;
pub(crate) const SECTION_FPIX: usize = 8;
pub(crate) const SECTION_GPS: usize = 9;
pub(crate) const SECTION_INTEROP: usize = 10;
pub(crate) const SECTION_APP12: usize = 11;
pub(crate) const SECTION_WINXP: usize = 12;
pub(crate) const SECTION_MAKERNOTE: usize = 13;
pub(crate) const SECTION_COUNT: usize = 14;

pub(crate) const FOUND_COMPUTED: u32 = 1 << SECTION_COMPUTED;
pub(crate) const FOUND_FILE: u32 = 1 << SECTION_FILE;

pub(crate) const TAG_FMT_BYTE: u32 = 1;
pub(crate) const TAG_FMT_STRING: u32 = 2;
pub(crate) const TAG_FMT_USHORT: u32 = 3;
pub(crate) const TAG_FMT_ULONG: u32 = 4;
pub(crate) const TAG_FMT_URATIONAL: u32 = 5;
pub(crate) const TAG_FMT_SBYTE: u32 = 6;
pub(crate) const TAG_FMT_UNDEFINED: u32 = 7;
pub(crate) const TAG_FMT_SSHORT: u32 = 8;
pub(crate) const TAG_FMT_SLONG: u32 = 9;
pub(crate) const TAG_FMT_SRATIONAL: u32 = 10;
pub(crate) const TAG_FMT_SINGLE: u32 = 11;
pub(crate) const TAG_FMT_DOUBLE: u32 = 12;

/// `TAG_NONE` (-1) as the `WORD` php-src stores.
pub(crate) const TAG_NONE_WORD: u32 = 0xFFFF;

/// The name of a tag in a table (`exif_get_tagname()`).
pub(crate) fn find_tag_name(tag_number: u32, tag_table: TagTable) -> Option<&'static str> {
    tag_table
        .iter()
        .find(|(table_tag, _)| u32::from(*table_tag) == tag_number)
        .map(|(_, tag_name)| *tag_name)
}

/// A value of `image_info_value`, as the bytes of php-src's union (on a
/// little-endian machine): `u`, `i` and `f` in the low 32 bits, a
/// rational's numerator_value low and denominator_value high, `d` in all 64.
pub(crate) type ValueWord = u64;

/// What an entry holds (`image_info_value`).
#[derive(Debug, Clone)]
pub(crate) enum EntryValue {
    /// No value (a null pointer, or a number list of no items).
    NoValue,
    /// `s`: bytes, or text.
    ByteText(Vec<u8>),
    /// One number.
    NumberWord(ValueWord),
    /// `list`: several numbers.
    NumberList(Vec<ValueWord>),
}

/// One entry of a section (`image_info_data`).
#[derive(Debug, Clone)]
pub(crate) struct TagEntry {
    pub(crate) tag_number: u32,
    pub(crate) format_code: u32,
    pub(crate) value_length: u32,
    pub(crate) entry_name: Vec<u8>,
    pub(crate) entry_value: EntryValue,
}

/// The file as php-src's parser reads its stream: whole in memory, with
/// a position that seeks may put past the end.
pub(crate) struct FileStream {
    file_bytes: Vec<u8>,
    read_position: u64,
}

impl FileStream {
    pub(crate) fn create_stream(file_bytes: Vec<u8>) -> Self {
        FileStream {
            file_bytes,
            read_position: 0,
        }
    }

    /// `exif_read_from_stream_file_looped()`: reads up to the target's
    /// length, returns how many bytes it got.
    fn read_looped(&mut self, target_bytes: &mut [u8]) -> usize {
        let file_length = self.file_bytes.len() as u64;
        if self.read_position >= file_length {
            return 0;
        }
        let start_index = self.read_position as usize;
        let copy_count = target_bytes.len().min(self.file_bytes.len() - start_index);
        target_bytes[..copy_count]
            .copy_from_slice(&self.file_bytes[start_index..start_index + copy_count]);
        self.read_position += copy_count as u64;
        copy_count
    }

    /// `php_stream_getc()`.
    fn read_char(&mut self) -> Option<u8> {
        let next_byte = self.file_bytes.get(self.read_position as usize).copied();
        if next_byte.is_some() && self.read_position < self.file_bytes.len() as u64 {
            self.read_position += 1;
        }
        next_byte
    }

    /// `php_stream_seek(..., SEEK_SET)`.
    fn seek_to(&mut self, new_position: u64) {
        self.read_position = new_position;
    }

    /// `php_stream_tell()`.
    fn get_position(&self) -> u64 {
        self.read_position
    }
}

/// What php-src's `exif_read_from_impl()` knows about the file before it
/// scans it.
pub(crate) struct SourceDescription {
    pub(crate) file_stream: FileStream,
    pub(crate) file_name: Option<Vec<u8>>,
    pub(crate) file_date_time: i64,
    pub(crate) file_size: u64,
    /// A path that is not a plain file ("Not a file").
    pub(crate) is_refused: bool,
    /// Where a caller's stream was before (php-src's `old_pos`).
    pub(crate) stream_position: u64,
}

impl SourceDescription {
    pub(crate) fn create_refused() -> Self {
        SourceDescription {
            file_stream: FileStream::create_stream(Vec::new()),
            file_name: None,
            file_date_time: 0,
            file_size: 0,
            is_refused: true,
            stream_position: 0,
        }
    }
}

/// What `exif_thumbnail()` returns.
pub(crate) struct ThumbnailResult {
    pub(crate) thumbnail_bytes: Vec<u8>,
    pub(crate) thumbnail_width: u64,
    pub(crate) thumbnail_height: u64,
    pub(crate) thumbnail_type: i64,
}

/// A position in one of the parser's buffers (php-src's `char *`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BytePointer {
    buffer_index: usize,
    byte_offset: usize,
}

impl BytePointer {
    fn move_forward(self, byte_count: usize) -> BytePointer {
        BytePointer {
            buffer_index: self.buffer_index,
            byte_offset: self.byte_offset.saturating_add(byte_count),
        }
    }
}

/// php-src's `exif_offset_info`: the base offsets count from, and the
/// range of a buffer they may reach.
#[derive(Debug, Clone, Copy)]
struct OffsetWindow {
    buffer_index: usize,
    /// The base, from the buffer's start (it may be before it).
    base_offset: i128,
    valid_start: usize,
    valid_end: usize,
}

impl OffsetWindow {
    /// `exif_offset_info_init()`.
    fn create_window(
        buffer_index: usize,
        base_offset: i128,
        valid_start: usize,
        valid_length: usize,
    ) -> Self {
        OffsetWindow {
            buffer_index,
            base_offset,
            valid_start,
            valid_end: valid_start.saturating_add(valid_length),
        }
    }

    /// `exif_offset_info_try_get()`: the pointer at `offset` from the base
    /// when `length` bytes from it are in the range.
    fn try_get_pointer(&self, byte_offset: u64, byte_length: u64) -> Option<BytePointer> {
        let start_offset = self.base_offset + i128::from(byte_offset);
        let end_offset = start_offset + i128::from(byte_length);
        if start_offset < self.valid_start as i128 || end_offset > self.valid_end as i128 {
            return None;
        }
        Some(BytePointer {
            buffer_index: self.buffer_index,
            byte_offset: start_offset as usize,
        })
    }

    /// `exif_offset_info_contains()`.
    fn contains_range(&self, start_pointer: BytePointer, byte_length: u64) -> bool {
        if start_pointer.buffer_index != self.buffer_index {
            return false;
        }
        let end_offset = start_pointer.byte_offset as u128 + u128::from(byte_length);
        start_pointer.byte_offset >= self.valid_start && end_offset <= self.valid_end as u128
    }
}

/// How a maker note's IFD is read (`maker_note_type`).
struct MakerNote {
    /// `None` is php-src's `REQUIRES_CUSTOM_PARSING`.
    tag_table: Option<TagTable>,
    camera_make: &'static [u8],
    id_string: Option<&'static [u8]>,
    dir_offset: i32,
    byte_order: MakerByteOrder,
    is_maker_offset: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MakerByteOrder {
    ForceIntel,
    ForceMotorola,
    KeepCurrent,
}

const fn make_maker_note(
    tag_table: Option<TagTable>,
    camera_make: &'static [u8],
    id_string: Option<&'static [u8]>,
    dir_offset: i32,
    byte_order: MakerByteOrder,
    is_maker_offset: bool,
) -> MakerNote {
    MakerNote {
        tag_table,
        camera_make,
        id_string,
        dir_offset,
        byte_order,
        is_maker_offset,
    }
}

/// php-src's `maker_note_array`.
const MAKER_NOTE_ITEMS: &[MakerNote] = &[
    make_maker_note(
        Some(VND_CANON_TAG_ITEMS),
        b"Canon",
        None,
        0,
        MakerByteOrder::ForceIntel,
        false,
    ),
    make_maker_note(
        Some(VND_CASIO_TAG_ITEMS),
        b"CASIO",
        None,
        0,
        MakerByteOrder::ForceMotorola,
        false,
    ),
    make_maker_note(
        Some(VND_FUJI_TAG_ITEMS),
        b"FUJIFILM",
        Some(b"FUJIFILM\x0C\x00\x00\x00"),
        12,
        MakerByteOrder::ForceIntel,
        true,
    ),
    make_maker_note(
        Some(VND_NIKON_TAG_ITEMS),
        b"NIKON",
        Some(b"Nikon\x00\x01\x00"),
        8,
        MakerByteOrder::KeepCurrent,
        false,
    ),
    make_maker_note(
        Some(VND_NIKON_990_TAG_ITEMS),
        b"NIKON",
        None,
        0,
        MakerByteOrder::KeepCurrent,
        false,
    ),
    make_maker_note(
        Some(VND_OLYMPUS_TAG_ITEMS),
        b"OLYMPUS OPTICAL CO.,LTD",
        Some(b"OLYMP\x00\x01\x00"),
        8,
        MakerByteOrder::KeepCurrent,
        false,
    ),
    make_maker_note(
        Some(VND_SAMSUNG_TAG_ITEMS),
        b"SAMSUNG",
        None,
        0,
        MakerByteOrder::KeepCurrent,
        false,
    ),
    make_maker_note(
        Some(VND_PANASONIC_TAG_ITEMS),
        b"Panasonic",
        Some(b"Panasonic\x00\x00\x00"),
        12,
        MakerByteOrder::KeepCurrent,
        false,
    ),
    make_maker_note(
        None,
        b"DJI",
        Some(b"[ae_dbg_info:"),
        13,
        MakerByteOrder::ForceMotorola,
        false,
    ),
    make_maker_note(
        Some(VND_DJI_TAG_ITEMS),
        b"DJI",
        None,
        0,
        MakerByteOrder::KeepCurrent,
        false,
    ),
    make_maker_note(
        Some(VND_SONY_TAG_ITEMS),
        b"SONY",
        Some(b"SONY DSC \x00\x00\x00"),
        12,
        MakerByteOrder::KeepCurrent,
        false,
    ),
    make_maker_note(
        Some(VND_SONY_TAG_ITEMS),
        b"SONY",
        None,
        0,
        MakerByteOrder::KeepCurrent,
        false,
    ),
    make_maker_note(
        Some(VND_PENTAX_TAG_ITEMS),
        b"PENTAX",
        Some(b"AOC\x00"),
        6,
        MakerByteOrder::KeepCurrent,
        false,
    ),
    make_maker_note(
        Some(VND_MINOLTA_TAG_ITEMS),
        b"Minolta, KONICA MINOLTA",
        None,
        0,
        MakerByteOrder::KeepCurrent,
        false,
    ),
    make_maker_note(
        Some(VND_SIGMA_TAG_ITEMS),
        b"SIGMA, FOVEON",
        Some(b"SIGMA\x00\x00\x00"),
        10,
        MakerByteOrder::KeepCurrent,
        false,
    ),
    make_maker_note(
        Some(VND_SIGMA_TAG_ITEMS),
        b"SIGMA, FOVEON",
        Some(b"FOVEON\x00\x00\x00"),
        10,
        MakerByteOrder::KeepCurrent,
        false,
    ),
    make_maker_note(
        Some(VND_KYOCERA_TAG_ITEMS),
        b"KYOCERA, CONTAX",
        Some(b"KYOCERA            \x00\x00\x00"),
        22,
        MakerByteOrder::KeepCurrent,
        true,
    ),
    make_maker_note(
        Some(VND_RICOH_TAG_ITEMS),
        b"RICOH",
        Some(b"Ricoh"),
        5,
        MakerByteOrder::ForceMotorola,
        false,
    ),
    make_maker_note(
        Some(VND_RICOH_TAG_ITEMS),
        b"RICOH",
        Some(b"RICOH"),
        5,
        MakerByteOrder::ForceMotorola,
        false,
    ),
    make_maker_note(
        Some(VND_OLYMPUS_TAG_ITEMS),
        b"AGFA",
        Some(b"AGFA \x00\x01"),
        8,
        MakerByteOrder::KeepCurrent,
        false,
    ),
    make_maker_note(
        Some(VND_OLYMPUS_TAG_ITEMS),
        b"EPSON",
        Some(b"EPSON\x00\x01\x00"),
        8,
        MakerByteOrder::KeepCurrent,
        false,
    ),
];

/// php-src's `php_tiff_bytes_per_format` (with `TAG_FMT_IFD`).
const BYTES_PER_FORMAT: [u64; 14] = [0, 1, 1, 2, 4, 8, 1, 1, 2, 4, 8, 4, 8, 1];
const NUM_FORMATS: u32 = 13;
const TAG_FMT_IFD: u32 = 13;

const MAX_IFD_NESTING_LEVEL: i32 = 10;
const MAX_IFD_TAGS: i32 = 1000;
const EXIF_MAX_ERRORS: i32 = 10;

const EXIF_ERROR_FILEEOF: &str = "Unexpected end of file reached";
const EXIF_ERROR_CORRUPT: &str = "File structure corrupted";
const EXIF_ERROR_THUMBEOF: &str = "Thumbnail goes IFD boundary or end of file reached";

const TAG_COMPUTED_VALUE_WORD: u32 = 0xFFFE;
const TAG_SUB_IFD: u32 = 0x014A;
const TAG_IMAGEWIDTH: u32 = 0x0100;
const TAG_IMAGEHEIGHT: u32 = 0x0101;
const TAG_PHOTOMETRIC_INTERPRETATION: u32 = 0x0106;
const TAG_MAKE: u32 = 0x010F;
const TAG_MODEL: u32 = 0x0110;
const TAG_STRIP_OFFSETS: u32 = 0x0111;
const TAG_STRIP_BYTE_COUNTS: u32 = 0x0117;
const TAG_JPEG_INTERCHANGE_FORMAT: u32 = 0x0201;
const TAG_JPEG_INTERCHANGE_FORMAT_LEN: u32 = 0x0202;
const TAG_COPYRIGHT: u32 = 0x8298;
const TAG_EXPOSURETIME: u32 = 0x829A;
const TAG_FNUMBER: u32 = 0x829D;
const TAG_EXIF_IFD_POINTER: u32 = 0x8769;
const TAG_GPS_IFD_POINTER: u32 = 0x8825;
const TAG_SHUTTERSPEED: u32 = 0x9201;
const TAG_APERTURE: u32 = 0x9202;
const TAG_MAX_APERTURE: u32 = 0x9205;
const TAG_SUBJECT_DISTANCE: u32 = 0x9206;
const TAG_MAKER_NOTE: u32 = 0x927C;
const TAG_USERCOMMENT: u32 = 0x9286;
const TAG_XP_TITLE: u32 = 0x9C9B;
const TAG_XP_SUBJECT: u32 = 0x9C9F;
const TAG_COMP_IMAGE_WIDTH: u32 = 0xA002;
const TAG_COMP_IMAGE_HEIGHT: u32 = 0xA003;
const TAG_INTEROP_IFD_POINTER: u32 = 0xA005;
const TAG_FOCALPLANE_X_RES: u32 = 0xA20E;
const TAG_FOCALPLANE_RESOLUTION_UNIT: u32 = 0xA210;

const M_SOF0: i32 = 0xC0;
const M_SOF15: i32 = 0xCF;
const M_DHT: i32 = 0xC4;
const M_JPG_MARKER: i32 = 0xC8;
const M_DAC: i32 = 0xCC;
const M_EOI: i32 = 0xD9;
const M_SOS: i32 = 0xDA;
const M_EXIF: i32 = 0xE1;
const M_APP12: i32 = 0xEC;
const M_COM: i32 = 0xFE;
const M_PSEUDO: i32 = 0x123;

const FOUND_ANY_TAG: u32 = 1 << SECTION_ANY_TAG;
const FOUND_IFD0: u32 = 1 << SECTION_IFD0;
const FOUND_THUMBNAIL: u32 = 1 << SECTION_THUMBNAIL;
const FOUND_EXIF: u32 = 1 << SECTION_EXIF;
const FOUND_GPS: u32 = 1 << SECTION_GPS;
const FOUND_INTEROP: u32 = 1 << SECTION_INTEROP;
const FOUND_WINXP: u32 = 1 << SECTION_WINXP;
const FOUND_MAKERNOTE: u32 = 1 << SECTION_MAKERNOTE;

/// `exif_get_sectionname()`.
pub(crate) fn find_section_name(section_index: usize) -> &'static str {
    match section_index {
        SECTION_FILE => "FILE",
        SECTION_COMPUTED => "COMPUTED",
        SECTION_ANY_TAG => "ANY_TAG",
        SECTION_IFD0 => "IFD0",
        SECTION_THUMBNAIL => "THUMBNAIL",
        SECTION_COMMENT => "COMMENT",
        SECTION_APP0 => "APP0",
        SECTION_EXIF => "EXIF",
        SECTION_FPIX => "FPIX",
        SECTION_GPS => "GPS",
        SECTION_INTEROP => "INTEROP",
        SECTION_APP12 => "APP12",
        SECTION_WINXP => "WINXP",
        SECTION_MAKERNOTE => "MAKERNOTE",
        _ => "",
    }
}

/// `exif_get_tag_table()`.
fn find_section_table(section_index: usize) -> TagTable {
    match section_index {
        SECTION_GPS => GPS_TAG_ITEMS,
        SECTION_INTEROP => IOP_TAG_ITEMS,
        _ => IFD_TAG_ITEMS,
    }
}

/// `exif_get_tagname_debug()`.
fn find_debug_tag_name(tag_number: u32, tag_table: TagTable) -> &'static str {
    find_tag_name(tag_number, tag_table).unwrap_or("UndefinedTag")
}

/// `exif_get_tagname_key()`.
fn find_key_tag_name(tag_number: u32, tag_table: TagTable) -> Vec<u8> {
    match find_tag_name(tag_number, tag_table) {
        Some(tag_name) => tag_name.as_bytes().to_vec(),
        None => format!("UndefinedTag:0x{tag_number:04X}").into_bytes(),
    }
}

/// `%X` of a `size_t` or `int` argument, as `printf()` reads it: the low
/// 32 bits.
fn format_hex(printed_value: i128, minimum_width: usize) -> String {
    format!("{:0minimum_width$X}", printed_value as u32)
}

/// `%d` of a `size_t` or `long` argument: the low 32 bits as an `int`.
fn format_int(printed_value: i128) -> i32 {
    printed_value as u32 as i32
}

/// `php_ifd_get16u()` of the bytes at the start of a slice (0 for bytes
/// past its end).
fn read_slice_u16(source_bytes: &[u8], is_motorola: bool) -> u32 {
    let first_byte = u32::from(source_bytes.first().copied().unwrap_or(0));
    let second_byte = u32::from(source_bytes.get(1).copied().unwrap_or(0));
    if is_motorola {
        (first_byte << 8) | second_byte
    } else {
        (second_byte << 8) | first_byte
    }
}

/// `php_ifd_get32u()` of the bytes at the start of a slice.
fn read_slice_u32(source_bytes: &[u8], is_motorola: bool) -> u32 {
    let mut word_bytes = [0u8; 4];
    for (byte_index, word_byte) in word_bytes.iter_mut().enumerate() {
        *word_byte = source_bytes.get(byte_index).copied().unwrap_or(0);
    }
    if is_motorola {
        u32::from_be_bytes(word_bytes)
    } else {
        u32::from_le_bytes(word_bytes)
    }
}

/// `php_ifd_get64u()` of the bytes at the start of a slice.
fn read_slice_u64(source_bytes: &[u8], is_motorola: bool) -> u64 {
    let mut word_bytes = [0u8; 8];
    for (byte_index, word_byte) in word_bytes.iter_mut().enumerate() {
        *word_byte = source_bytes.get(byte_index).copied().unwrap_or(0);
    }
    if is_motorola {
        u64::from_be_bytes(word_bytes)
    } else {
        u64::from_le_bytes(word_bytes)
    }
}

/// The bytes of a slice from `start_index`, empty past its end.
fn get_slice_tail(source_bytes: &[u8], start_index: u64) -> &[u8] {
    source_bytes
        .get(usize::try_from(start_index).unwrap_or(usize::MAX)..)
        .unwrap_or(&[])
}

/// `exif_convert_any_format()` of the bytes of a value.
fn convert_any_format(value_bytes: &[u8], format_code: u32, is_motorola: bool) -> f64 {
    match format_code {
        TAG_FMT_SBYTE => f64::from(value_bytes.first().copied().unwrap_or(0) as i8),
        TAG_FMT_BYTE => f64::from(value_bytes.first().copied().unwrap_or(0)),
        TAG_FMT_USHORT => f64::from(read_slice_u16(value_bytes, is_motorola)),
        TAG_FMT_ULONG => f64::from(read_slice_u32(value_bytes, is_motorola)),
        TAG_FMT_URATIONAL => {
            let denominator_value = read_slice_u32(get_slice_tail(value_bytes, 4), is_motorola);
            if denominator_value == 0 {
                0.0
            } else {
                f64::from(read_slice_u32(value_bytes, is_motorola)) / f64::from(denominator_value)
            }
        }
        TAG_FMT_SRATIONAL => {
            let denominator_value =
                read_slice_u32(get_slice_tail(value_bytes, 4), is_motorola) as i32;
            if denominator_value == 0 {
                0.0
            } else {
                // php_ifd_get32s() returns `unsigned`.
                f64::from(read_slice_u32(value_bytes, is_motorola)) / f64::from(denominator_value)
            }
        }
        TAG_FMT_SSHORT => f64::from(read_slice_u16(value_bytes, is_motorola) as u16 as i16),
        TAG_FMT_SLONG => f64::from(read_slice_u32(value_bytes, is_motorola)),
        TAG_FMT_SINGLE => f64::from(f32::from_bits(read_slice_u32(value_bytes, false))),
        TAG_FMT_DOUBLE => f64::from_bits(read_slice_u64(value_bytes, false)),
        _ => 0.0,
    }
}

/// `exif_rewrite_tag_format_to_unsigned()`.
fn rewrite_unsigned_format(format_code: u32) -> u32 {
    match format_code {
        TAG_FMT_SBYTE => TAG_FMT_BYTE,
        TAG_FMT_SRATIONAL => TAG_FMT_URATIONAL,
        TAG_FMT_SSHORT => TAG_FMT_USHORT,
        TAG_FMT_SLONG => TAG_FMT_ULONG,
        _ => format_code,
    }
}

/// `float_to_size_t()` and `double_to_size_t()`.
fn saturate_float_size(float_value: f64, size_limit: f64) -> u64 {
    if float_value < 0.0 || float_value.is_nan() {
        0
    } else if float_value > size_limit {
        u64::MAX
    } else if float_value >= 18_446_744_073_709_551_616.0 {
        // `(size_t)` of 2^64 (the limit itself) wraps to 0 on x86-64.
        0
    } else {
        float_value as u64
    }
}

/// C's `(int)` of a float on x86-64: out of range or NaN gives `INT_MIN`.
fn convert_float_int(float_value: f64) -> i32 {
    if (-2_147_483_648.0..2_147_483_648.0).contains(&float_value) {
        float_value as i32
    } else {
        i32::MIN
    }
}

/// `exif_convert_any_to_int()` (a `size_t`).
fn convert_any_to_int(value_bytes: &[u8], format_code: u32, is_motorola: bool) -> u64 {
    match format_code {
        TAG_FMT_SBYTE => i64::from(value_bytes.first().copied().unwrap_or(0) as i8) as u64,
        TAG_FMT_BYTE => u64::from(value_bytes.first().copied().unwrap_or(0)),
        TAG_FMT_USHORT | TAG_FMT_SSHORT => u64::from(read_slice_u16(value_bytes, is_motorola)),
        TAG_FMT_ULONG | TAG_FMT_SLONG => u64::from(read_slice_u32(value_bytes, is_motorola)),
        TAG_FMT_URATIONAL => {
            let denominator_value = read_slice_u32(get_slice_tail(value_bytes, 4), is_motorola);
            read_slice_u32(value_bytes, is_motorola)
                .checked_div(denominator_value)
                .map_or(0, u64::from)
        }
        TAG_FMT_SRATIONAL => {
            let numerator_value = read_slice_u32(value_bytes, is_motorola) as i32;
            let denominator_value =
                read_slice_u32(get_slice_tail(value_bytes, 4), is_motorola) as i32;
            if denominator_value == 0 {
                0
            } else if numerator_value == i32::MIN && denominator_value == -1 {
                i32::MAX as u64
            } else {
                i64::from(numerator_value / denominator_value) as u64
            }
        }
        TAG_FMT_SINGLE => saturate_float_size(
            f64::from(f32::from_bits(read_slice_u32(value_bytes, false))),
            // (float) SIZE_MAX rounds up to 2^64.
            18_446_744_073_709_551_616.0,
        ),
        TAG_FMT_DOUBLE => saturate_float_size(
            f64::from_bits(read_slice_u64(value_bytes, false)),
            18_446_744_073_709_551_616.0,
        ),
        _ => 0,
    }
}

/// C's `strncmp(left, right, compare_count) == 0`.
fn compare_c_prefix(left_bytes: &[u8], right_bytes: &[u8], compare_count: usize) -> bool {
    for byte_index in 0..compare_count {
        let left_byte = left_bytes.get(byte_index).copied().unwrap_or(0);
        let right_byte = right_bytes.get(byte_index).copied().unwrap_or(0);
        if left_byte != right_byte {
            return false;
        }
        if left_byte == 0 {
            return true;
        }
    }
    true
}

/// The thumbnail fields of php-src's `thumbnail_data`.
#[derive(Default)]
struct ThumbnailState {
    file_type: i64,
    thumbnail_width: u64,
    thumbnail_height: u64,
    thumbnail_size: u64,
    thumbnail_offset: u64,
    thumbnail_bytes: Option<Vec<u8>>,
}

/// An XP field (`xp_field_type`): its tag and converted value.
struct XpField {
    tag_number: u32,
    field_value: Option<Vec<u8>>,
}

/// php-src's `image_info_type`, with the function that runs the parse.
pub(crate) struct ExifReader<'context> {
    native_context: &'context mut dyn NativeContext,
    file_stream: FileStream,
    file_name: Option<Vec<u8>>,
    file_date_time: i64,
    file_size: u64,
    file_type: i64,
    image_height: i32,
    image_width: i32,
    is_color: i32,
    camera_make: Option<Vec<u8>>,
    camera_model: Option<Vec<u8>>,
    aperture_number: f32,
    exposure_time: f32,
    focalplane_units: f64,
    ccd_width: f32,
    focalplane_resolution: f64,
    exif_image_width: u64,
    focal_length: f32,
    subject_distance: f32,
    /// php-src's `motorola_intel`: 1 Motorola, 0 Intel, -1 unknown.
    motorola_intel: i32,
    user_comment: Option<Vec<u8>>,
    comment_encoding: Option<Vec<u8>>,
    encode_unicode: Vec<u8>,
    decode_unicode_motorola: Vec<u8>,
    decode_unicode_intel: Vec<u8>,
    encode_jis: Vec<u8>,
    decode_jis_motorola: Vec<u8>,
    decode_jis_intel: Vec<u8>,
    copyright_text: Option<Vec<u8>>,
    copyright_photographer: Option<Vec<u8>>,
    copyright_editor: Option<Vec<u8>>,
    xp_field_items: Vec<XpField>,
    thumbnail_state: ThumbnailState,
    sections_found: u32,
    section_lists: [Vec<TagEntry>; SECTION_COUNT],
    read_thumbnail: bool,
    nesting_level: i32,
    ifd_count: i32,
    error_count: i32,
    /// The sections php-src keeps (`file_section_list`) and the value
    /// buffers it reads from the file while a tag is processed.
    buffer_items: Vec<Vec<u8>>,
    function_name: String,
}

impl<'context> ExifReader<'context> {
    pub(crate) fn create_reader(
        native_context: &'context mut dyn NativeContext,
        file_source: SourceDescription,
        read_thumbnail: bool,
    ) -> Self {
        let read_setting = |setting_name: &str| {
            native_context
                .read_ini_value(setting_name)
                .map(|setting_value| cut_at_nul(setting_value.get_byte_slice()).to_vec())
                .unwrap_or_default()
        };
        let encode_unicode = read_setting(ENCODE_UNICODE_SETTING);
        let decode_unicode_motorola = read_setting(DECODE_UNICODE_MOTOROLA_SETTING);
        let decode_unicode_intel = read_setting(DECODE_UNICODE_INTEL_SETTING);
        let encode_jis = read_setting(ENCODE_JIS_SETTING);
        let decode_jis_motorola = read_setting(DECODE_JIS_MOTOROLA_SETTING);
        let decode_jis_intel = read_setting(DECODE_JIS_INTEL_SETTING);
        let function_name = native_context.get_function_name();
        ExifReader {
            native_context,
            file_stream: file_source.file_stream,
            file_name: file_source.file_name,
            file_date_time: file_source.file_date_time,
            file_size: file_source.file_size,
            file_type: IMAGE_FILETYPE_UNKNOWN,
            image_height: 0,
            image_width: 0,
            is_color: 0,
            camera_make: None,
            camera_model: None,
            aperture_number: 0.0,
            exposure_time: 0.0,
            focalplane_units: 0.0,
            ccd_width: 0.0,
            focalplane_resolution: 0.0,
            exif_image_width: 0,
            focal_length: 0.0,
            subject_distance: 0.0,
            motorola_intel: -1,
            user_comment: None,
            comment_encoding: None,
            encode_unicode,
            decode_unicode_motorola,
            decode_unicode_intel,
            encode_jis,
            decode_jis_motorola,
            decode_jis_intel,
            copyright_text: None,
            copyright_photographer: None,
            copyright_editor: None,
            xp_field_items: Vec::new(),
            thumbnail_state: ThumbnailState::default(),
            sections_found: 0,
            section_lists: Default::default(),
            read_thumbnail,
            nesting_level: 0,
            ifd_count: 0,
            error_count: 0,
            buffer_items: Vec::new(),
            function_name,
        }
    }

    /// Where the parser left the file's stream.
    pub(crate) fn get_stream_position(&self) -> u64 {
        self.file_stream.get_position()
    }

    /// php-src's `exif_error_docref()`: the message names the file, and
    /// after 10 messages one more says the rest are suppressed.
    pub(crate) fn report_exif_error(&mut self, is_notice: bool, error_message: String) {
        self.error_count += 1;
        // php_verror() reports nothing once memory_limit was passed.
        if has_pending_limit_error() {
            return;
        }
        let diagnostic_level = if is_notice {
            DiagnosticLevel::Notice
        } else {
            DiagnosticLevel::Warning
        };
        if self.error_count > EXIF_MAX_ERRORS {
            if self.error_count == EXIF_MAX_ERRORS + 1 {
                let function_name = &self.function_name;
                self.native_context.report_diagnostic(
                    diagnostic_level,
                    format!("{function_name}(): Further exif parsing errors have been suppressed"),
                );
            }
            return;
        }
        let file_label = self
            .file_name
            .as_deref()
            .map(|file_name| String::from_utf8_lossy(file_name).into_owned())
            .unwrap_or_default();
        let function_name = &self.function_name;
        self.native_context.report_diagnostic(
            diagnostic_level,
            format!("{function_name}({file_label}): {error_message}"),
        );
    }

    // ----- file header -----

    /// `exif_scan_FILE_header()`.
    pub(crate) fn scan_file_header(&mut self) -> bool {
        self.file_type = IMAGE_FILETYPE_UNKNOWN;
        if self.file_size < 2 {
            let printed_size = format_int(i128::from(self.file_size));
            self.report_exif_error(false, format!("File too small ({printed_size})"));
            return false;
        }
        self.file_stream.seek_to(0);
        let mut file_header = [0u8; 16];
        if self.file_stream.read_looped(&mut file_header[..2]) != 2 {
            return false;
        }
        if file_header[0] == 0xFF && file_header[1] == 0xD8 {
            self.file_type = IMAGE_FILETYPE_JPEG;
            if self.scan_jpeg_header() {
                return true;
            }
            self.report_warning_text("Invalid JPEG file");
            return false;
        }
        if self.file_size < 8 {
            return false;
        }
        if self.file_stream.read_looped(&mut file_header[2..8]) != 6 {
            return false;
        }
        if &file_header[..4] == b"II\x2A\x00" || &file_header[..4] == b"MM\x00\x2A" {
            let is_motorola = file_header[0] == b'M';
            self.file_type = if is_motorola {
                IMAGE_FILETYPE_TIFF_MM
            } else {
                IMAGE_FILETYPE_TIFF_II
            };
            self.motorola_intel = i32::from(is_motorola);
            self.sections_found |= FOUND_IFD0;
            let dir_offset = read_slice_u32(&file_header[4..8], is_motorola);
            if self.process_ifd_in_tiff(u64::from(dir_offset), SECTION_IFD0) {
                return true;
            }
            self.report_warning_text("Invalid TIFF file");
            return false;
        }
        if self.file_size > 16
            && &file_header[4..8] == b"ftyp"
            && self.file_stream.read_looped(&mut file_header[8..12]) == 4
            && matches!(&file_header[8..12], b"heic" | b"heix" | b"mif1")
        {
            if self.scan_heif_header(&mut file_header) {
                self.file_type = IMAGE_FILETYPE_HEIF;
                return true;
            }
            self.report_warning_text("Invalid HEIF file");
            return false;
        }
        self.report_warning_text("File not supported");
        false
    }

    // ----- results -----

    /// `exif_thumbnail()`'s result: the thumbnail and its size and type
    /// (scanned from a JPEG thumbnail when asked and unknown).
    pub(crate) fn take_thumbnail_result(&mut self, wants_size: bool) -> Option<ThumbnailResult> {
        if self.thumbnail_state.thumbnail_bytes.is_none()
            || self.thumbnail_state.thumbnail_size == 0
        {
            return None;
        }
        if wants_size
            && (self.thumbnail_state.thumbnail_width == 0
                || self.thumbnail_state.thumbnail_height == 0)
            && !self.scan_thumbnail()
        {
            self.thumbnail_state.thumbnail_width = 0;
            self.thumbnail_state.thumbnail_height = 0;
        }
        let mut thumbnail_bytes = self
            .thumbnail_state
            .thumbnail_bytes
            .take()
            .unwrap_or_default();
        thumbnail_bytes.resize(self.thumbnail_state.thumbnail_size as usize, 0);
        Some(ThumbnailResult {
            thumbnail_bytes,
            thumbnail_width: self.thumbnail_state.thumbnail_width,
            thumbnail_height: self.thumbnail_state.thumbnail_height,
            thumbnail_type: self.thumbnail_state.file_type,
        })
    }

    /// The end of `exif_read_data()`: the FILE and COMPUTED entries, then
    /// the array of the sections.
    pub(crate) fn build_read_result(
        &mut self,
        scan_result: bool,
        sections_needed: u32,
        as_arrays: bool,
    ) -> nphp_ext_api::PhpValue {
        let sections_text = crate::exif_output::make_section_list(self.sections_found);
        self.sections_found |= FOUND_COMPUTED | FOUND_FILE;
        if !scan_result || (sections_needed != 0 && sections_needed & self.sections_found == 0) {
            return nphp_ext_api::PhpValue::Bool(false);
        }
        let file_name = self.file_name.clone();
        self.add_text_entry(SECTION_FILE, b"FileName", file_name.as_deref());
        self.add_int_entry(SECTION_FILE, "FileDateTime", self.file_date_time as i32);
        self.add_int_entry(SECTION_FILE, "FileSize", self.file_size as i32);
        self.add_int_entry(SECTION_FILE, "FileType", self.file_type as i32);
        let mime_type = nphp_ext_standard::image_size::find_image_mime_type(self.file_type);
        self.add_text_entry(SECTION_FILE, b"MimeType", Some(mime_type.as_bytes()));
        self.add_text_entry(
            SECTION_FILE,
            b"SectionsFound",
            Some(sections_text.as_bytes()),
        );
        if self.image_width > 0 && self.image_height > 0 {
            let html_text = format!(
                "width=\"{}\" height=\"{}\"",
                self.image_width, self.image_height
            );
            self.add_text_entry(SECTION_COMPUTED, b"html", Some(html_text.as_bytes()));
            self.add_int_entry(SECTION_COMPUTED, "Height", self.image_height);
            self.add_int_entry(SECTION_COMPUTED, "Width", self.image_width);
        }
        self.add_int_entry(SECTION_COMPUTED, "IsColor", self.is_color);
        if self.motorola_intel != -1 {
            self.add_int_entry(SECTION_COMPUTED, "ByteOrderMotorola", self.motorola_intel);
        }
        if self.focal_length != 0.0 {
            let focal_text = format!(
                "{}mm",
                format_fixed_float(f64::from(self.focal_length), 1, 4)
            );
            self.add_text_entry(
                SECTION_COMPUTED,
                b"FocalLength",
                Some(focal_text.as_bytes()),
            );
            if self.ccd_width != 0.0 {
                let film_length =
                    convert_float_int(f64::from(self.focal_length / self.ccd_width * 35.0 + 0.5));
                let film_text = format!("{film_length}mm");
                self.add_text_entry(
                    SECTION_COMPUTED,
                    b"35mmFocalLength",
                    Some(film_text.as_bytes()),
                );
            }
        }
        if self.ccd_width != 0.0 {
            let ccd_text = format!("{}mm", convert_float_int(f64::from(self.ccd_width)));
            self.add_text_entry(SECTION_COMPUTED, b"CCDWidth", Some(ccd_text.as_bytes()));
        }
        if self.exposure_time > 0.0 {
            let recip_exposure_time = 0.5f32 + 1.0f32 / self.exposure_time;
            let exposure_text =
                if f64::from(self.exposure_time) <= 0.5 && recip_exposure_time < i32::MAX as f32 {
                    format!(
                        "{} s (1/{})",
                        format_fixed_float(f64::from(self.exposure_time), 3, 0),
                        convert_float_int(f64::from(recip_exposure_time))
                    )
                } else {
                    format!(
                        "{} s",
                        format_fixed_float(f64::from(self.exposure_time), 3, 0)
                    )
                };
            self.add_text_entry(
                SECTION_COMPUTED,
                b"ExposureTime",
                Some(exposure_text.as_bytes()),
            );
        }
        if self.aperture_number != 0.0 {
            let aperture_text = format!(
                "f/{}",
                format_fixed_float(f64::from(self.aperture_number), 1, 0)
            );
            self.add_text_entry(
                SECTION_COMPUTED,
                b"ApertureFNumber",
                Some(aperture_text.as_bytes()),
            );
        }
        if self.subject_distance != 0.0 {
            if self.subject_distance < 0.0 {
                self.add_text_entry(SECTION_COMPUTED, b"FocusDistance", Some(b"Infinite"));
            } else {
                let distance_text = format!(
                    "{}m",
                    format_fixed_float(f64::from(self.subject_distance), 2, 0)
                );
                self.add_text_entry(
                    SECTION_COMPUTED,
                    b"FocusDistance",
                    Some(distance_text.as_bytes()),
                );
            }
        }
        if let Some(user_comment) = self.user_comment.clone() {
            self.add_buffer_entry(SECTION_COMPUTED, "UserComment", &user_comment);
            if let Some(comment_encoding) = self.comment_encoding.clone()
                && !comment_encoding.is_empty()
            {
                self.add_text_entry(
                    SECTION_COMPUTED,
                    b"UserCommentEncoding",
                    Some(&comment_encoding),
                );
            }
        }
        let copyright_text = self.copyright_text.clone();
        self.add_text_entry(SECTION_COMPUTED, b"Copyright", copyright_text.as_deref());
        let copyright_photographer = self.copyright_photographer.clone();
        self.add_text_entry(
            SECTION_COMPUTED,
            b"Copyright.Photographer",
            copyright_photographer.as_deref(),
        );
        let copyright_editor = self.copyright_editor.clone();
        self.add_text_entry(
            SECTION_COMPUTED,
            b"Copyright.Editor",
            copyright_editor.as_deref(),
        );
        let xp_field_items = std::mem::take(&mut self.xp_field_items);
        for xp_field in &xp_field_items {
            let field_name = find_debug_tag_name(xp_field.tag_number, IFD_TAG_ITEMS);
            self.add_text_entry(
                SECTION_WINXP,
                field_name.as_bytes(),
                xp_field.field_value.as_deref(),
            );
        }
        if self.thumbnail_state.thumbnail_size != 0 {
            if self.read_thumbnail {
                let thumbnail_size = self.thumbnail_state.thumbnail_size;
                let thumbnail_bytes = self.thumbnail_state.thumbnail_bytes.clone();
                let is_motorola = self.is_motorola();
                self.add_tag_value(
                    SECTION_THUMBNAIL,
                    b"THUMBNAIL".to_vec(),
                    TAG_NONE_WORD,
                    TAG_FMT_UNDEFINED,
                    thumbnail_size,
                    thumbnail_bytes.as_deref(),
                    thumbnail_size,
                    is_motorola,
                );
            }
            if self.thumbnail_state.thumbnail_width == 0
                || self.thumbnail_state.thumbnail_height == 0
            {
                self.scan_thumbnail();
            }
            self.add_int_entry(
                SECTION_COMPUTED,
                "Thumbnail.FileType",
                self.thumbnail_state.file_type as i32,
            );
            let thumbnail_mime =
                nphp_ext_standard::image_size::find_image_mime_type(self.thumbnail_state.file_type);
            self.add_text_entry(
                SECTION_COMPUTED,
                b"Thumbnail.MimeType",
                Some(thumbnail_mime.as_bytes()),
            );
        }
        if self.thumbnail_state.thumbnail_width != 0 && self.thumbnail_state.thumbnail_height != 0 {
            self.add_int_entry(
                SECTION_COMPUTED,
                "Thumbnail.Height",
                self.thumbnail_state.thumbnail_height as i32,
            );
            self.add_int_entry(
                SECTION_COMPUTED,
                "Thumbnail.Width",
                self.thumbnail_state.thumbnail_width as i32,
            );
        }
        crate::exif_output::make_result_array(&self.section_lists, as_arrays)
    }

    // ----- helpers -----

    fn report_warning_text(&mut self, error_message: &str) {
        self.report_exif_error(false, error_message.to_string());
    }

    fn is_motorola(&self) -> bool {
        self.motorola_intel != 0
    }

    // ----- buffers -----

    /// `exif_file_sections_add()`: a new section of these bytes.
    fn add_file_section(&mut self, section_bytes: Vec<u8>) -> usize {
        self.buffer_items.push(section_bytes);
        self.buffer_items.len() - 1
    }

    fn get_buffer_slice(&self, start_pointer: BytePointer) -> &[u8] {
        match self.buffer_items.get(start_pointer.buffer_index) {
            Some(buffer_bytes) => get_slice_tail(buffer_bytes, start_pointer.byte_offset as u64),
            None => &[],
        }
    }

    fn read_pointer_byte(&self, start_pointer: BytePointer) -> u8 {
        self.get_buffer_slice(start_pointer)
            .first()
            .copied()
            .unwrap_or(0)
    }

    fn read_pointer_u16(&self, start_pointer: BytePointer) -> u32 {
        read_slice_u16(self.get_buffer_slice(start_pointer), self.is_motorola())
    }

    fn read_pointer_u32(&self, start_pointer: BytePointer) -> u32 {
        read_slice_u32(self.get_buffer_slice(start_pointer), self.is_motorola())
    }

    /// The `byte_count` bytes at a pointer (fewer at a buffer's end).
    fn copy_pointer_bytes(&self, start_pointer: BytePointer, byte_count: u64) -> Vec<u8> {
        let source_bytes = self.get_buffer_slice(start_pointer);
        let copy_count = usize::try_from(byte_count)
            .unwrap_or(usize::MAX)
            .min(source_bytes.len());
        source_bytes[..copy_count].to_vec()
    }

    // ----- image_info entries -----

    fn push_section_entry(&mut self, section_index: usize, tag_entry: TagEntry) {
        if let Some(entry_items) = self.section_lists.get_mut(section_index) {
            entry_items.push(tag_entry);
        }
        self.sections_found |= 1 << section_index;
    }

    /// `exif_iif_add_value()`: an entry from the bytes of a value
    /// (`value_bytes`, at least `value_byte_count` of them in php-src).
    #[allow(clippy::too_many_arguments)]
    fn add_tag_value(
        &mut self,
        section_index: usize,
        entry_name: Vec<u8>,
        tag_number: u32,
        format_code: u32,
        value_length: u64,
        value_bytes: Option<&[u8]>,
        value_byte_count: u64,
        is_motorola: bool,
    ) {
        let mut tag_entry = TagEntry {
            tag_number: tag_number & 0xFFFF,
            format_code: format_code & 0xFFFF,
            value_length: value_length as u32,
            entry_name,
            entry_value: EntryValue::NoValue,
        };
        let mut value_bytes = value_bytes;
        match format_code {
            TAG_FMT_STRING => {
                if value_length > value_byte_count {
                    self.report_exif_error(
                        false,
                        format!(
                            "length > value_len: {} > {value_byte_count}",
                            format_int(i128::from(value_length))
                        ),
                    );
                    value_bytes = None;
                }
                match value_bytes {
                    Some(value_bytes) => {
                        let length_limit = usize::try_from(value_length)
                            .unwrap_or(usize::MAX)
                            .min(value_bytes.len());
                        let text_bytes = cut_at_nul(&value_bytes[..length_limit]);
                        tag_entry.value_length = text_bytes.len() as u32;
                        tag_entry.entry_value = EntryValue::ByteText(text_bytes.to_vec());
                    }
                    None => {
                        tag_entry.value_length = 0;
                        tag_entry.entry_value = EntryValue::ByteText(Vec::new());
                    }
                }
            }
            TAG_FMT_USHORT | TAG_FMT_ULONG | TAG_FMT_URATIONAL | TAG_FMT_SSHORT | TAG_FMT_SLONG
            | TAG_FMT_SRATIONAL | TAG_FMT_SINGLE | TAG_FMT_DOUBLE => {
                if value_length == 0 {
                    self.push_section_entry(section_index, tag_entry);
                    return;
                }
                let item_size = BYTES_PER_FORMAT[format_code as usize];
                let is_list = value_length > 1;
                if is_list
                    && !reserve_memory_room(
                        usize::try_from(value_length.saturating_mul(8)).unwrap_or(usize::MAX),
                    )
                {
                    // php-src's fallible allocation failed: no entry is
                    // counted as found.
                    tag_entry.value_length = 0;
                    if let Some(entry_items) = self.section_lists.get_mut(section_index) {
                        entry_items.push(tag_entry);
                    }
                    return;
                }
                let source_bytes = value_bytes.unwrap_or(&[]);
                let mut word_items: Vec<ValueWord> = Vec::new();
                if is_list {
                    word_items = vec![0; value_length as usize];
                }
                let mut single_word: ValueWord = 0;
                let mut remaining_count = value_byte_count;
                let mut byte_position = 0u64;
                for item_index in 0..value_length {
                    if remaining_count < item_size {
                        self.report_warning_text("Value too short");
                        break;
                    }
                    let item_bytes = get_slice_tail(source_bytes, byte_position);
                    let item_word: ValueWord = match format_code {
                        TAG_FMT_USHORT => u64::from(read_slice_u16(item_bytes, is_motorola)),
                        TAG_FMT_ULONG => u64::from(read_slice_u32(item_bytes, is_motorola)),
                        TAG_FMT_URATIONAL | TAG_FMT_SRATIONAL => {
                            u64::from(read_slice_u32(item_bytes, is_motorola))
                                | (u64::from(read_slice_u32(
                                    get_slice_tail(item_bytes, 4),
                                    is_motorola,
                                )) << 32)
                        }
                        TAG_FMT_SSHORT => {
                            u64::from(i32::from(
                                read_slice_u16(item_bytes, is_motorola) as u16 as i16
                            ) as u32)
                        }
                        TAG_FMT_SLONG => u64::from(read_slice_u32(item_bytes, is_motorola)),
                        TAG_FMT_SINGLE => u64::from(read_slice_u32(item_bytes, false)),
                        _ => read_slice_u64(item_bytes, false),
                    };
                    if is_list {
                        word_items[item_index as usize] = item_word;
                    } else {
                        single_word = item_word;
                    }
                    remaining_count -= item_size;
                    byte_position += item_size;
                }
                tag_entry.entry_value = if is_list {
                    EntryValue::NumberList(word_items)
                } else {
                    EntryValue::NumberWord(single_word)
                };
            }
            _ => {
                let falls_through = match format_code {
                    TAG_FMT_SBYTE | TAG_FMT_BYTE | TAG_FMT_UNDEFINED => true,
                    _ => {
                        // php-src sets the tag, not the format, here.
                        tag_entry.tag_number = TAG_FMT_UNDEFINED;
                        true
                    }
                };
                let skips_value =
                    falls_through && format_code != TAG_FMT_UNDEFINED && value_length == 0;
                if !skips_value {
                    if value_length > value_byte_count {
                        self.report_exif_error(
                            false,
                            format!(
                                "length > value_len: {} > {value_byte_count}",
                                format_int(i128::from(value_length))
                            ),
                        );
                        value_bytes = None;
                    }
                    match value_bytes {
                        Some(value_bytes) => {
                            let mut length_limit = usize::try_from(value_length)
                                .unwrap_or(usize::MAX)
                                .min(value_bytes.len());
                            if tag_number == TAG_MAKER_NOTE {
                                length_limit = cut_at_nul(&value_bytes[..length_limit]).len();
                            }
                            tag_entry.value_length = length_limit as u32;
                            tag_entry.entry_value =
                                EntryValue::ByteText(value_bytes[..length_limit].to_vec());
                        }
                        None => {
                            tag_entry.value_length = 0;
                            tag_entry.entry_value = EntryValue::ByteText(Vec::new());
                        }
                    }
                }
            }
        }
        self.push_section_entry(section_index, tag_entry);
    }

    /// `exif_iif_add_int()`.
    fn add_int_entry(&mut self, section_index: usize, entry_name: &str, int_value: i32) {
        self.push_section_entry(
            section_index,
            TagEntry {
                tag_number: TAG_NONE_WORD,
                format_code: TAG_FMT_SLONG,
                value_length: 1,
                entry_name: entry_name.as_bytes().to_vec(),
                entry_value: EntryValue::NumberWord(u64::from(int_value as u32)),
            },
        );
    }

    /// `exif_iif_add_str()`: a C string, when there is one.
    fn add_text_entry(
        &mut self,
        section_index: usize,
        entry_name: &[u8],
        text_value: Option<&[u8]>,
    ) {
        let Some(text_value) = text_value else {
            return;
        };
        self.push_section_entry(
            section_index,
            TagEntry {
                tag_number: TAG_NONE_WORD,
                format_code: TAG_FMT_STRING,
                value_length: 1,
                entry_name: entry_name.to_vec(),
                entry_value: EntryValue::ByteText(cut_at_nul(text_value).to_vec()),
            },
        );
    }

    /// `exif_iif_add_buffer()`.
    fn add_buffer_entry(&mut self, section_index: usize, entry_name: &str, buffer_value: &[u8]) {
        self.push_section_entry(
            section_index,
            TagEntry {
                tag_number: TAG_NONE_WORD,
                format_code: TAG_FMT_UNDEFINED,
                value_length: buffer_value.len() as u32,
                entry_name: entry_name.as_bytes().to_vec(),
                entry_value: EntryValue::ByteText(buffer_value.to_vec()),
            },
        );
    }

    // ----- JPEG -----

    /// `exif_scan_JPEG_header()`: the markers up to SOS or EOI.
    fn scan_jpeg_header(&mut self) -> bool {
        let mut last_marker = M_PSEUDO;
        let mut comment_correction = 1;
        loop {
            if has_pending_limit_error() {
                return false;
            }
            if last_marker == M_COM && comment_correction != 0 {
                comment_correction = 2;
            }
            let mut marker_code;
            loop {
                let Some(marker_byte) = self.file_stream.read_char() else {
                    self.report_warning_text(EXIF_ERROR_CORRUPT);
                    return false;
                };
                marker_code = i32::from(marker_byte);
                if last_marker == M_COM && comment_correction > 0 {
                    if marker_code != 0xFF {
                        marker_code = 0xFF;
                        comment_correction -= 1;
                    } else {
                        last_marker = M_PSEUDO;
                    }
                }
                if marker_code != 0xFF {
                    break;
                }
            }
            if last_marker == M_COM && comment_correction == 0 {
                self.report_exif_error(
                    true,
                    "Image has corrupt COM section: some software set wrong length information"
                        .to_string(),
                );
            }
            if last_marker == M_COM && comment_correction != 0 {
                return true;
            }
            let marker_position = self.file_stream.get_position();
            let Some(length_high) = self.file_stream.read_char() else {
                self.report_warning_text(EXIF_ERROR_CORRUPT);
                return false;
            };
            let Some(length_low) = self.file_stream.read_char() else {
                self.report_warning_text(EXIF_ERROR_CORRUPT);
                return false;
            };
            let item_length = (usize::from(length_high) << 8) | usize::from(length_low);
            if item_length < 2 {
                self.report_warning_text(EXIF_ERROR_CORRUPT);
                return false;
            }
            let mut section_bytes = create_section_buffer(item_length);
            section_bytes[0] = length_high;
            section_bytes[1] = length_low;
            let got_count = self.file_stream.read_looped(&mut section_bytes[2..]);
            let section_number = self.add_file_section(section_bytes);
            if got_count != item_length - 2 {
                let wanted_count = item_length - 2;
                self.report_exif_error(
                    false,
                    format!(
                        "Error reading from file: got=x{}(={}) != itemlen-2=x{}(={})",
                        format_hex(got_count as i128, 4),
                        format_int(got_count as i128),
                        format_hex(wanted_count as i128, 4),
                        format_int(wanted_count as i128)
                    ),
                );
                return false;
            }
            match marker_code {
                // php-src's `read_all` is never set: SOS ends the scan.
                M_SOS => return true,
                M_EOI => {
                    self.report_warning_text("No image in jpeg!");
                    return (self.sections_found & !FOUND_COMPUTED) != 0;
                }
                M_COM => self.process_comment_section(section_number, item_length),
                M_EXIF => {
                    if self.sections_found & FOUND_IFD0 == 0 {
                        self.process_app1_section(
                            BytePointer {
                                buffer_index: section_number,
                                byte_offset: 0,
                            },
                            item_length as u64,
                            marker_position,
                        );
                    }
                }
                M_APP12 => self.process_app12_section(section_number, item_length),
                M_SOF0..=M_SOF15 if !matches!(marker_code, M_DHT | M_JPG_MARKER | M_DAC) => {
                    if item_length - 2 < 6 {
                        return false;
                    }
                    let section_bytes = &self.buffer_items[section_number];
                    let image_height = read_slice_u16(&section_bytes[3..], true);
                    let image_width = read_slice_u16(&section_bytes[5..], true);
                    let component_count = section_bytes[7];
                    self.image_width = image_width as i32;
                    self.image_height = image_height as i32;
                    self.is_color = i32::from(component_count == 3);
                }
                _ => {}
            }
            last_marker = marker_code;
        }
    }

    /// `exif_process_COM()`.
    fn process_comment_section(&mut self, section_number: usize, item_length: usize) {
        let comment_bytes = get_slice_tail(&self.buffer_items[section_number], 2).to_vec();
        let comment_length = (item_length - 2) as u64;
        self.add_tag_value(
            SECTION_COMMENT,
            b"Comment".to_vec(),
            TAG_COMPUTED_VALUE_WORD,
            TAG_FMT_STRING,
            comment_length,
            Some(&comment_bytes),
            comment_length,
            self.is_motorola(),
        );
    }

    /// `exif_process_APP12()`: Olympus' company and info texts.
    fn process_app12_section(&mut self, section_number: usize, item_length: usize) {
        let section_bytes = self.buffer_items[section_number].clone();
        let company_bytes = get_slice_tail(&section_bytes, 2);
        let company_length =
            cut_at_nul(&company_bytes[..(item_length - 2).min(company_bytes.len())]).len();
        if company_length == 0 {
            return;
        }
        let is_motorola = self.is_motorola();
        self.add_tag_value(
            SECTION_APP12,
            b"Company".to_vec(),
            TAG_NONE_WORD,
            TAG_FMT_STRING,
            company_length as u64,
            Some(company_bytes),
            company_length as u64,
            is_motorola,
        );
        if item_length > 2 + company_length + 1 {
            let info_bytes = get_slice_tail(&section_bytes, (2 + company_length + 1) as u64);
            let info_limit = (item_length - 2 - company_length - 1).min(info_bytes.len());
            let info_length = cut_at_nul(&info_bytes[..info_limit]).len();
            self.add_tag_value(
                SECTION_APP12,
                b"Info".to_vec(),
                TAG_NONE_WORD,
                TAG_FMT_STRING,
                info_length as u64,
                Some(info_bytes),
                info_length as u64,
                is_motorola,
            );
        }
    }

    /// `exif_process_APP1()`: the "Exif\0\0" header, then TIFF.
    fn process_app1_section(
        &mut self,
        char_buffer: BytePointer,
        buffer_length: u64,
        displacement: u64,
    ) {
        let header_bytes = self.copy_pointer_bytes(char_buffer.move_forward(2), 6);
        if buffer_length <= 8 || header_bytes != b"Exif\x00\x00" {
            self.report_warning_text("Incorrect APP1 Exif Identifier Code");
            return;
        }
        self.process_tiff_in_jpeg(
            char_buffer.move_forward(8),
            buffer_length - 8,
            displacement + 8,
        );
    }

    /// `exif_process_TIFF_in_JPEG()`.
    fn process_tiff_in_jpeg(
        &mut self,
        char_buffer: BytePointer,
        buffer_length: u64,
        displacement: u64,
    ) {
        if buffer_length < 2 {
            self.report_warning_text("Missing TIFF alignment marker");
            return;
        }
        let order_bytes = self.copy_pointer_bytes(char_buffer, 2);
        if order_bytes == b"II" {
            self.motorola_intel = 0;
        } else if order_bytes == b"MM" {
            self.motorola_intel = 1;
        } else {
            self.report_warning_text("Invalid TIFF alignment marker");
            return;
        }
        if buffer_length < 8 {
            self.report_warning_text("Invalid TIFF start (1)");
            return;
        }
        let exif_value_2a = self.read_pointer_u16(char_buffer.move_forward(2));
        let offset_of_ifd = self.read_pointer_u32(char_buffer.move_forward(4));
        if exif_value_2a != 0x2A || offset_of_ifd < 8 {
            self.report_warning_text("Invalid TIFF start (1)");
            return;
        }
        if u64::from(offset_of_ifd) > buffer_length {
            self.report_warning_text("Invalid IFD start");
            return;
        }
        self.sections_found |= FOUND_IFD0;
        let offset_window = OffsetWindow::create_window(
            char_buffer.buffer_index,
            char_buffer.byte_offset as i128,
            char_buffer.byte_offset,
            buffer_length as usize,
        );
        self.process_ifd_in_jpeg(
            char_buffer.move_forward(offset_of_ifd as usize),
            &offset_window,
            displacement,
            SECTION_IFD0,
            0,
        );
        if self.focalplane_resolution != 0.0 {
            self.ccd_width = (self.exif_image_width as f64 * self.focalplane_units
                / self.focalplane_resolution) as f32;
        }
    }

    /// `exif_process_IFD_in_JPEG()`.
    fn process_ifd_in_jpeg(
        &mut self,
        dir_start: BytePointer,
        offset_window: &OffsetWindow,
        displacement: u64,
        section_index: usize,
        tag_number: u32,
    ) -> bool {
        self.sections_found |= FOUND_IFD0;
        if !offset_window.contains_range(dir_start, 2) {
            self.report_warning_text("Illegal IFD size");
            return false;
        }
        let entry_count = self.read_pointer_u16(dir_start) as usize;
        if !offset_window.contains_range(dir_start.move_forward(2), (entry_count * 12) as u64) {
            let start_distance =
                dir_start.byte_offset as i128 + 2 - offset_window.valid_start as i128;
            let end_distance = start_distance + (entry_count * 12) as i128;
            let window_length = offset_window.valid_end as i128 - offset_window.valid_start as i128;
            self.report_exif_error(
                false,
                format!(
                    "Illegal IFD size: x{} + 2 + x{}*12 = x{} > x{}",
                    format_hex(start_distance, 4),
                    format_hex(entry_count as i128, 4),
                    format_hex(end_distance, 4),
                    format_hex(window_length, 4)
                ),
            );
            return false;
        }
        let tag_table = find_section_table(section_index);
        for entry_index in 0..entry_count {
            let dir_entry = dir_start.move_forward(2 + 12 * entry_index);
            if !self.process_ifd_tag(
                dir_entry,
                offset_window,
                displacement,
                section_index,
                true,
                tag_table,
            ) {
                return false;
            }
        }
        if section_index == SECTION_THUMBNAIL {
            return true;
        }
        let next_pointer = dir_start.move_forward(2 + 12 * entry_count);
        if !offset_window.contains_range(next_pointer, 4) {
            // A missing next-IFD offset means there is none.
            return true;
        }
        let mut next_dir_offset: i32 = 0;
        if tag_number != TAG_EXIF_IFD_POINTER && tag_number != TAG_GPS_IFD_POINTER {
            next_dir_offset = self.read_pointer_u32(next_pointer) as i32;
        }
        if next_dir_offset != 0 {
            let Some(next_dir_start) =
                offset_window.try_get_pointer(i64::from(next_dir_offset) as u64, 0)
            else {
                self.report_warning_text("Illegal IFD offset");
                return false;
            };
            if self.process_ifd_in_jpeg(
                next_dir_start,
                offset_window,
                displacement,
                SECTION_THUMBNAIL,
                0,
            ) {
                if self.thumbnail_state.file_type != IMAGE_FILETYPE_UNKNOWN
                    && self.thumbnail_state.thumbnail_size != 0
                    && self.thumbnail_state.thumbnail_offset != 0
                    && self.read_thumbnail
                {
                    self.extract_thumbnail(offset_window);
                }
                return true;
            }
            return false;
        }
        true
    }

    // ----- IFD tags -----

    /// `exif_process_IFD_TAG()`: the limits, then the tag.
    fn process_ifd_tag(
        &mut self,
        dir_entry: BytePointer,
        offset_window: &OffsetWindow,
        displacement: u64,
        section_index: usize,
        read_next_ifd: bool,
        tag_table: TagTable,
    ) -> bool {
        let previous_count = self.ifd_count;
        self.ifd_count += 1;
        if previous_count > MAX_IFD_TAGS {
            self.report_warning_text("corrupt EXIF header: maximum IFD tag count reached");
            return false;
        }
        if self.nesting_level > MAX_IFD_NESTING_LEVEL {
            self.report_warning_text(
                "corrupt EXIF header: maximum directory nesting level reached",
            );
            return false;
        }
        if has_pending_limit_error() {
            return false;
        }
        self.nesting_level += 1;
        let saved_buffer_count = self.buffer_items.len();
        let tag_result = self.process_ifd_tag_body(
            dir_entry,
            offset_window,
            displacement,
            section_index,
            read_next_ifd,
            tag_table,
        );
        // php-src frees the value it read from the file for this tag.
        if self.buffer_items.len() > saved_buffer_count {
            self.buffer_items.truncate(saved_buffer_count);
        }
        self.nesting_level -= 1;
        tag_result
    }

    fn report_empty_tag(&mut self, tag_number: u32, tag_table: TagTable) {
        let tag_name = find_debug_tag_name(tag_number, tag_table);
        self.report_exif_error(
            false,
            format!(
                "Process tag(x{}={tag_name}): Cannot be empty",
                format_hex(i128::from(tag_number), 4)
            ),
        );
    }

    /// `exif_process_IFD_TAG_impl()`.
    fn process_ifd_tag_body(
        &mut self,
        dir_entry: BytePointer,
        offset_window: &OffsetWindow,
        displacement: u64,
        section_index: usize,
        read_next_ifd: bool,
        tag_table: TagTable,
    ) -> bool {
        let tag_number = self.read_pointer_u16(dir_entry);
        let mut format_code = self.read_pointer_u16(dir_entry.move_forward(2));
        let component_count = self.read_pointer_u32(dir_entry.move_forward(4));
        if format_code == 0 || format_code > NUM_FORMATS {
            let tag_name = find_debug_tag_name(tag_number, tag_table);
            self.report_exif_error(
                false,
                format!(
                    "Process tag(x{}={tag_name}): Illegal format code 0x{}, suppose BYTE",
                    format_hex(i128::from(tag_number), 4),
                    format_hex(i128::from(format_code), 4)
                ),
            );
            format_code = TAG_FMT_BYTE;
        }
        let byte_count_signed =
            i64::from(component_count) * BYTES_PER_FORMAT[format_code as usize] as i64;
        if !(0..=i64::from(i32::MAX)).contains(&byte_count_signed) {
            let tag_name = find_debug_tag_name(tag_number, tag_table);
            self.report_exif_error(
                false,
                format!(
                    "Process tag(x{}={tag_name}): Illegal byte_count",
                    format_hex(i128::from(tag_number), 4)
                ),
            );
            return false;
        }
        let byte_count = byte_count_signed as u64;
        let value_pointer = if byte_count > 4 {
            let offset_value = u64::from(self.read_pointer_u32(dir_entry.move_forward(8)));
            match offset_window.try_get_pointer(offset_value, byte_count) {
                Some(value_pointer) => value_pointer,
                None => {
                    match self.read_outside_value(
                        tag_number,
                        tag_table,
                        offset_value,
                        byte_count,
                        displacement,
                    ) {
                        Some(value_pointer) => value_pointer,
                        None => return false,
                    }
                }
            }
        } else {
            dir_entry.move_forward(8)
        };
        self.sections_found |= FOUND_ANY_TAG;
        if section_index == SECTION_THUMBNAIL {
            if self.thumbnail_state.thumbnail_bytes.is_none() {
                if byte_count == 0 {
                    self.report_empty_tag(tag_number, tag_table);
                    return false;
                }
                let value_bytes = self.copy_pointer_bytes(value_pointer, byte_count);
                let unsigned_format = rewrite_unsigned_format(format_code);
                let is_motorola = self.is_motorola();
                match tag_number {
                    TAG_IMAGEWIDTH | TAG_COMP_IMAGE_WIDTH => {
                        self.thumbnail_state.thumbnail_width =
                            convert_any_to_int(&value_bytes, unsigned_format, is_motorola);
                    }
                    TAG_IMAGEHEIGHT | TAG_COMP_IMAGE_HEIGHT => {
                        self.thumbnail_state.thumbnail_height =
                            convert_any_to_int(&value_bytes, unsigned_format, is_motorola);
                    }
                    TAG_STRIP_OFFSETS | TAG_JPEG_INTERCHANGE_FORMAT => {
                        self.thumbnail_state.thumbnail_offset =
                            convert_any_to_int(&value_bytes, unsigned_format, is_motorola);
                    }
                    TAG_STRIP_BYTE_COUNTS => {
                        self.thumbnail_state.file_type = if self.file_type == IMAGE_FILETYPE_TIFF_II
                            || self.file_type == IMAGE_FILETYPE_TIFF_MM
                        {
                            self.file_type
                        } else {
                            IMAGE_FILETYPE_TIFF_MM
                        };
                        self.thumbnail_state.thumbnail_size =
                            convert_any_to_int(&value_bytes, unsigned_format, is_motorola);
                    }
                    TAG_JPEG_INTERCHANGE_FORMAT_LEN
                        if self.thumbnail_state.file_type == IMAGE_FILETYPE_UNKNOWN =>
                    {
                        self.thumbnail_state.file_type = IMAGE_FILETYPE_JPEG;
                        self.thumbnail_state.thumbnail_size =
                            convert_any_to_int(&value_bytes, unsigned_format, is_motorola);
                    }
                    _ => {}
                }
            }
        } else if (section_index == SECTION_IFD0 || section_index == SECTION_EXIF)
            && !self.process_known_tag(
                tag_number,
                format_code,
                value_pointer,
                byte_count,
                offset_window,
                displacement,
                read_next_ifd,
                tag_table,
            )
        {
            return false;
        }
        let entry_name = find_key_tag_name(tag_number, tag_table);
        let is_motorola = self.is_motorola();
        // The value is read where it is (php-src copies it once, into the
        // entry): the buffer is lent for the call.
        let buffer_bytes = match self.buffer_items.get_mut(value_pointer.buffer_index) {
            Some(buffer_bytes) => std::mem::take(buffer_bytes),
            None => Vec::new(),
        };
        let value_slice = get_slice_tail(&buffer_bytes, value_pointer.byte_offset as u64);
        let value_slice = &value_slice[..usize::try_from(byte_count)
            .unwrap_or(usize::MAX)
            .min(value_slice.len())];
        self.add_tag_value(
            section_index,
            entry_name,
            tag_number,
            format_code,
            u64::from(component_count),
            Some(value_slice),
            byte_count,
            is_motorola,
        );
        if let Some(buffer_slot) = self.buffer_items.get_mut(value_pointer.buffer_index) {
            *buffer_slot = buffer_bytes;
        }
        true
    }

    /// The value of a tag outside the offset window, read from the file
    /// (php-src's `outside` and `cbuf`): a pointer to a new buffer, or
    /// `None` after the warning.
    fn read_outside_value(
        &mut self,
        tag_number: u32,
        tag_table: TagTable,
        offset_value: u64,
        byte_count: u64,
        displacement: u64,
    ) -> Option<BytePointer> {
        let file_size = self.file_size;
        if byte_count > file_size
            || offset_value > file_size - byte_count
            || (self.file_type != IMAGE_FILETYPE_TIFF_II
                && self.file_type != IMAGE_FILETYPE_TIFF_MM
                && self.file_type != IMAGE_FILETYPE_JPEG)
        {
            let tag_name = find_debug_tag_name(tag_number, tag_table);
            self.report_exif_error(
                false,
                format!(
                    "Process tag(x{}={tag_name}): Illegal pointer offset(x{} + x{} = x{} > x{})",
                    format_hex(i128::from(tag_number), 4),
                    format_hex(i128::from(offset_value), 4),
                    format_hex(i128::from(byte_count), 4),
                    format_hex(i128::from(offset_value) + i128::from(byte_count), 4),
                    format_hex(i128::from(file_size), 4)
                ),
            );
            return None;
        }
        if byte_count > 32 && !reserve_memory_room(byte_count as usize) {
            return None;
        }
        let file_position = self.file_stream.get_position();
        let target_position = displacement.wrapping_add(offset_value);
        self.file_stream.seek_to(target_position);
        let mut value_bytes = vec![0u8; byte_count as usize];
        let got_count = self.file_stream.read_looped(&mut value_bytes);
        self.file_stream.seek_to(file_position);
        if got_count as u64 != byte_count {
            self.report_warning_text(EXIF_ERROR_FILEEOF);
            return None;
        }
        let buffer_index = self.add_file_section(value_bytes);
        Some(BytePointer {
            buffer_index,
            byte_offset: 0,
        })
    }

    /// The tags of IFD0 and EXIF that php-src looks at (the switch in
    /// `exif_process_IFD_TAG_impl()`): false when the tag stops the parse.
    #[allow(clippy::too_many_arguments)]
    fn process_known_tag(
        &mut self,
        tag_number: u32,
        format_code: u32,
        value_pointer: BytePointer,
        byte_count: u64,
        offset_window: &OffsetWindow,
        displacement: u64,
        read_next_ifd: bool,
        tag_table: TagTable,
    ) -> bool {
        let is_motorola = self.is_motorola();
        match tag_number {
            TAG_COPYRIGHT => {
                let value_bytes = self.copy_pointer_bytes(value_pointer, byte_count);
                let text_length = cut_at_nul(&value_bytes).len();
                if byte_count > 1 && text_length > 0 {
                    if (text_length as u64) < byte_count - 1 {
                        let photographer_bytes = value_bytes[..text_length].to_vec();
                        let editor_bytes =
                            cut_at_nul(get_slice_tail(&value_bytes, text_length as u64 + 1))
                                .to_vec();
                        let mut copyright_bytes = photographer_bytes.clone();
                        copyright_bytes.extend_from_slice(b", ");
                        copyright_bytes.extend_from_slice(&editor_bytes);
                        self.copyright_photographer = Some(photographer_bytes);
                        self.copyright_editor = Some(editor_bytes);
                        self.copyright_text = Some(copyright_bytes);
                    } else {
                        self.copyright_text = Some(value_bytes[..text_length].to_vec());
                    }
                }
            }
            TAG_USERCOMMENT => {
                self.user_comment = None;
                self.comment_encoding = None;
                self.process_user_comment(value_pointer, byte_count as i32);
            }
            TAG_XP_TITLE..=TAG_XP_SUBJECT => {
                self.sections_found |= FOUND_WINXP;
                let value_bytes = self.copy_pointer_bytes(value_pointer, byte_count);
                let field_value = self.process_unicode_field(&value_bytes);
                self.xp_field_items.push(XpField {
                    tag_number,
                    field_value,
                });
            }
            TAG_FNUMBER => {
                if byte_count == 0 {
                    self.report_empty_tag(tag_number, tag_table);
                    return false;
                }
                let value_bytes = self.copy_pointer_bytes(value_pointer, byte_count);
                self.aperture_number =
                    convert_any_format(&value_bytes, format_code, is_motorola) as f32;
            }
            TAG_APERTURE | TAG_MAX_APERTURE => {
                if self.aperture_number == 0.0 {
                    if byte_count == 0 {
                        self.report_empty_tag(tag_number, tag_table);
                        return false;
                    }
                    let value_bytes = self.copy_pointer_bytes(value_pointer, byte_count);
                    let aperture_value = convert_any_format(&value_bytes, format_code, is_motorola);
                    self.aperture_number =
                        ((aperture_value * f64::from(std::f32::consts::LN_2) * 0.5) as f32).exp();
                }
            }
            TAG_SHUTTERSPEED => {
                if self.exposure_time == 0.0 {
                    if byte_count == 0 {
                        self.report_empty_tag(tag_number, tag_table);
                        return false;
                    }
                    let value_bytes = self.copy_pointer_bytes(value_pointer, byte_count);
                    let shutter_value = convert_any_format(&value_bytes, format_code, is_motorola);
                    self.exposure_time =
                        ((-shutter_value * f64::from(std::f32::consts::LN_2)) as f32).exp();
                }
            }
            TAG_EXPOSURETIME => self.exposure_time = -1.0,
            TAG_COMP_IMAGE_WIDTH => {
                if byte_count == 0 {
                    self.report_empty_tag(tag_number, tag_table);
                    return false;
                }
                let value_bytes = self.copy_pointer_bytes(value_pointer, byte_count);
                self.exif_image_width = convert_any_to_int(
                    &value_bytes,
                    rewrite_unsigned_format(format_code),
                    is_motorola,
                );
            }
            TAG_FOCALPLANE_X_RES => {
                if byte_count == 0 {
                    self.report_empty_tag(tag_number, tag_table);
                    return false;
                }
                let value_bytes = self.copy_pointer_bytes(value_pointer, byte_count);
                self.focalplane_resolution =
                    convert_any_format(&value_bytes, format_code, is_motorola);
            }
            TAG_SUBJECT_DISTANCE => {
                if byte_count == 0 {
                    self.report_empty_tag(tag_number, tag_table);
                    return false;
                }
                let value_bytes = self.copy_pointer_bytes(value_pointer, byte_count);
                self.subject_distance =
                    convert_any_format(&value_bytes, format_code, is_motorola) as f32;
            }
            TAG_FOCALPLANE_RESOLUTION_UNIT => {
                if byte_count == 0 {
                    self.report_empty_tag(tag_number, tag_table);
                    return false;
                }
                let value_bytes = self.copy_pointer_bytes(value_pointer, byte_count);
                match convert_any_to_int(&value_bytes, format_code, is_motorola) {
                    1 | 2 => self.focalplane_units = 25.4,
                    3 => self.focalplane_units = 10.0,
                    4 => self.focalplane_units = 1.0,
                    5 => self.focalplane_units = 0.001,
                    _ => {}
                }
            }
            TAG_SUB_IFD => {
                if format_code == TAG_FMT_IFD {
                    self.report_exif_error(true, "Skip SUB IFD".to_string());
                }
            }
            TAG_MAKE => {
                let value_bytes = self.copy_pointer_bytes(value_pointer, byte_count);
                self.camera_make = Some(cut_at_nul(&value_bytes).to_vec());
            }
            TAG_MODEL => {
                let value_bytes = self.copy_pointer_bytes(value_pointer, byte_count);
                self.camera_model = Some(cut_at_nul(&value_bytes).to_vec());
            }
            TAG_MAKER_NOTE => {
                if !self.process_ifd_in_makernote(
                    value_pointer,
                    byte_count as i32,
                    offset_window,
                    displacement,
                ) {
                    return false;
                }
            }
            TAG_EXIF_IFD_POINTER | TAG_GPS_IFD_POINTER | TAG_INTEROP_IFD_POINTER
                if read_next_ifd =>
            {
                if byte_count == 0 {
                    self.report_empty_tag(tag_number, tag_table);
                    return false;
                }
                let sub_section_index = match tag_number {
                    TAG_EXIF_IFD_POINTER => {
                        self.sections_found |= FOUND_EXIF;
                        SECTION_EXIF
                    }
                    TAG_GPS_IFD_POINTER => {
                        self.sections_found |= FOUND_GPS;
                        SECTION_GPS
                    }
                    _ => {
                        self.sections_found |= FOUND_INTEROP;
                        SECTION_INTEROP
                    }
                };
                let offset_value = u64::from(self.read_pointer_u32(value_pointer));
                let Some(subdir_start) = offset_window.try_get_pointer(offset_value, 0) else {
                    self.report_warning_text("Illegal IFD Pointer");
                    return false;
                };
                if !self.process_ifd_in_jpeg(
                    subdir_start,
                    offset_window,
                    displacement,
                    sub_section_index,
                    tag_number,
                ) {
                    return false;
                }
            }
            _ => {}
        }
        true
    }

    /// `exif_process_user_comment()`: sets the comment, its length as
    /// php-src reports it, and its encoding.
    fn process_user_comment(&mut self, value_pointer: BytePointer, mut byte_count: i32) {
        let mut value_pointer = value_pointer;
        self.comment_encoding = None;
        if byte_count >= 8 {
            let header_bytes = self.copy_pointer_bytes(value_pointer, 8);
            if header_bytes == b"UNICODE\x00" {
                self.comment_encoding = Some(b"UNICODE".to_vec());
                value_pointer = value_pointer.move_forward(8);
                byte_count -= 8;
                let bom_bytes = self.copy_pointer_bytes(value_pointer, 2);
                let decode_name = if byte_count >= 2 && bom_bytes == b"\xFE\xFF" {
                    value_pointer = value_pointer.move_forward(2);
                    byte_count -= 2;
                    b"UCS-2BE".to_vec()
                } else if byte_count >= 2 && bom_bytes == b"\xFF\xFE" {
                    value_pointer = value_pointer.move_forward(2);
                    byte_count -= 2;
                    b"UCS-2LE".to_vec()
                } else if self.is_motorola() {
                    self.decode_unicode_motorola.clone()
                } else {
                    self.decode_unicode_intel.clone()
                };
                let source_bytes = self.copy_pointer_bytes(value_pointer, byte_count as u64);
                let encode_name = self.encode_unicode.clone();
                self.user_comment =
                    self.convert_comment_bytes(&source_bytes, &encode_name, &decode_name);
                return;
            } else if header_bytes == b"ASCII\x00\x00\x00" {
                self.comment_encoding = Some(b"ASCII".to_vec());
                value_pointer = value_pointer.move_forward(8);
                byte_count -= 8;
            } else if header_bytes == b"JIS\x00\x00\x00\x00\x00" {
                self.comment_encoding = Some(b"JIS".to_vec());
                value_pointer = value_pointer.move_forward(8);
                byte_count -= 8;
                let source_bytes = self.copy_pointer_bytes(value_pointer, byte_count as u64);
                let decode_name = if self.is_motorola() {
                    self.decode_jis_motorola.clone()
                } else {
                    self.decode_jis_intel.clone()
                };
                let encode_name = self.encode_jis.clone();
                self.user_comment =
                    self.convert_comment_bytes(&source_bytes, &encode_name, &decode_name);
                return;
            } else if header_bytes == [0u8; 8] {
                self.comment_encoding = Some(b"UNDEFINED".to_vec());
                value_pointer = value_pointer.move_forward(8);
                byte_count -= 8;
            }
        }
        // Olympus pads it with spaces: php-src cuts them off in the
        // file's buffer itself.
        if byte_count > 0 {
            let mut char_index = (byte_count - 1) as usize;
            while char_index != 0
                && self.read_pointer_byte(value_pointer.move_forward(char_index)) == b' '
            {
                let space_pointer = value_pointer.move_forward(char_index);
                if let Some(space_byte) = self
                    .buffer_items
                    .get_mut(space_pointer.buffer_index)
                    .and_then(|buffer_bytes| buffer_bytes.get_mut(space_pointer.byte_offset))
                {
                    *space_byte = 0;
                }
                char_index -= 1;
            }
        }
        let comment_bytes = self.copy_pointer_bytes(value_pointer, byte_count.max(0) as u64);
        self.user_comment = Some(cut_at_nul(&comment_bytes).to_vec());
    }

    /// The converted comment as `exif_iif_add_buffer()` will copy it
    /// (`UserCommentLength` bytes): mbstring's conversion, or else
    /// php-src's `exif_process_string_raw()` (the bytes and their NUL,
    /// or no comment for no bytes).
    fn convert_comment_bytes(
        &mut self,
        source_bytes: &[u8],
        encode_name: &[u8],
        decode_name: &[u8],
    ) -> Option<Vec<u8>> {
        if let Some(converted_bytes) = text_encoding::convert_with_names(
            self.native_context,
            source_bytes,
            encode_name,
            decode_name,
        ) {
            return Some(converted_bytes);
        }
        if source_bytes.is_empty() {
            return None;
        }
        let mut raw_bytes = source_bytes.to_vec();
        raw_bytes.push(0);
        Some(raw_bytes)
    }

    /// `exif_process_unicode()`: an XP field converted from UCS-2 (php-src
    /// would crash on an encoding mbstring doesn't know; the bytes are
    /// copied then).
    fn process_unicode_field(&mut self, value_bytes: &[u8]) -> Option<Vec<u8>> {
        let decode_name = if self.is_motorola() {
            self.decode_unicode_motorola.clone()
        } else {
            self.decode_unicode_intel.clone()
        };
        let encode_name = self.encode_unicode.clone();
        self.convert_comment_bytes(value_bytes, &encode_name, &decode_name)
    }

    /// `exif_process_IFD_in_MAKERNOTE()`.
    fn process_ifd_in_makernote(
        &mut self,
        value_pointer: BytePointer,
        value_length: i32,
        offset_window: &OffsetWindow,
        displacement: u64,
    ) -> bool {
        let id_bytes = self.copy_pointer_bytes(value_pointer, 32);
        let mut found_note = None;
        for maker_note in MAKER_NOTE_ITEMS {
            let camera_make = self.camera_make.as_deref();
            if camera_make != Some(maker_note.camera_make) {
                continue;
            }
            if let Some(id_string) = maker_note.id_string
                && value_length >= id_string.len() as i32
                && !compare_c_prefix(id_string, &id_bytes, id_string.len())
            {
                continue;
            }
            found_note = Some(maker_note);
            break;
        }
        let Some(maker_note) = found_note else {
            // An unknown maker's note is kept as a string.
            return true;
        };
        if value_length < 2 || maker_note.dir_offset >= value_length - 1 {
            self.report_exif_error(
                false,
                format!(
                    "IFD data too short: 0x{} offset 0x{}",
                    format_hex(i128::from(value_length), 4),
                    format_hex(i128::from(maker_note.dir_offset), 4)
                ),
            );
            return true;
        }
        let Some(note_table) = maker_note.tag_table else {
            // php-src doesn't parse this kind of note yet.
            return true;
        };
        let dir_start = value_pointer.move_forward(maker_note.dir_offset as usize);
        self.sections_found |= FOUND_MAKERNOTE;
        let old_motorola_intel = self.motorola_intel;
        match maker_note.byte_order {
            MakerByteOrder::ForceIntel => self.motorola_intel = 0,
            MakerByteOrder::ForceMotorola => self.motorola_intel = 1,
            MakerByteOrder::KeepCurrent => {}
        }
        let mut entry_count = self.read_pointer_u16(dir_start) as i32;
        if 2 + entry_count * 12 > value_length {
            self.report_exif_error(
                true,
                "Potentially invalid endianness, trying again with different endianness before imminent failure."
                    .to_string(),
            );
            self.motorola_intel = if self.motorola_intel == 0 { 1 } else { 0 };
            entry_count = self.read_pointer_u16(dir_start) as i32;
        }
        if 2 + entry_count * 12 > value_length {
            self.report_exif_error(
                false,
                format!(
                    "Illegal IFD size: 2 + 0x{}*12 = 0x{} > 0x{}",
                    format_hex(i128::from(entry_count), 4),
                    format_hex(i128::from(2 + entry_count * 12), 4),
                    format_hex(i128::from(value_length), 4)
                ),
            );
            return false;
        }
        if maker_note.dir_offset > value_length - (2 + entry_count * 12) {
            self.report_exif_error(
                false,
                format!(
                    "Illegal IFD size: 0x{} > 0x{}",
                    format_hex(i128::from(maker_note.dir_offset + 2 + entry_count * 12), 4),
                    format_hex(i128::from(value_length), 4)
                ),
            );
            return false;
        }
        let maker_window;
        let note_window = if maker_note.is_maker_offset {
            maker_window = OffsetWindow::create_window(
                value_pointer.buffer_index,
                value_pointer.byte_offset as i128,
                value_pointer.byte_offset,
                value_length as usize,
            );
            &maker_window
        } else {
            offset_window
        };
        for entry_index in 0..entry_count as usize {
            let dir_entry = dir_start.move_forward(2 + 12 * entry_index);
            if !self.process_ifd_tag(
                dir_entry,
                note_window,
                displacement,
                SECTION_MAKERNOTE,
                false,
                note_table,
            ) {
                return false;
            }
        }
        self.motorola_intel = old_motorola_intel;
        true
    }

    // ----- thumbnails -----

    /// `exif_thumbnail_extract()`: a thumbnail inside the offset window.
    fn extract_thumbnail(&mut self, offset_window: &OffsetWindow) {
        if self.thumbnail_state.thumbnail_bytes.is_some() {
            self.report_warning_text("Multiple possible thumbnails");
            return;
        }
        if !self.read_thumbnail {
            return;
        }
        let thumbnail_size = self.thumbnail_state.thumbnail_size;
        let thumbnail_offset = self.thumbnail_state.thumbnail_offset;
        if thumbnail_size >= 65536 || thumbnail_size == 0 || thumbnail_offset == 0 {
            self.report_warning_text("Illegal thumbnail size/offset");
            return;
        }
        let Some(thumbnail_pointer) =
            offset_window.try_get_pointer(thumbnail_offset, thumbnail_size)
        else {
            self.report_warning_text(EXIF_ERROR_THUMBEOF);
            return;
        };
        self.thumbnail_state.thumbnail_bytes =
            Some(self.copy_pointer_bytes(thumbnail_pointer, thumbnail_size));
        self.build_thumbnail();
    }

    /// `exif_thumbnail_in_file()`.
    fn is_thumbnail_in_file(&mut self) -> bool {
        let thumbnail_size = self.thumbnail_state.thumbnail_size;
        if thumbnail_size > self.file_size
            || self.thumbnail_state.thumbnail_offset > self.file_size - thumbnail_size
        {
            self.report_warning_text(EXIF_ERROR_THUMBEOF);
            return false;
        }
        true
    }

    /// Reads a TIFF file's thumbnail from the file: false when php-src's
    /// fallible allocation fails.
    fn read_tiff_thumbnail(&mut self) -> bool {
        if self.thumbnail_state.thumbnail_bytes.is_some() || !self.is_thumbnail_in_file() {
            return true;
        }
        let thumbnail_size = self.thumbnail_state.thumbnail_size;
        if !reserve_memory_room(thumbnail_size as usize) {
            return false;
        }
        self.file_stream
            .seek_to(self.thumbnail_state.thumbnail_offset);
        let mut thumbnail_bytes = vec![0u8; thumbnail_size as usize];
        let got_count = self.file_stream.read_looped(&mut thumbnail_bytes);
        if got_count as u64 != thumbnail_size {
            self.report_warning_text(EXIF_ERROR_THUMBEOF);
        } else {
            self.thumbnail_state.thumbnail_bytes = Some(thumbnail_bytes);
            self.build_thumbnail();
        }
        true
    }

    /// `exif_thumbnail_build()`: a TIFF thumbnail gets a TIFF header and
    /// the IFD of its tags in front.
    fn build_thumbnail(&mut self) {
        if !self.read_thumbnail
            || self.thumbnail_state.thumbnail_offset == 0
            || self.thumbnail_state.thumbnail_size == 0
        {
            return;
        }
        if has_pending_limit_error() {
            return;
        }
        if self.thumbnail_state.file_type != IMAGE_FILETYPE_TIFF_II
            && self.thumbnail_state.file_type != IMAGE_FILETYPE_TIFF_MM
        {
            return;
        }
        let is_motorola = self.is_motorola();
        let entry_items = &self.section_lists[SECTION_THUMBNAIL];
        let entry_count = entry_items.len();
        let mut new_size = (8 + 2 + entry_count * 12 + 4) as u64;
        let mut new_value = new_size;
        let entry_byte_count = |tag_entry: &TagEntry| -> i32 {
            (BYTES_PER_FORMAT
                .get(tag_entry.format_code as usize)
                .copied()
                .unwrap_or(0) as u32)
                .wrapping_mul(tag_entry.value_length) as i32
        };
        for tag_entry in entry_items {
            let byte_count = entry_byte_count(tag_entry);
            if byte_count > 4 {
                new_size += byte_count as u64;
            }
        }
        let new_move = new_size;
        let old_bytes = self
            .thumbnail_state
            .thumbnail_bytes
            .take()
            .unwrap_or_default();
        reserve_required_room(old_bytes.len().saturating_add(new_size as usize));
        let mut new_bytes = vec![0u8; new_size as usize];
        new_bytes.extend_from_slice(&old_bytes);
        if is_motorola {
            new_bytes[..8].copy_from_slice(b"MM\x00\x2a\x00\x00\x00\x08");
        } else {
            new_bytes[..8].copy_from_slice(b"II\x2a\x00\x08\x00\x00\x00");
        }
        write_ifd_u16(&mut new_bytes[8..], entry_count as u32, is_motorola);
        let mut entry_position = 10usize;
        for tag_entry in entry_items {
            let byte_count = entry_byte_count(tag_entry);
            let entry_bytes = &mut new_bytes[entry_position..entry_position + 12];
            if tag_entry.tag_number == TAG_STRIP_OFFSETS
                || tag_entry.tag_number == TAG_JPEG_INTERCHANGE_FORMAT
            {
                write_ifd_u16(&mut entry_bytes[0..], tag_entry.tag_number, is_motorola);
                write_ifd_u16(&mut entry_bytes[2..], TAG_FMT_ULONG, is_motorola);
                write_ifd_u32(&mut entry_bytes[4..], 1, is_motorola);
                write_ifd_u32(&mut entry_bytes[8..], new_move as u32, is_motorola);
            } else {
                write_ifd_u16(&mut entry_bytes[0..], tag_entry.tag_number, is_motorola);
                write_ifd_u16(&mut entry_bytes[2..], tag_entry.format_code, is_motorola);
                write_ifd_u32(&mut entry_bytes[4..], tag_entry.value_length, is_motorola);
                let value_bytes = make_ifd_value(tag_entry, is_motorola);
                if byte_count <= 4 {
                    entry_bytes[8..12].copy_from_slice(&value_bytes[..4]);
                } else {
                    write_ifd_u32(&mut entry_bytes[8..], new_value as u32, is_motorola);
                    let copy_count = byte_count as usize;
                    let target_start = new_value as usize;
                    if let Some(target_bytes) =
                        new_bytes.get_mut(target_start..target_start + copy_count)
                    {
                        let source_count = copy_count.min(value_bytes.len());
                        target_bytes[..source_count].copy_from_slice(&value_bytes[..source_count]);
                    }
                    new_value += byte_count as u64;
                }
            }
            entry_position += 12;
        }
        self.thumbnail_state.thumbnail_size += new_size;
        self.thumbnail_state.thumbnail_bytes = Some(new_bytes);
    }

    /// `exif_scan_thumbnail()`: the size of a JPEG thumbnail from its SOF.
    fn scan_thumbnail(&mut self) -> bool {
        let thumbnail_size = self.thumbnail_state.thumbnail_size;
        let Some(thumbnail_bytes) = self.thumbnail_state.thumbnail_bytes.as_deref() else {
            return false;
        };
        if thumbnail_size < 4 {
            return false;
        }
        let read_byte = |byte_position: u64| -> u8 {
            thumbnail_bytes
                .get(usize::try_from(byte_position).unwrap_or(usize::MAX))
                .copied()
                .unwrap_or(0)
        };
        if read_byte(0) != 0xFF || read_byte(1) != 0xD8 || read_byte(2) != 0xFF {
            if self.thumbnail_state.thumbnail_width == 0
                && self.thumbnail_state.thumbnail_height == 0
            {
                self.report_warning_text("Thumbnail is not a JPEG image");
            }
            return false;
        }
        let mut section_length: u64 = 2;
        let mut byte_position: u64 = 0;
        loop {
            byte_position = byte_position.wrapping_add(section_length);
            if byte_position >= thumbnail_size {
                return false;
            }
            let mut current_byte = read_byte(byte_position);
            byte_position += 1;
            if byte_position >= thumbnail_size {
                return false;
            }
            if current_byte != 0xFF {
                return false;
            }
            let mut fill_count: i32 = 8;
            loop {
                current_byte = read_byte(byte_position);
                byte_position += 1;
                if current_byte != 0xFF {
                    break;
                }
                let has_room = fill_count != 0;
                fill_count -= 1;
                if !has_room {
                    break;
                }
                if byte_position + 3 >= thumbnail_size {
                    return false;
                }
            }
            if current_byte == 0xFF {
                return false;
            }
            let marker_code = i32::from(current_byte);
            if byte_position >= thumbnail_size {
                return false;
            }
            section_length = (u64::from(read_byte(byte_position)) << 8)
                | u64::from(read_byte(byte_position + 1));
            if section_length > thumbnail_size || byte_position >= thumbnail_size - section_length {
                return false;
            }
            match marker_code {
                M_SOF0..=M_SOF15 if !matches!(marker_code, M_DHT | M_JPG_MARKER | M_DAC) => {
                    if section_length < 8 || thumbnail_size.wrapping_sub(8) < byte_position {
                        return false;
                    }
                    let thumbnail_height = (u64::from(read_byte(byte_position + 3)) << 8)
                        | u64::from(read_byte(byte_position + 4));
                    let thumbnail_width = (u64::from(read_byte(byte_position + 5)) << 8)
                        | u64::from(read_byte(byte_position + 6));
                    self.thumbnail_state.thumbnail_height = thumbnail_height;
                    self.thumbnail_state.thumbnail_width = thumbnail_width;
                    return true;
                }
                M_SOS | M_EOI => {
                    self.report_warning_text("Could not compute size of thumbnail");
                    return false;
                }
                _ => {}
            }
        }
    }

    // ----- TIFF -----

    /// `exif_process_IFD_in_TIFF()`: the limits, then the IFD.
    fn process_ifd_in_tiff(&mut self, dir_offset: u64, section_index: usize) -> bool {
        let previous_count = self.ifd_count;
        self.ifd_count += 1;
        if previous_count > MAX_IFD_TAGS {
            return false;
        }
        if self.nesting_level > MAX_IFD_NESTING_LEVEL {
            return false;
        }
        if has_pending_limit_error() {
            return false;
        }
        self.nesting_level += 1;
        let tiff_result = self.process_ifd_in_tiff_body(dir_offset, section_index);
        self.nesting_level -= 1;
        tiff_result
    }

    /// `exif_process_IFD_in_TIFF_impl()`.
    fn process_ifd_in_tiff_body(&mut self, dir_offset: u64, section_index: usize) -> bool {
        let tag_table = find_section_table(section_index);
        let file_size = self.file_size;
        if !(file_size >= 2 && file_size - 2 >= dir_offset) {
            self.report_exif_error(
                false,
                format!(
                    "Error in TIFF: filesize(x{}) less than start of IFD dir(x{})",
                    format_hex(i128::from(file_size), 4),
                    format_hex(i128::from(dir_offset) + 2, 4)
                ),
            );
            return false;
        }
        let section_number = self.add_file_section(vec![0u8; 2]);
        self.file_stream.seek_to(dir_offset);
        if self
            .file_stream
            .read_looped(&mut self.buffer_items[section_number][..2])
            != 2
        {
            return false;
        }
        let is_motorola = self.is_motorola();
        let entry_count = read_slice_u16(&self.buffer_items[section_number], is_motorola) as u64;
        let dir_size = 2 + 12 * entry_count + 4;
        if !(file_size >= dir_size && file_size - dir_size >= dir_offset) {
            self.report_exif_error(
                false,
                format!(
                    "Error in TIFF: filesize(x{}) less than size of IFD dir(x{})",
                    format_hex(i128::from(file_size), 4),
                    format_hex(i128::from(dir_offset) + i128::from(dir_size), 4)
                ),
            );
            return false;
        }
        if !reserve_memory_room(dir_size as usize) {
            return false;
        }
        self.buffer_items[section_number].resize(dir_size as usize, 0);
        let got_count = {
            let (file_stream, buffer_items) = (&mut self.file_stream, &mut self.buffer_items);
            file_stream.read_looped(&mut buffer_items[section_number][2..])
        };
        if got_count as u64 != dir_size - 2 {
            return false;
        }
        let next_offset = u64::from(read_slice_u32(
            &self.buffer_items[section_number][(dir_size - 4) as usize..],
            is_motorola,
        ));
        let mut ifd_size = dir_size;
        let mut entry_value: u64 = 0;
        for entry_index in 0..entry_count {
            let entry_bytes =
                get_slice_tail(&self.buffer_items[section_number], 2 + entry_index * 12).to_vec();
            let entry_tag = read_slice_u16(&entry_bytes, is_motorola);
            let mut entry_type = read_slice_u16(&entry_bytes[2..], is_motorola);
            if entry_type > NUM_FORMATS {
                let tag_name = find_debug_tag_name(entry_tag, tag_table);
                self.report_exif_error(
                    true,
                    format!(
                        "Read from TIFF: tag(0x{},{tag_name:>12}): Illegal format code 0x{}, switching to BYTE",
                        format_hex(i128::from(entry_tag), 4),
                        format_hex(i128::from(entry_type), 4)
                    ),
                );
                entry_type = TAG_FMT_BYTE;
            }
            let entry_length = u64::from(
                read_slice_u32(&entry_bytes[4..], is_motorola)
                    .wrapping_mul(BYTES_PER_FORMAT[entry_type as usize] as u32),
            );
            if entry_length <= 4 {
                match entry_type {
                    TAG_FMT_USHORT => {
                        entry_value = u64::from(read_slice_u16(&entry_bytes[8..], is_motorola))
                    }
                    TAG_FMT_SSHORT => {
                        entry_value =
                            i64::from(read_slice_u16(&entry_bytes[8..], is_motorola) as u16 as i16)
                                as u64;
                    }
                    TAG_FMT_ULONG | TAG_FMT_SLONG => {
                        entry_value = u64::from(read_slice_u32(&entry_bytes[8..], is_motorola));
                    }
                    _ => {}
                }
                match entry_tag {
                    TAG_IMAGEWIDTH | TAG_COMP_IMAGE_WIDTH => self.image_width = entry_value as i32,
                    TAG_IMAGEHEIGHT | TAG_COMP_IMAGE_HEIGHT => {
                        self.image_height = entry_value as i32
                    }
                    TAG_PHOTOMETRIC_INTERPRETATION => match entry_value {
                        0 | 1 | 4 => self.is_color = 0,
                        2 | 3 | 5 | 6 | 8 => self.is_color = 1,
                        _ => {}
                    },
                    _ => {}
                }
            } else {
                let entry_offset = u64::from(read_slice_u32(&entry_bytes[8..], is_motorola));
                if entry_offset + entry_length > dir_offset + ifd_size
                    && entry_offset == dir_offset + ifd_size
                {
                    ifd_size = entry_offset + entry_length - dir_offset;
                }
            }
        }
        let section_size = self.buffer_items[section_number].len() as u64;
        if !(file_size >= section_size && file_size - section_size >= dir_offset) {
            self.report_exif_error(
                false,
                format!(
                    "Error in TIFF: filesize(x{}) less than size of IFD(x{})",
                    format_hex(i128::from(file_size), 4),
                    format_hex(i128::from(dir_offset) + i128::from(section_size), 4)
                ),
            );
            return false;
        }
        if ifd_size > dir_size {
            if file_size < ifd_size || dir_offset > file_size - ifd_size {
                self.report_exif_error(
                    false,
                    format!(
                        "Error in TIFF: filesize(x{}) less than size of IFD(x{} + x{})",
                        format_hex(i128::from(file_size), 4),
                        format_hex(i128::from(dir_offset), 4),
                        format_hex(i128::from(ifd_size), 4)
                    ),
                );
                return false;
            }
            if !reserve_memory_room(ifd_size as usize) {
                return false;
            }
            self.buffer_items[section_number].resize(ifd_size as usize, 0);
            let (file_stream, buffer_items) = (&mut self.file_stream, &mut self.buffer_items);
            file_stream.read_looped(&mut buffer_items[section_number][dir_size as usize..]);
        }
        for entry_index in 0..entry_count {
            let dir_entry = BytePointer {
                buffer_index: section_number,
                byte_offset: (2 + entry_index * 12) as usize,
            };
            let entry_tag = self.read_pointer_u16(dir_entry);
            if matches!(
                entry_tag,
                TAG_EXIF_IFD_POINTER | TAG_INTEROP_IFD_POINTER | TAG_GPS_IFD_POINTER | TAG_SUB_IFD
            ) {
                let (found_bit, sub_section_index) = match entry_tag {
                    TAG_EXIF_IFD_POINTER => (FOUND_EXIF, SECTION_EXIF),
                    TAG_GPS_IFD_POINTER => (FOUND_GPS, SECTION_GPS),
                    TAG_INTEROP_IFD_POINTER => (FOUND_INTEROP, SECTION_INTEROP),
                    _ => (FOUND_THUMBNAIL, SECTION_THUMBNAIL),
                };
                self.sections_found |= found_bit;
                let entry_offset = u64::from(self.read_pointer_u32(dir_entry.move_forward(8)));
                self.process_ifd_in_tiff(entry_offset, sub_section_index);
                if section_index != SECTION_THUMBNAIL
                    && entry_tag == TAG_SUB_IFD
                    && self.thumbnail_state.file_type != IMAGE_FILETYPE_UNKNOWN
                    && self.thumbnail_state.thumbnail_size != 0
                    && self.thumbnail_state.thumbnail_offset != 0
                    && self.read_thumbnail
                    && !self.read_tiff_thumbnail()
                {
                    return false;
                }
            } else {
                let offset_window = OffsetWindow::create_window(
                    section_number,
                    -i128::from(dir_offset),
                    0,
                    ifd_size as usize,
                );
                if !self.process_ifd_tag(
                    dir_entry,
                    &offset_window,
                    0,
                    section_index,
                    false,
                    tag_table,
                ) {
                    return false;
                }
            }
        }
        if next_offset != 0 && section_index != SECTION_THUMBNAIL {
            self.process_ifd_in_tiff(next_offset, SECTION_THUMBNAIL);
            if self.thumbnail_state.thumbnail_offset != 0
                && self.thumbnail_state.thumbnail_size != 0
                && self.read_thumbnail
                && !self.read_tiff_thumbnail()
            {
                return false;
            }
        }
        true
    }

    // ----- HEIF -----

    /// `exif_scan_HEIF_header()`: finds the Exif item through the `meta`
    /// box and reads it as an APP1 section.
    fn scan_heif_header(&mut self, header_buffer: &mut [u8; 16]) -> bool {
        let file_size = self.file_size;
        let mut box_offset = u64::from(read_slice_u32(&header_buffer[..], true));
        let mut scan_result = false;
        while file_size - 16 > box_offset {
            self.file_stream.seek_to(box_offset);
            if self.file_stream.read_looped(&mut header_buffer[..]) != 16 {
                break;
            }
            let (header_size, box_size, box_type) = parse_isobmff_box(&header_buffer[..]);
            if box_size < header_size {
                break;
            }
            if box_type == *b"meta" {
                let mut box_limit = box_size - header_size;
                if box_limit < 36 || box_limit > file_size {
                    break;
                }
                let mut meta_bytes = vec![0u8; box_limit as usize];
                let remain_count = (16 - header_size) as usize;
                meta_bytes[..remain_count]
                    .copy_from_slice(&header_buffer[header_size as usize..16]);
                let mut item_position = (0u32, 0u32);
                let wanted_count = box_limit as usize - remain_count;
                if self
                    .file_stream
                    .read_looped(&mut meta_bytes[remain_count..])
                    == wanted_count
                {
                    item_position = parse_isobmff_meta(&meta_bytes);
                }
                let (item_offset, item_size) =
                    (u64::from(item_position.0), u64::from(item_position.1));
                if item_size >= 2 && item_size < file_size && file_size - item_size >= item_offset {
                    self.file_stream.seek_to(item_offset + 2);
                    box_limit = item_size - 2;
                    let mut exif_bytes = vec![0u8; box_limit as usize];
                    if self.file_stream.read_looped(&mut exif_bytes) as u64 == box_limit {
                        let buffer_index = self.add_file_section(exif_bytes);
                        self.process_app1_section(
                            BytePointer {
                                buffer_index,
                                byte_offset: 0,
                            },
                            box_limit,
                            item_offset + 2,
                        );
                        scan_result = true;
                    }
                }
                break;
            }
            let Some(next_offset) = box_offset.checked_add(box_size) else {
                break;
            };
            box_offset = next_offset;
        }
        scan_result
    }
}

/// A section's buffer, holding as much memory as php-src's `emalloc()`
/// takes for it (whole 8-byte slots), so `memory_limit` stops a file of
/// many tiny sections where php-src's stops.
fn create_section_buffer(section_length: usize) -> Vec<u8> {
    let mut section_bytes = Vec::with_capacity(section_length.div_ceil(8).max(1) * 8);
    section_bytes.resize(section_length, 0);
    section_bytes
}

/// `php_ifd_set16u()`.
fn write_ifd_u16(target_bytes: &mut [u8], word_value: u32, is_motorola: bool) {
    let word_bytes = if is_motorola {
        (word_value as u16).to_be_bytes()
    } else {
        (word_value as u16).to_le_bytes()
    };
    if let Some(target_slice) = target_bytes.get_mut(..2) {
        target_slice.copy_from_slice(&word_bytes);
    }
}

/// `php_ifd_set32u()`.
fn write_ifd_u32(target_bytes: &mut [u8], word_value: u32, is_motorola: bool) {
    let word_bytes = if is_motorola {
        word_value.to_be_bytes()
    } else {
        word_value.to_le_bytes()
    };
    if let Some(target_slice) = target_bytes.get_mut(..4) {
        target_slice.copy_from_slice(&word_bytes);
    }
}

/// `exif_ifd_make_value()`: an entry's value as IFD bytes (at least 4).
fn make_ifd_value(tag_entry: &TagEntry, is_motorola: bool) -> Vec<u8> {
    let item_size = BYTES_PER_FORMAT
        .get(tag_entry.format_code as usize)
        .copied()
        .unwrap_or(0);
    let byte_count = (item_size * u64::from(tag_entry.value_length)) as usize;
    let mut value_bytes = vec![0u8; byte_count.max(4)];
    if tag_entry.value_length == 0 {
        return value_bytes;
    }
    let format_code = tag_entry.format_code;
    let is_text = format_code == TAG_FMT_UNDEFINED
        || format_code == TAG_FMT_STRING
        || (byte_count > 1 && (format_code == TAG_FMT_BYTE || format_code == TAG_FMT_SBYTE));
    if is_text || format_code == TAG_FMT_BYTE || format_code == TAG_FMT_SBYTE {
        if let EntryValue::ByteText(text_bytes) = &tag_entry.entry_value {
            let copy_count = byte_count.min(text_bytes.len());
            value_bytes[..copy_count].copy_from_slice(&text_bytes[..copy_count]);
        }
        return value_bytes;
    }
    let word_items: Vec<ValueWord> = match &tag_entry.entry_value {
        EntryValue::NumberWord(value_word) => vec![*value_word],
        EntryValue::NumberList(word_items) => word_items.clone(),
        _ => Vec::new(),
    };
    let mut write_position = 0usize;
    for value_word in word_items.iter().take(tag_entry.value_length as usize) {
        let target_bytes = &mut value_bytes[write_position..];
        match format_code {
            TAG_FMT_USHORT | TAG_FMT_SSHORT => {
                write_ifd_u16(target_bytes, *value_word as u32, is_motorola);
                write_position += 2;
            }
            TAG_FMT_ULONG | TAG_FMT_SLONG => {
                write_ifd_u32(target_bytes, *value_word as u32, is_motorola);
                write_position += 4;
            }
            TAG_FMT_URATIONAL | TAG_FMT_SRATIONAL => {
                write_ifd_u32(target_bytes, *value_word as u32, is_motorola);
                write_ifd_u32(
                    get_slice_tail_mut(target_bytes, 4),
                    (*value_word >> 32) as u32,
                    is_motorola,
                );
                write_position += 8;
            }
            TAG_FMT_SINGLE => {
                if let Some(target_slice) = target_bytes.get_mut(..4) {
                    target_slice.copy_from_slice(&(*value_word as u32).to_le_bytes());
                }
                write_position += 4;
            }
            TAG_FMT_DOUBLE => {
                if let Some(target_slice) = target_bytes.get_mut(..8) {
                    target_slice.copy_from_slice(&value_word.to_le_bytes());
                }
                write_position += 8;
            }
            _ => {}
        }
        if write_position > value_bytes.len() {
            break;
        }
    }
    value_bytes
}

fn get_slice_tail_mut(source_bytes: &mut [u8], start_index: usize) -> &mut [u8] {
    let start_index = start_index.min(source_bytes.len());
    &mut source_bytes[start_index..]
}

/// `exif_isobmff_parse_box()`: the header's size, the box's size and its
/// type.
fn parse_isobmff_box(box_bytes: &[u8]) -> (u64, u64, [u8; 4]) {
    let box_size = u64::from(read_slice_u32(box_bytes, true));
    let mut box_type = [0u8; 4];
    for (type_index, type_byte) in box_type.iter_mut().enumerate() {
        *type_byte = box_bytes.get(4 + type_index).copied().unwrap_or(0);
    }
    if box_size != 1 {
        return (8, box_size, box_type);
    }
    (
        16,
        read_slice_u64(get_slice_tail(box_bytes, 8), true),
        box_type,
    )
}

/// `exif_isobmff_parse_meta()`: the offset and size of the Exif item,
/// (0, 0) when not found.
#[allow(unused_assignments)]
fn parse_isobmff_meta(meta_bytes: &[u8]) -> (u32, u32) {
    let end_position = meta_bytes.len() as i64;
    let mut item_position = (0u32, 0u32);
    let mut exif_id: i64 = -1;
    let mut box_offset: i64 = 4;
    let find_bytes_at =
        |byte_position: i64| -> &[u8] { get_slice_tail(meta_bytes, byte_position.max(0) as u64) };
    while box_offset < end_position - 16 {
        let (header_size, box_size, box_type) = parse_isobmff_box(find_bytes_at(box_offset));
        if box_size < header_size {
            return item_position;
        }
        let mut cursor_position = box_offset;
        let mut remain_count = (end_position - cursor_position) as u64;
        // php-src's ADVANCE(n): fails (returns) when fewer bytes remain.
        macro_rules! advance_cursor {
            ($advance_count:expr) => {{
                let advance_count: u64 = $advance_count;
                if remain_count < advance_count {
                    return item_position;
                }
                remain_count -= advance_count;
                cursor_position += advance_count as i64;
            }};
        }
        if box_type == *b"iinf" {
            advance_cursor!(header_size + 4);
            let box_version = find_bytes_at(cursor_position - 4)
                .first()
                .copied()
                .unwrap_or(0);
            let item_count: i64 = if box_version < 2 {
                advance_cursor!(2);
                i64::from(read_slice_u16(find_bytes_at(cursor_position - 2), true))
            } else {
                advance_cursor!(4);
                i64::from(read_slice_u32(find_bytes_at(cursor_position - 4), true) as i32)
            };
            let mut item_index = 0;
            while item_index < item_count && cursor_position < end_position - 20 {
                let (item_header_size, item_size, _) =
                    parse_isobmff_box(find_bytes_at(cursor_position));
                if item_size < item_header_size {
                    return item_position;
                }
                if remain_count < item_header_size + 12 {
                    return item_position;
                }
                let name_bytes = find_bytes_at(cursor_position + item_header_size as i64 + 8);
                if name_bytes.get(..4) == Some(b"Exif") {
                    exif_id = i64::from(read_slice_u16(
                        find_bytes_at(cursor_position + item_header_size as i64 + 4),
                        true,
                    ));
                    break;
                }
                advance_cursor!(item_size);
                item_index += 1;
            }
            if exif_id < 0 {
                break;
            }
        } else if box_type == *b"iloc" {
            advance_cursor!(header_size + 6);
            let box_version = find_bytes_at(cursor_position - 6)
                .first()
                .copied()
                .unwrap_or(0);
            let item_count: i64 = if box_version < 2 {
                advance_cursor!(2);
                i64::from(read_slice_u16(find_bytes_at(cursor_position - 2), true))
            } else {
                advance_cursor!(4);
                i64::from(read_slice_u32(find_bytes_at(cursor_position - 4), true) as i32)
            };
            let mut item_index = 0;
            while item_index < item_count && cursor_position < end_position - 16 {
                let entry_bytes = find_bytes_at(cursor_position);
                if i64::from(read_slice_u16(entry_bytes, true)) == exif_id {
                    item_position = (
                        read_slice_u32(get_slice_tail(entry_bytes, 8), true),
                        read_slice_u32(get_slice_tail(entry_bytes, 12), true),
                    );
                    break;
                }
                item_index += 1;
                cursor_position += 16;
            }
            break;
        }
        if (end_position - 16 - box_offset) as u64 <= box_size {
            break;
        }
        box_offset += box_size as i64;
    }
    item_position
}

/// php's `spprintf()` `%.<precision>F` (with a minimum width): fixed
/// notation, correctly rounded, "inf" and "nan" (with no sign) as its
/// formatter writes them, and no sign for a negative zero.
fn format_fixed_float(float_value: f64, float_precision: usize, minimum_width: usize) -> String {
    let float_text = if float_value.is_nan() {
        "nan".to_string()
    } else if float_value.is_infinite() {
        "inf".to_string()
    } else if float_value == 0.0 {
        format!("{:.float_precision$}", 0.0f64)
    } else {
        format!("{float_value:.float_precision$}")
    };
    format!("{float_text:>minimum_width$}")
}
