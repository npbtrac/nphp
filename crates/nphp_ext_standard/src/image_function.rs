//! `getimagesize()` and friends (php-src's `image.c`), and the IP address
//! functions.

use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeResult, PhpArray, PhpString, PhpValue,
    make_string_value,
};

const IMAGE_GIF: i64 = 1;
const IMAGE_JPEG: i64 = 2;
const IMAGE_PNG: i64 = 3;
const IMAGE_PSD: i64 = 5;
const IMAGE_BMP: i64 = 6;
const IMAGE_ICO: i64 = 17;
const IMAGE_WEBP: i64 = 18;

/// What `getimagesize()` reads from an image's header.
struct ImageSize {
    image_type: i64,
    image_width: u32,
    image_height: u32,
    bit_depth: u32,
    channel_count: u32,
}

fn read_big_u16(source_bytes: &[u8], byte_index: usize) -> Option<u32> {
    Some(u32::from(u16::from_be_bytes([
        *source_bytes.get(byte_index)?,
        *source_bytes.get(byte_index + 1)?,
    ])))
}

fn read_big_u32(source_bytes: &[u8], byte_index: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        source_bytes
            .get(byte_index..byte_index + 4)?
            .try_into()
            .ok()?,
    ))
}

fn read_little_u32(source_bytes: &[u8], byte_index: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        source_bytes
            .get(byte_index..byte_index + 4)?
            .try_into()
            .ok()?,
    ))
}

/// The JPEG markers that `$image_info` collects (`APP0` ... `APP15`), in
/// order.
fn read_jpeg_size(image_bytes: &[u8], app_items: &mut Vec<(String, Vec<u8>)>) -> Option<ImageSize> {
    let mut scan_index = 2usize;
    loop {
        // Markers start with 0xFF, possibly padded with more.
        while image_bytes.get(scan_index)? != &0xFF {
            scan_index += 1;
        }
        while image_bytes.get(scan_index)? == &0xFF {
            scan_index += 1;
        }
        let marker_byte = *image_bytes.get(scan_index)?;
        scan_index += 1;
        match marker_byte {
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                return Some(ImageSize {
                    image_type: IMAGE_JPEG,
                    bit_depth: u32::from(*image_bytes.get(scan_index + 2)?),
                    image_height: read_big_u16(image_bytes, scan_index + 3)?,
                    image_width: read_big_u16(image_bytes, scan_index + 5)?,
                    channel_count: u32::from(*image_bytes.get(scan_index + 7)?),
                });
            }
            0xD9 | 0xDA => return None,
            0x01 | 0xD0..=0xD8 => {}
            _ => {
                let segment_length = read_big_u16(image_bytes, scan_index)? as usize;
                if segment_length < 2 {
                    return None;
                }
                if (0xE0..=0xEF).contains(&marker_byte) {
                    let segment_data =
                        image_bytes.get(scan_index + 2..scan_index + segment_length)?;
                    let marker_name = format!("APP{}", marker_byte - 0xE0);
                    if !app_items
                        .iter()
                        .any(|(existing_name, _)| *existing_name == marker_name)
                    {
                        app_items.push((marker_name, segment_data.to_vec()));
                    }
                }
                scan_index += segment_length;
            }
        }
    }
}

fn read_image_size(
    image_bytes: &[u8],
    app_items: &mut Vec<(String, Vec<u8>)>,
) -> Option<ImageSize> {
    if image_bytes.starts_with(b"GIF87a") || image_bytes.starts_with(b"GIF89a") {
        let flag_byte = *image_bytes.get(10)?;
        return Some(ImageSize {
            image_type: IMAGE_GIF,
            image_width: u32::from(u16::from_le_bytes([
                *image_bytes.get(6)?,
                *image_bytes.get(7)?,
            ])),
            image_height: u32::from(u16::from_le_bytes([
                *image_bytes.get(8)?,
                *image_bytes.get(9)?,
            ])),
            bit_depth: if flag_byte & 0x80 != 0 {
                u32::from(flag_byte & 0x07) + 1
            } else {
                0
            },
            channel_count: 3,
        });
    }
    if image_bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(ImageSize {
            image_type: IMAGE_PNG,
            image_width: read_big_u32(image_bytes, 16)?,
            image_height: read_big_u32(image_bytes, 20)?,
            bit_depth: u32::from(*image_bytes.get(24)?),
            channel_count: 0,
        });
    }
    if image_bytes.starts_with(b"\xff\xd8\xff") {
        return read_jpeg_size(image_bytes, app_items);
    }
    if image_bytes.starts_with(b"BM") {
        let header_size = read_little_u32(image_bytes, 14)?;
        return Some(if header_size == 12 {
            ImageSize {
                image_type: IMAGE_BMP,
                image_width: u32::from(u16::from_le_bytes([
                    *image_bytes.get(18)?,
                    *image_bytes.get(19)?,
                ])),
                image_height: u32::from(u16::from_le_bytes([
                    *image_bytes.get(20)?,
                    *image_bytes.get(21)?,
                ])),
                bit_depth: u32::from(*image_bytes.get(24)?),
                channel_count: 0,
            }
        } else {
            ImageSize {
                image_type: IMAGE_BMP,
                image_width: read_little_u32(image_bytes, 18)?,
                image_height: (read_little_u32(image_bytes, 22)? as i32).unsigned_abs(),
                bit_depth: u32::from(u16::from_le_bytes([
                    *image_bytes.get(28)?,
                    *image_bytes.get(29)?,
                ])),
                channel_count: 0,
            }
        });
    }
    if image_bytes.starts_with(b"8BPS") {
        return Some(ImageSize {
            image_type: IMAGE_PSD,
            image_height: read_big_u32(image_bytes, 14)?,
            image_width: read_big_u32(image_bytes, 18)?,
            bit_depth: 0,
            channel_count: 0,
        });
    }
    if image_bytes.starts_with(b"RIFF") && image_bytes.get(8..12) == Some(b"WEBP") {
        let chunk_bytes = image_bytes.get(12..30)?;
        let (image_width, image_height) = match &chunk_bytes[..4] {
            b"VP8 " => (
                u32::from(chunk_bytes[14]) + ((u32::from(chunk_bytes[15]) & 0x3F) << 8),
                u32::from(chunk_bytes[16]) + ((u32::from(chunk_bytes[17]) & 0x3F) << 8),
            ),
            b"VP8L" => (
                u32::from(chunk_bytes[9]) + ((u32::from(chunk_bytes[10]) & 0x3F) << 8) + 1,
                (u32::from(chunk_bytes[10]) >> 6)
                    + (u32::from(chunk_bytes[11]) << 2)
                    + ((u32::from(chunk_bytes[12]) & 0xF) << 10)
                    + 1,
            ),
            b"VP8X" => (
                u32::from(chunk_bytes[12])
                    + (u32::from(chunk_bytes[13]) << 8)
                    + (u32::from(chunk_bytes[14]) << 16)
                    + 1,
                u32::from(chunk_bytes[15])
                    + (u32::from(chunk_bytes[16]) << 8)
                    + (u32::from(chunk_bytes[17]) << 16)
                    + 1,
            ),
            _ => return None,
        };
        return Some(ImageSize {
            image_type: IMAGE_WEBP,
            image_width,
            image_height,
            bit_depth: 8,
            channel_count: 0,
        });
    }
    if image_bytes.starts_with(b"\x00\x00\x01\x00") {
        let image_count = u16::from_le_bytes([*image_bytes.get(4)?, *image_bytes.get(5)?]);
        if image_count == 0 {
            return None;
        }
        // The largest image in the icon.
        let mut best_size = ImageSize {
            image_type: IMAGE_ICO,
            image_width: 0,
            image_height: 0,
            bit_depth: 0,
            channel_count: 0,
        };
        for entry_index in 0..usize::from(image_count) {
            let entry_start = 6 + entry_index * 16;
            let entry_bytes = image_bytes.get(entry_start..entry_start + 16)?;
            let entry_width = if entry_bytes[0] == 0 {
                256
            } else {
                u32::from(entry_bytes[0])
            };
            let entry_height = if entry_bytes[1] == 0 {
                256
            } else {
                u32::from(entry_bytes[1])
            };
            let entry_bits = u32::from(u16::from_le_bytes([entry_bytes[6], entry_bytes[7]]));
            if entry_width >= best_size.image_width && entry_bits >= best_size.bit_depth {
                best_size.image_width = entry_width;
                best_size.image_height = entry_height;
                best_size.bit_depth = entry_bits;
            }
        }
        return Some(best_size);
    }
    None
}

/// The MIME type of an `IMAGETYPE_*` constant.
fn find_image_mime(image_type: i64) -> &'static str {
    match image_type {
        1 => "image/gif",
        2 => "image/jpeg",
        3 => "image/png",
        4 | 13 => "application/x-shockwave-flash",
        5 => "image/psd",
        6 => "image/bmp",
        7 | 8 => "image/tiff",
        10 => "image/jp2",
        11 => "image/jpx",
        14 => "image/iff",
        15 => "image/vnd.wap.wbmp",
        16 => "image/xbm",
        17 => "image/vnd.microsoft.icon",
        18 => "image/webp",
        19 => "image/avif",
        20 => "image/heif",
        _ => "application/octet-stream",
    }
}

fn build_size_array(image_size: &ImageSize) -> PhpArray {
    let mut size_array = PhpArray::create_empty();
    size_array.set_value(
        ArrayKey::Int(0),
        PhpValue::Int(i64::from(image_size.image_width)),
    );
    size_array.set_value(
        ArrayKey::Int(1),
        PhpValue::Int(i64::from(image_size.image_height)),
    );
    size_array.set_value(ArrayKey::Int(2), PhpValue::Int(image_size.image_type));
    size_array.set_value(
        ArrayKey::Int(3),
        PhpValue::from(
            format!(
                "width=\"{}\" height=\"{}\"",
                image_size.image_width, image_size.image_height
            )
            .as_str(),
        ),
    );
    let mut set_named = |field_name: &str, field_value: PhpValue| {
        size_array.set_value(ArrayKey::String(PhpString::from(field_name)), field_value);
    };
    if image_size.bit_depth != 0 {
        set_named("bits", PhpValue::Int(i64::from(image_size.bit_depth)));
    }
    if image_size.channel_count != 0 {
        set_named(
            "channels",
            PhpValue::Int(i64::from(image_size.channel_count)),
        );
    }
    set_named(
        "mime",
        PhpValue::from(find_image_mime(image_size.image_type)),
    );
    set_named("width_unit", PhpValue::from("px"));
    set_named("height_unit", PhpValue::from("px"));
    size_array
}

/// The shared work of `getimagesize()` and `getimagesizefromstring()`.
/// `source_label` names the data in the notice for data too short to
/// tell its type.
fn measure_image(
    native_context: &mut dyn NativeContext,
    image_bytes: &[u8],
    source_label: &[u8],
) -> NativeResult {
    let mut app_items = Vec::new();
    let image_size = read_image_size(image_bytes, &mut app_items);
    if image_size.is_none() && image_bytes.len() < 12 {
        native_context.report_notice(&format!(
            "Error reading from {}!",
            String::from_utf8_lossy(source_label)
        ));
    }
    if native_context.is_argument_passed(1) {
        let mut info_array = PhpArray::create_empty();
        for (marker_name, marker_bytes) in app_items {
            info_array.set_value(
                ArrayKey::String(PhpString::from(marker_name)),
                make_string_value(&marker_bytes),
            );
        }
        native_context.write_reference_argument(1, PhpValue::Array(info_array));
    }
    Ok(image_size.map_or(PhpValue::Bool(false), |image_size| {
        PhpValue::Array(build_size_array(&image_size))
    }))
}

/// `getimagesize(string $filename, &$image_info = null): array|false`
pub fn run_getimagesize(native_context: &mut dyn NativeContext) -> NativeResult {
    let path_text = native_context.read_string_argument(0);
    if path_text.is_empty() {
        return Err(nphp_ext_api::NativeError::create_value_error(
            "Path must not be empty",
        ));
    }
    // php-src reads the image through a stream: a URL (`https://`) or
    // any other wrapper's path opens as one.
    if nphp_ext_api::php_stream::needs_stream_open(native_context, path_text.get_byte_slice()) {
        let open_flag = nphp_ext_api::php_stream::StreamOpenFlag {
            report_errors: true,
            ..Default::default()
        };
        let Some(resource_handle) = nphp_ext_api::php_stream::open_stream(
            native_context,
            path_text.get_byte_slice(),
            b"rb",
            open_flag,
            None,
        )?
        else {
            return Ok(PhpValue::Bool(false));
        };
        let image_bytes =
            match nphp_ext_api::php_stream::PhpStream::find_resource_stream(&resource_handle) {
                Some(php_stream) => php_stream.read_remaining(native_context, None),
                None => Vec::new(),
            };
        nphp_ext_api::php_stream::close_stream_resource(native_context, &resource_handle);
        return measure_image(native_context, &image_bytes, path_text.get_byte_slice());
    }
    use std::os::unix::ffi::OsStrExt;
    let image_bytes = match native_context
        .get_file_access()
        .read_file_bytes(std::path::Path::new(std::ffi::OsStr::from_bytes(
            path_text.get_byte_slice(),
        ))) {
        Ok(image_bytes) => image_bytes,
        Err(io_error) => {
            native_context.report_diagnostic(
                nphp_ext_api::DiagnosticLevel::Warning,
                format!(
                    "getimagesize({}): Failed to open stream: {}",
                    path_text.convert_to_lossy_text(),
                    crate::file_function::describe_io_error(&io_error)
                ),
            );
            return Ok(PhpValue::Bool(false));
        }
    };
    measure_image(native_context, &image_bytes, path_text.get_byte_slice())
}

/// `getimagesizefromstring(string $string, &$image_info = null): array|false`
pub fn run_getimagesizefromstring(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_text = native_context.read_string_argument(0);
    measure_image(
        native_context,
        image_text.get_byte_slice(),
        image_text.get_byte_slice(),
    )
}

pub fn run_image_type_to_mime_type(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_type = native_context.read_int_argument(0);
    Ok(PhpValue::from(find_image_mime(image_type)))
}

/// `image_type_to_extension(int $image_type, bool $include_dot = true): string|false`
pub fn run_image_type_to_extension(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_type = native_context.read_int_argument(0);
    let include_dot = native_context.read_bool_argument(1);
    let extension_text = match image_type {
        1 => "gif",
        2 => "jpeg",
        3 => "png",
        4 | 13 => "swf",
        5 => "psd",
        6 | 15 => {
            if image_type == 15 {
                "wbmp"
            } else {
                "bmp"
            }
        }
        7 | 8 => "tiff",
        9 => "jpc",
        10 => "jp2",
        11 => "jpx",
        12 => "jb2",
        14 => "iff",
        16 => "xbm",
        17 => "ico",
        18 => "webp",
        19 => "avif",
        20 => "heif",
        _ => return Ok(PhpValue::Bool(false)),
    };
    Ok(PhpValue::from(
        if include_dot {
            format!(".{extension_text}")
        } else {
            extension_text.to_string()
        }
        .as_str(),
    ))
}

/// `ip2long(string $ip): int|false`
pub fn run_ip2long(native_context: &mut dyn NativeContext) -> NativeResult {
    let address_text = native_context
        .read_string_argument(0)
        .convert_to_lossy_text();
    Ok(match address_text.parse::<Ipv4Addr>() {
        Ok(ipv4_address) => PhpValue::Int(i64::from(u32::from(ipv4_address))),
        Err(_) => PhpValue::Bool(false),
    })
}

/// `long2ip(int $ip): string`
pub fn run_long2ip(native_context: &mut dyn NativeContext) -> NativeResult {
    let address_number = native_context.read_int_argument(0);
    Ok(PhpValue::from(
        Ipv4Addr::from(address_number as u32).to_string().as_str(),
    ))
}

/// `inet_pton(string $ip): string|false`
pub fn run_inet_pton(native_context: &mut dyn NativeContext) -> NativeResult {
    let address_text = native_context
        .read_string_argument(0)
        .convert_to_lossy_text();
    Ok(match address_text.parse::<IpAddr>() {
        Ok(IpAddr::V4(ipv4_address)) => make_string_value(&ipv4_address.octets()),
        Ok(IpAddr::V6(ipv6_address)) => make_string_value(&ipv6_address.octets()),
        Err(_) => PhpValue::Bool(false),
    })
}

/// `inet_ntop(string $ip): string|false`
pub fn run_inet_ntop(native_context: &mut dyn NativeContext) -> NativeResult {
    let address_bytes = native_context.read_string_argument(0);
    Ok(match address_bytes.get_byte_slice() {
        octet_bytes if octet_bytes.len() == 4 => PhpValue::from(
            Ipv4Addr::new(
                octet_bytes[0],
                octet_bytes[1],
                octet_bytes[2],
                octet_bytes[3],
            )
            .to_string()
            .as_str(),
        ),
        octet_bytes if octet_bytes.len() == 16 => {
            let octet_array: [u8; 16] = octet_bytes.try_into().unwrap_or_default();
            PhpValue::from(std::net::Ipv6Addr::from(octet_array).to_string().as_str())
        }
        _ => PhpValue::Bool(false),
    })
}

/// The IPv4 addresses of a host name.
fn resolve_ipv4_items(host_name: &str) -> Vec<Ipv4Addr> {
    let mut address_items = Vec::new();
    if let Ok(resolved_items) = (host_name, 0).to_socket_addrs() {
        for socket_address in resolved_items {
            if let IpAddr::V4(ipv4_address) = socket_address.ip()
                && !address_items.contains(&ipv4_address)
            {
                address_items.push(ipv4_address);
            }
        }
    }
    address_items
}

/// `gethostbyname(string $hostname): string`
pub fn run_gethostbyname(native_context: &mut dyn NativeContext) -> NativeResult {
    let host_text = native_context.read_string_argument(0);
    if host_text.get_length() > 255 {
        native_context.report_warning("Host name cannot be longer than 255 characters");
        return Ok(PhpValue::String(host_text));
    }
    Ok(
        match resolve_ipv4_items(&host_text.convert_to_lossy_text()).first() {
            Some(ipv4_address) => PhpValue::from(ipv4_address.to_string().as_str()),
            None => PhpValue::String(host_text),
        },
    )
}

/// `gethostbynamel(string $hostname): array|false`
pub fn run_gethostbynamel(native_context: &mut dyn NativeContext) -> NativeResult {
    let host_text = native_context.read_string_argument(0);
    let address_items = resolve_ipv4_items(&host_text.convert_to_lossy_text());
    if address_items.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Array(PhpArray::create_list(
        address_items
            .iter()
            .map(|ipv4_address| PhpValue::from(ipv4_address.to_string().as_str()))
            .collect(),
    )))
}

/// `gethostbyaddr(string $ip): string|false`: the name from a reverse
/// lookup, or the address itself.
pub fn run_gethostbyaddr(native_context: &mut dyn NativeContext) -> NativeResult {
    let address_text = native_context
        .read_string_argument(0)
        .convert_to_lossy_text();
    let Ok(ip_address) = address_text.parse::<IpAddr>() else {
        native_context.report_warning("Address is not a valid IPv4 or IPv6 address");
        return Ok(PhpValue::Bool(false));
    };
    let socket_address = std::net::SocketAddr::new(ip_address, 0);
    let socket_bytes: (libc::sockaddr_storage, libc::socklen_t) = match socket_address {
        std::net::SocketAddr::V4(v4_address) => {
            // SAFETY: a zeroed sockaddr_in is valid; the fields are set below.
            let mut raw_address: libc::sockaddr_in = unsafe { std::mem::zeroed() };
            raw_address.sin_family = libc::AF_INET as libc::sa_family_t;
            raw_address.sin_addr.s_addr = u32::from_ne_bytes(v4_address.ip().octets());
            // SAFETY: sockaddr_storage is large enough for sockaddr_in.
            let mut storage_value: libc::sockaddr_storage = unsafe { std::mem::zeroed() };
            // SAFETY: copying the bytes of a plain struct.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    &raw_address as *const _ as *const u8,
                    &mut storage_value as *mut _ as *mut u8,
                    std::mem::size_of::<libc::sockaddr_in>(),
                )
            };
            (
                storage_value,
                std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
            )
        }
        std::net::SocketAddr::V6(v6_address) => {
            // SAFETY: as above, for IPv6.
            let mut raw_address: libc::sockaddr_in6 = unsafe { std::mem::zeroed() };
            raw_address.sin6_family = libc::AF_INET6 as libc::sa_family_t;
            raw_address.sin6_addr.s6_addr = v6_address.ip().octets();
            // SAFETY: as above.
            let mut storage_value: libc::sockaddr_storage = unsafe { std::mem::zeroed() };
            // SAFETY: as above.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    &raw_address as *const _ as *const u8,
                    &mut storage_value as *mut _ as *mut u8,
                    std::mem::size_of::<libc::sockaddr_in6>(),
                )
            };
            (
                storage_value,
                std::mem::size_of::<libc::sockaddr_in6>() as libc::socklen_t,
            )
        }
    };
    let mut host_buffer = [0 as libc::c_char; 1025];
    // SAFETY: getnameinfo writes at most the buffer's length.
    let lookup_result = unsafe {
        libc::getnameinfo(
            &socket_bytes.0 as *const _ as *const libc::sockaddr,
            socket_bytes.1,
            host_buffer.as_mut_ptr(),
            host_buffer.len() as libc::socklen_t,
            std::ptr::null_mut(),
            0,
            libc::NI_NAMEREQD,
        )
    };
    if lookup_result != 0 {
        return Ok(PhpValue::from(address_text.as_str()));
    }
    // SAFETY: the buffer is NUL-terminated.
    Ok(make_string_value(
        unsafe { std::ffi::CStr::from_ptr(host_buffer.as_ptr()) }.to_bytes(),
    ))
}
