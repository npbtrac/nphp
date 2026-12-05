//! The IP address and host name functions.

use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeResult, PhpArray, PhpValue, make_string_value,
};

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
