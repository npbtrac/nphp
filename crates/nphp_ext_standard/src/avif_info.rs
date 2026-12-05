//! AVIF and HEIF features (width, height, bit depth, channels), ported
//! from libavifinfo as php-src bundles it (`ext/standard/libavifinfo`,
//! Copyright (c) 2021, Alliance for Open Media, BSD 2-Clause), read
//! through php-src's stream callbacks (`php_avif_stream_read()` and
//! `php_avif_stream_skip()` in `image.c`).

use crate::image_size::ImageStream;

/// libavifinfo's `AvifInfoInternalStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParseStatus {
    Found,
    NotFound,
    Truncated,
    Aborted,
    Invalid,
}

const AVIFINFO_MAX_SIZE: u32 = u32::MAX;
const AVIFINFO_MAX_NUM_BOXES: u32 = 4096;
const AVIFINFO_MAX_VALUE: u32 = u8::MAX as u32;
const AVIFINFO_MAX_TILES: usize = 16;
const AVIFINFO_MAX_PROPS: usize = 32;
const AVIFINFO_MAX_FEATURES: usize = 8;
const AVIFINFO_MAX_NUM_READ_BYTES: usize = 64;

/// `AvifInfoFeatures`: what `getimagesize()` reports.
#[derive(Debug, Default, Clone, Copy)]
pub struct AvifFeatures {
    pub image_width: u32,
    pub image_height: u32,
    pub bit_depth: u32,
    pub channel_count: u32,
    has_gain_map: bool,
    gain_map_item_id: u8,
    primary_id_location: u64,
    primary_id_bytes: u8,
}

/// The php-src stream callbacks: a read of more than the buffer, or past
/// the end, fails this and every later call.
struct AvifStream<'stream, 'source> {
    image_stream: Option<&'stream mut ImageStream<'source>>,
    read_buffer: [u8; AVIFINFO_MAX_NUM_READ_BYTES],
    read_byte_count: u64,
}

impl AvifStream<'_, '_> {
    /// `AvifInfoInternalRead()`: `byte_count` bytes into the buffer.
    fn read_bytes(&mut self, byte_count: usize) -> Result<&[u8], ParseStatus> {
        let Some(image_stream) = self.image_stream.as_deref_mut() else {
            return Err(ParseStatus::Truncated);
        };
        let target_slice = &mut self.read_buffer[..byte_count];
        if image_stream.read_into(target_slice) != byte_count {
            self.image_stream = None;
            return Err(ParseStatus::Truncated);
        }
        self.read_byte_count += byte_count as u64;
        Ok(&self.read_buffer[..byte_count])
    }

    /// `AvifInfoInternalSkip()`.
    fn skip_bytes(&mut self, byte_count: u32) -> ParseStatus {
        if byte_count > 0 {
            if let Some(image_stream) = self.image_stream.as_deref_mut()
                && !image_stream.seek_relative(i64::from(byte_count))
            {
                self.image_stream = None;
            }
            self.read_byte_count += u64::from(byte_count);
        }
        ParseStatus::Found
    }
}

fn read_big_endian(input_bytes: &[u8], byte_count: usize) -> u32 {
    input_bytes[..byte_count]
        .iter()
        .fold(0u32, |value_sum, input_byte| {
            (value_sum << 8) | u32::from(*input_byte)
        })
}

#[derive(Default, Clone, Copy)]
struct TileLink {
    tile_item_id: u8,
    parent_item_id: u8,
    dimg_index: u8,
}

#[derive(Default, Clone, Copy)]
struct PropLink {
    property_index: u8,
    item_id: u8,
}

#[derive(Default, Clone, Copy)]
struct DimensionProp {
    property_index: u8,
    image_width: u32,
    image_height: u32,
}

#[derive(Default, Clone, Copy)]
struct ChannelProp {
    property_index: u8,
    bit_depth: u8,
    channel_count: u8,
}

/// `AvifInfoInternalFeatures`.
#[derive(Default)]
struct InternalFeatures {
    has_primary_item: bool,
    has_alpha: bool,
    gain_map_property_index: u8,
    primary_item_id: u8,
    primary_features: AvifFeatures,
    was_data_skipped: bool,
    tone_mapped_item_id: u8,
    is_iinf_parsed: bool,
    is_iref_parsed: bool,
    tile_items: Vec<TileLink>,
    prop_items: Vec<PropLink>,
    dimension_items: Vec<DimensionProp>,
    channel_items: Vec<ChannelProp>,
}

macro_rules! check_found {
    ($status_value:expr) => {
        match $status_value {
            ParseStatus::Found => {}
            other_status => return other_status,
        }
    };
}

macro_rules! check_not_found {
    ($status_value:expr) => {
        match $status_value {
            ParseStatus::NotFound => {}
            other_status => return other_status,
        }
    };
}

macro_rules! check_condition {
    ($condition_value:expr, $status_value:expr) => {
        if !$condition_value {
            return $status_value;
        }
    };
}

macro_rules! read_or_return {
    ($avif_stream:expr, $byte_count:expr) => {
        match $avif_stream.read_bytes($byte_count) {
            Ok(read_slice) => read_slice,
            Err(read_status) => return read_status,
        }
    };
}

/// `AvifInfoInternalGetItemFeatures()`.
fn find_item_features(
    internal_features: &mut InternalFeatures,
    target_item_id: u32,
    tile_depth: u32,
) -> ParseStatus {
    for prop_index in 0..internal_features.prop_items.len() {
        let prop_link = internal_features.prop_items[prop_index];
        if u32::from(prop_link.item_id) != target_item_id {
            continue;
        }
        let property_index = prop_link.property_index;
        let primary_features = &mut internal_features.primary_features;
        if target_item_id == u32::from(internal_features.primary_item_id)
            && (primary_features.image_width == 0 || primary_features.image_height == 0)
            && let Some(dimension_prop) = internal_features
                .dimension_items
                .iter()
                .find(|dimension_prop| dimension_prop.property_index == property_index)
        {
            primary_features.image_width = dimension_prop.image_width;
            primary_features.image_height = dimension_prop.image_height;
            if primary_features.bit_depth != 0 && primary_features.channel_count != 0 {
                return ParseStatus::Found;
            }
        }
        if (primary_features.bit_depth == 0 || primary_features.channel_count == 0)
            && let Some(channel_prop) = internal_features
                .channel_items
                .iter()
                .find(|channel_prop| channel_prop.property_index == property_index)
        {
            primary_features.bit_depth = u32::from(channel_prop.bit_depth);
            primary_features.channel_count = u32::from(channel_prop.channel_count);
            if primary_features.image_width != 0 && primary_features.image_height != 0 {
                return ParseStatus::Found;
            }
        }
    }
    if tile_depth < 3 {
        for tile_index in 0..internal_features.tile_items.len() {
            let tile_link = internal_features.tile_items[tile_index];
            if u32::from(tile_link.parent_item_id) != target_item_id {
                continue;
            }
            check_not_found!(find_item_features(
                internal_features,
                u32::from(tile_link.tile_item_id),
                tile_depth + 1
            ));
        }
    }
    ParseStatus::NotFound
}

/// `AvifInfoInternalGetPrimaryItemFeatures()`.
fn find_primary_features(internal_features: &mut InternalFeatures) -> ParseStatus {
    check_condition!(internal_features.has_primary_item, ParseStatus::NotFound);
    check_condition!(
        !internal_features.dimension_items.is_empty()
            && !internal_features.channel_items.is_empty(),
        ParseStatus::NotFound
    );
    if internal_features.tone_mapped_item_id != 0
        && let Some(tile_link) = internal_features.tile_items.iter().find(|tile_link| {
            tile_link.parent_item_id == internal_features.tone_mapped_item_id
                && tile_link.dimg_index == 1
        })
    {
        internal_features.primary_features.has_gain_map = true;
        internal_features.primary_features.gain_map_item_id = tile_link.tile_item_id;
    }
    if !internal_features.primary_features.has_gain_map
        && internal_features.gain_map_property_index > 0
        && let Some(prop_link) = internal_features
            .prop_items
            .iter()
            .find(|prop_link| prop_link.property_index == internal_features.gain_map_property_index)
    {
        internal_features.primary_features.has_gain_map = true;
        internal_features.primary_features.gain_map_item_id = prop_link.item_id;
    }
    if !internal_features.primary_features.has_gain_map
        && (!internal_features.is_iinf_parsed
            || (internal_features.tone_mapped_item_id != 0 && !internal_features.is_iref_parsed))
    {
        return ParseStatus::NotFound;
    }
    let primary_item_id = u32::from(internal_features.primary_item_id);
    check_found!(find_item_features(internal_features, primary_item_id, 0));
    if internal_features.has_alpha {
        internal_features.primary_features.channel_count += 1;
    }
    ParseStatus::Found
}

/// `AvifInfoInternalBox`.
#[derive(Default)]
struct BoxHeader {
    box_size: u32,
    box_type: [u8; 4],
    box_version: u32,
    box_flags: u32,
    content_size: u32,
}

/// `AvifInfoInternalParseBox()`.
fn parse_box(
    nesting_level: u32,
    avif_stream: &mut AvifStream,
    remaining_count: u32,
    parsed_box_count: &mut u32,
    box_header: &mut BoxHeader,
) -> ParseStatus {
    let mut header_size: u32 = 8;
    check_condition!(header_size <= remaining_count, ParseStatus::Invalid);
    let header_bytes = read_or_return!(avif_stream, 8);
    box_header.box_size = read_big_endian(header_bytes, 4);
    box_header.box_type.copy_from_slice(&header_bytes[4..8]);
    if box_header.box_size == 1 {
        header_size += 8;
        check_condition!(header_size <= remaining_count, ParseStatus::Invalid);
        let size_bytes = read_or_return!(avif_stream, 8);
        check_condition!(read_big_endian(size_bytes, 4) == 0, ParseStatus::Aborted);
        box_header.box_size = read_big_endian(&size_bytes[4..], 4);
    } else if box_header.box_size == 0 {
        check_condition!(nesting_level == 0, ParseStatus::Invalid);
        box_header.box_size = remaining_count;
    }
    check_condition!(box_header.box_size >= header_size, ParseStatus::Invalid);
    check_condition!(box_header.box_size <= remaining_count, ParseStatus::Invalid);
    let box_type = box_header.box_type;
    let has_full_header = matches!(
        &box_type,
        b"meta" | b"pitm" | b"ipma" | b"ispe" | b"pixi" | b"iref" | b"auxC" | b"iinf" | b"infe"
    );
    if has_full_header {
        header_size += 4;
    }
    check_condition!(box_header.box_size >= header_size, ParseStatus::Invalid);
    box_header.content_size = box_header.box_size - header_size;
    if nesting_level != 0 || &box_type != b"ftyp" {
        *parsed_box_count += 1;
        check_condition!(
            *parsed_box_count < AVIFINFO_MAX_NUM_BOXES,
            ParseStatus::Aborted
        );
    }
    box_header.box_version = 0;
    box_header.box_flags = 0;
    if has_full_header {
        let full_bytes = read_or_return!(avif_stream, 4);
        box_header.box_version = read_big_endian(full_bytes, 1);
        box_header.box_flags = read_big_endian(&full_bytes[1..], 3);
        let box_version = box_header.box_version;
        let is_parsable = match &box_type {
            b"meta" | b"ispe" | b"pixi" | b"auxC" => box_version == 0,
            b"pitm" | b"ipma" | b"iref" | b"iinf" => box_version <= 1,
            b"infe" => (2..=3).contains(&box_version),
            _ => false,
        };
        if !is_parsable {
            box_header.box_type = *b"skip";
        }
    }
    ParseStatus::Found
}

/// `ParseIpco()`.
fn parse_ipco(
    nesting_level: u32,
    avif_stream: &mut AvifStream,
    mut remaining_count: u32,
    parsed_box_count: &mut u32,
    internal_features: &mut InternalFeatures,
) -> ParseStatus {
    let mut box_index: u32 = 1;
    loop {
        let mut box_header = BoxHeader::default();
        check_found!(parse_box(
            nesting_level,
            avif_stream,
            remaining_count,
            parsed_box_count,
            &mut box_header
        ));
        match &box_header.box_type {
            b"ispe" => {
                check_condition!(box_header.content_size >= 8, ParseStatus::Invalid);
                let size_bytes = read_or_return!(avif_stream, 8);
                let image_width = read_big_endian(size_bytes, 4);
                let image_height = read_big_endian(&size_bytes[4..], 4);
                check_condition!(image_width != 0 && image_height != 0, ParseStatus::Invalid);
                if internal_features.dimension_items.len() < AVIFINFO_MAX_FEATURES
                    && box_index <= AVIFINFO_MAX_VALUE
                {
                    internal_features.dimension_items.push(DimensionProp {
                        property_index: box_index as u8,
                        image_width,
                        image_height,
                    });
                } else {
                    internal_features.was_data_skipped = true;
                }
                check_found!(avif_stream.skip_bytes(box_header.content_size - 8));
            }
            b"pixi" => {
                check_condition!(box_header.content_size >= 1, ParseStatus::Invalid);
                let channel_count = read_big_endian(read_or_return!(avif_stream, 1), 1);
                check_condition!(channel_count >= 1, ParseStatus::Invalid);
                check_condition!(
                    box_header.content_size > channel_count,
                    ParseStatus::Invalid
                );
                let bit_depth = read_big_endian(read_or_return!(avif_stream, 1), 1);
                check_condition!(bit_depth >= 1, ParseStatus::Invalid);
                for channel_index in 1..channel_count {
                    let other_depth = read_big_endian(read_or_return!(avif_stream, 1), 1);
                    check_condition!(other_depth == bit_depth, ParseStatus::Invalid);
                    check_condition!(channel_index <= 32, ParseStatus::Aborted);
                }
                if internal_features.channel_items.len() < AVIFINFO_MAX_FEATURES
                    && box_index <= AVIFINFO_MAX_VALUE
                    && bit_depth <= AVIFINFO_MAX_VALUE
                    && channel_count <= AVIFINFO_MAX_VALUE
                {
                    internal_features.channel_items.push(ChannelProp {
                        property_index: box_index as u8,
                        bit_depth: bit_depth as u8,
                        channel_count: channel_count as u8,
                    });
                } else {
                    internal_features.was_data_skipped = true;
                }
                check_found!(avif_stream.skip_bytes(box_header.content_size - (1 + channel_count)));
            }
            b"av1C" => {
                check_condition!(box_header.content_size >= 3, ParseStatus::Invalid);
                let codec_bytes = read_or_return!(avif_stream, 3);
                let is_high_depth = codec_bytes[2] & 0x40 != 0;
                let is_twelve_bit = codec_bytes[2] & 0x20 != 0;
                let is_monochrome = codec_bytes[2] & 0x10 != 0;
                if is_twelve_bit {
                    check_condition!(is_high_depth, ParseStatus::Invalid);
                }
                if internal_features.channel_items.len() < AVIFINFO_MAX_FEATURES
                    && box_index <= AVIFINFO_MAX_VALUE
                {
                    internal_features.channel_items.push(ChannelProp {
                        property_index: box_index as u8,
                        bit_depth: match (is_high_depth, is_twelve_bit) {
                            (true, true) => 12,
                            (true, false) => 10,
                            _ => 8,
                        },
                        channel_count: if is_monochrome { 1 } else { 3 },
                    });
                } else {
                    internal_features.was_data_skipped = true;
                }
                check_found!(avif_stream.skip_bytes(box_header.content_size - 3));
            }
            b"auxC" => {
                const ALPHA_TYPE: &[u8] = b"urn:mpeg:mpegB:cicp:systems:auxiliary:alpha\0";
                const GAIN_MAP_TYPE: &[u8] = b"urn:com:photo:aux:hdrgainmap\0";
                let mut read_count: u32 = 0;
                if box_header.content_size >= GAIN_MAP_TYPE.len() as u32 {
                    let aux_type = read_or_return!(avif_stream, GAIN_MAP_TYPE.len()).to_vec();
                    read_count = GAIN_MAP_TYPE.len() as u32;
                    if aux_type == GAIN_MAP_TYPE {
                        if box_index <= AVIFINFO_MAX_VALUE {
                            internal_features.gain_map_property_index = box_index as u8;
                        } else {
                            internal_features.was_data_skipped = true;
                        }
                    } else if box_header.content_size >= ALPHA_TYPE.len() as u32
                        && aux_type[..] == ALPHA_TYPE[..GAIN_MAP_TYPE.len()]
                    {
                        let end_length = ALPHA_TYPE.len() - GAIN_MAP_TYPE.len();
                        let end_bytes = read_or_return!(avif_stream, end_length);
                        read_count = ALPHA_TYPE.len() as u32;
                        if end_bytes == &ALPHA_TYPE[GAIN_MAP_TYPE.len()..] {
                            internal_features.has_alpha = true;
                        }
                    }
                }
                check_found!(avif_stream.skip_bytes(box_header.content_size - read_count));
            }
            _ => {
                check_found!(avif_stream.skip_bytes(box_header.content_size));
            }
        }
        box_index += 1;
        remaining_count -= box_header.box_size;
        if remaining_count == 0 {
            break;
        }
    }
    ParseStatus::NotFound
}

/// `ParseIprp()`.
fn parse_iprp(
    nesting_level: u32,
    avif_stream: &mut AvifStream,
    mut remaining_count: u32,
    parsed_box_count: &mut u32,
    internal_features: &mut InternalFeatures,
) -> ParseStatus {
    loop {
        let mut box_header = BoxHeader::default();
        check_found!(parse_box(
            nesting_level,
            avif_stream,
            remaining_count,
            parsed_box_count,
            &mut box_header
        ));
        match &box_header.box_type {
            b"ipco" => {
                check_not_found!(parse_ipco(
                    nesting_level + 1,
                    avif_stream,
                    box_header.content_size,
                    parsed_box_count,
                    internal_features
                ));
            }
            b"ipma" => {
                let mut read_count: u32 = 4;
                check_condition!(box_header.content_size >= read_count, ParseStatus::Invalid);
                let entry_count = read_big_endian(read_or_return!(avif_stream, 4), 4);
                let id_byte_count: u32 = if box_header.box_version < 1 { 2 } else { 4 };
                let index_byte_count: u32 = if box_header.box_flags & 1 != 0 { 2 } else { 1 };
                let essential_mask: u32 = if box_header.box_flags & 1 != 0 {
                    0x8000
                } else {
                    0x80
                };
                for entry_index in 0..entry_count {
                    if entry_index as usize >= AVIFINFO_MAX_PROPS
                        || internal_features.prop_items.len() >= AVIFINFO_MAX_PROPS
                    {
                        internal_features.was_data_skipped = true;
                        break;
                    }
                    read_count += id_byte_count + 1;
                    check_condition!(box_header.content_size >= read_count, ParseStatus::Invalid);
                    let entry_bytes = read_or_return!(avif_stream, (id_byte_count + 1) as usize);
                    let item_id = read_big_endian(entry_bytes, id_byte_count as usize);
                    let association_count =
                        read_big_endian(&entry_bytes[id_byte_count as usize..], 1);
                    let mut property_number: u32 = 0;
                    while property_number < association_count {
                        if property_number as usize >= AVIFINFO_MAX_PROPS
                            || internal_features.prop_items.len() >= AVIFINFO_MAX_PROPS
                        {
                            internal_features.was_data_skipped = true;
                            break;
                        }
                        read_count += index_byte_count;
                        check_condition!(
                            box_header.content_size >= read_count,
                            ParseStatus::Invalid
                        );
                        let index_bytes = read_or_return!(avif_stream, index_byte_count as usize);
                        let index_value = read_big_endian(index_bytes, index_byte_count as usize);
                        let property_index = index_value & !essential_mask;
                        if property_index <= AVIFINFO_MAX_VALUE && item_id <= AVIFINFO_MAX_VALUE {
                            internal_features.prop_items.push(PropLink {
                                property_index: property_index as u8,
                                item_id: item_id as u8,
                            });
                        } else {
                            internal_features.was_data_skipped = true;
                        }
                        property_number += 1;
                    }
                    if property_number < association_count {
                        break;
                    }
                }
                check_not_found!(find_primary_features(internal_features));
                check_found!(avif_stream.skip_bytes(box_header.content_size - read_count));
            }
            _ => {
                check_found!(avif_stream.skip_bytes(box_header.content_size));
            }
        }
        remaining_count -= box_header.box_size;
        if remaining_count == 0 {
            break;
        }
    }
    ParseStatus::NotFound
}

/// `ParseIref()`.
fn parse_iref(
    nesting_level: u32,
    avif_stream: &mut AvifStream,
    mut remaining_count: u32,
    parsed_box_count: &mut u32,
    internal_features: &mut InternalFeatures,
) -> ParseStatus {
    internal_features.is_iref_parsed = true;
    while remaining_count > 0 {
        let mut box_header = BoxHeader::default();
        check_found!(parse_box(
            nesting_level,
            avif_stream,
            remaining_count,
            parsed_box_count,
            &mut box_header
        ));
        if &box_header.box_type == b"dimg" {
            let id_byte_count: u32 = if box_header.box_version == 0 { 2 } else { 4 };
            let mut read_count = id_byte_count + 2;
            check_condition!(box_header.content_size >= read_count, ParseStatus::Invalid);
            let head_bytes = read_or_return!(avif_stream, (id_byte_count + 2) as usize);
            let from_item_id = read_big_endian(head_bytes, id_byte_count as usize);
            let reference_count = read_big_endian(&head_bytes[id_byte_count as usize..], 2);
            for reference_index in 0..reference_count {
                if reference_index as usize >= AVIFINFO_MAX_TILES {
                    internal_features.was_data_skipped = true;
                    break;
                }
                read_count += id_byte_count;
                check_condition!(box_header.content_size >= read_count, ParseStatus::Invalid);
                let id_bytes = read_or_return!(avif_stream, id_byte_count as usize);
                let to_item_id = read_big_endian(id_bytes, id_byte_count as usize);
                if from_item_id <= AVIFINFO_MAX_VALUE
                    && to_item_id <= AVIFINFO_MAX_VALUE
                    && internal_features.tile_items.len() < AVIFINFO_MAX_TILES
                {
                    internal_features.tile_items.push(TileLink {
                        tile_item_id: to_item_id as u8,
                        parent_item_id: from_item_id as u8,
                        dimg_index: reference_index as u8,
                    });
                } else {
                    internal_features.was_data_skipped = true;
                }
            }
            check_not_found!(find_primary_features(internal_features));
            check_found!(avif_stream.skip_bytes(box_header.content_size - read_count));
        } else {
            check_found!(avif_stream.skip_bytes(box_header.content_size));
        }
        remaining_count -= box_header.box_size;
    }
    ParseStatus::NotFound
}

/// `ParseIinf()`.
fn parse_iinf(
    nesting_level: u32,
    avif_stream: &mut AvifStream,
    mut remaining_count: u32,
    box_version: u32,
    parsed_box_count: &mut u32,
    internal_features: &mut InternalFeatures,
) -> ParseStatus {
    internal_features.is_iinf_parsed = true;
    let count_byte_count: u32 = if box_version == 0 { 2 } else { 4 };
    check_condition!(count_byte_count <= remaining_count, ParseStatus::Invalid);
    let count_bytes = read_or_return!(avif_stream, count_byte_count as usize);
    remaining_count -= count_byte_count;
    let entry_count = read_big_endian(count_bytes, count_byte_count as usize);
    // libavifinfo counts with an int.
    let mut entry_number: i32 = 0;
    while (entry_number as u32) < entry_count {
        let mut box_header = BoxHeader::default();
        check_found!(parse_box(
            nesting_level,
            avif_stream,
            remaining_count,
            parsed_box_count,
            &mut box_header
        ));
        if &box_header.box_type == b"infe" {
            let id_byte_count: u32 = if box_header.box_version == 2 { 2 } else { 4 };
            check_condition!(
                id_byte_count + 2 + 4 <= box_header.content_size,
                ParseStatus::Invalid
            );
            let item_id = read_big_endian(
                read_or_return!(avif_stream, id_byte_count as usize),
                id_byte_count as usize,
            );
            check_found!(avif_stream.skip_bytes(2));
            let item_type = read_or_return!(avif_stream, 4);
            if item_type == b"tmap" {
                if item_id <= AVIFINFO_MAX_VALUE {
                    internal_features.tone_mapped_item_id = item_id as u8;
                } else {
                    internal_features.was_data_skipped = true;
                }
            }
            check_found!(avif_stream.skip_bytes(box_header.content_size - (id_byte_count + 2 + 4)));
        } else {
            check_found!(avif_stream.skip_bytes(box_header.content_size));
        }
        remaining_count -= box_header.box_size;
        if remaining_count == 0 {
            break;
        }
        entry_number = entry_number.wrapping_add(1);
    }
    ParseStatus::NotFound
}

/// `ParseMeta()`.
fn parse_meta(
    nesting_level: u32,
    avif_stream: &mut AvifStream,
    mut remaining_count: u32,
    parsed_box_count: &mut u32,
    internal_features: &mut InternalFeatures,
) -> ParseStatus {
    loop {
        let mut box_header = BoxHeader::default();
        check_found!(parse_box(
            nesting_level,
            avif_stream,
            remaining_count,
            parsed_box_count,
            &mut box_header
        ));
        match &box_header.box_type {
            b"pitm" => {
                let id_byte_count: u32 = if box_header.box_version == 0 { 2 } else { 4 };
                let id_location = avif_stream.read_byte_count;
                check_condition!(id_byte_count <= remaining_count, ParseStatus::Invalid);
                let primary_item_id = read_big_endian(
                    read_or_return!(avif_stream, id_byte_count as usize),
                    id_byte_count as usize,
                );
                check_condition!(primary_item_id <= AVIFINFO_MAX_VALUE, ParseStatus::Aborted);
                internal_features.has_primary_item = true;
                internal_features.primary_item_id = primary_item_id as u8;
                internal_features.primary_features.primary_id_location = id_location;
                internal_features.primary_features.primary_id_bytes = id_byte_count as u8;
                check_found!(
                    avif_stream.skip_bytes(box_header.content_size.wrapping_sub(id_byte_count))
                );
            }
            b"iprp" => {
                check_not_found!(parse_iprp(
                    nesting_level + 1,
                    avif_stream,
                    box_header.content_size,
                    parsed_box_count,
                    internal_features
                ));
            }
            b"iref" => {
                check_not_found!(parse_iref(
                    nesting_level + 1,
                    avif_stream,
                    box_header.content_size,
                    parsed_box_count,
                    internal_features
                ));
            }
            b"iinf" => {
                check_not_found!(parse_iinf(
                    nesting_level + 1,
                    avif_stream,
                    box_header.content_size,
                    box_header.box_version,
                    parsed_box_count,
                    internal_features
                ));
            }
            _ => {
                check_found!(avif_stream.skip_bytes(box_header.content_size));
            }
        }
        remaining_count -= box_header.box_size;
        if remaining_count == 0 {
            break;
        }
    }
    if internal_features.was_data_skipped {
        ParseStatus::Aborted
    } else {
        ParseStatus::Invalid
    }
}

/// `ParseFtyp()`.
fn parse_ftyp(avif_stream: &mut AvifStream) -> ParseStatus {
    let mut box_header = BoxHeader::default();
    let mut parsed_box_count: u32 = 0;
    check_found!(parse_box(
        0,
        avif_stream,
        AVIFINFO_MAX_SIZE,
        &mut parsed_box_count,
        &mut box_header
    ));
    check_condition!(&box_header.box_type == b"ftyp", ParseStatus::Invalid);
    check_condition!(box_header.content_size >= 8, ParseStatus::Invalid);
    let mut brand_offset: u32 = 0;
    while brand_offset + 4 <= box_header.content_size {
        let brand_bytes = read_or_return!(avif_stream, 4);
        if brand_offset != 4 {
            if brand_bytes == b"avif" || brand_bytes == b"avis" {
                check_found!(avif_stream.skip_bytes(box_header.content_size - (brand_offset + 4)));
                return ParseStatus::Found;
            }
            check_condition!(brand_offset <= 32 * 4, ParseStatus::Aborted);
        }
        brand_offset += 4;
    }
    ParseStatus::Invalid
}

/// `ParseFile()`.
fn parse_file(
    avif_stream: &mut AvifStream,
    parsed_box_count: &mut u32,
    internal_features: &mut InternalFeatures,
) -> ParseStatus {
    loop {
        let mut box_header = BoxHeader::default();
        check_found!(parse_box(
            0,
            avif_stream,
            AVIFINFO_MAX_SIZE,
            parsed_box_count,
            &mut box_header
        ));
        if &box_header.box_type == b"meta" {
            return parse_meta(
                1,
                avif_stream,
                box_header.content_size,
                parsed_box_count,
                internal_features,
            );
        }
        check_found!(avif_stream.skip_bytes(box_header.content_size));
    }
}

/// `php_is_image_avif()`: whether the stream starts with an AVIF `ftyp`
/// box.
pub fn is_avif_image(image_stream: &mut ImageStream) -> bool {
    let mut avif_stream = AvifStream {
        image_stream: Some(image_stream),
        read_buffer: [0; AVIFINFO_MAX_NUM_READ_BYTES],
        read_byte_count: 0,
    };
    parse_ftyp(&mut avif_stream) == ParseStatus::Found
}

/// `AvifInfoGetFeaturesStream()` from the stream's position: the
/// features when found.
pub fn read_avif_features(image_stream: &mut ImageStream) -> Option<AvifFeatures> {
    let mut avif_stream = AvifStream {
        image_stream: Some(image_stream),
        read_buffer: [0; AVIFINFO_MAX_NUM_READ_BYTES],
        read_byte_count: 0,
    };
    let mut parsed_box_count: u32 = 0;
    let mut internal_features = InternalFeatures::default();
    let parse_status = parse_file(
        &mut avif_stream,
        &mut parsed_box_count,
        &mut internal_features,
    );
    (parse_status == ParseStatus::Found).then_some(internal_features.primary_features)
}
