//! An FTP connection, ported from php-src's `ext/ftp/ftp.c` (PHP 8.5.13)
//! step for step: the reply buffer (`inbuf`, `extra`) and its line reader,
//! commands, the cached `PWD` and `SYST`, transfer types, passive (`PASV`,
//! `EPSV`) and active (`PORT`, `EPRT`) data connections, transfers to and
//! from streams with the ASCII line-end conversions, listings, the
//! "non-blocking" transfers and explicit FTPS (`AUTH TLS`).
//!
//! The state is behind a `RefCell` that is never held while PHP code may
//! run (a warning can call an error handler, a stream can be a user
//! stream): each step copies what it needs out, does its socket work, and
//! writes its result back. A connection closed by such code mid-way only
//! makes the rest of the step fail.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use nphp_ext_api::php_stream::{self, PhpStream};
use nphp_ext_api::{NativeContext, NativeContextShortcut, ResourceHandle};
use nphp_openssl_sys as ssl_sys;

use crate::ftp_socket::{
    self, FTP_BUFFER_SIZE, SessionSlot, SocketTarget, cut_at_nul, describe_socket_error,
};

/// `FTPTYPE_ASCII` and `FTPTYPE_IMAGE` (a new connection has neither).
pub(crate) const ASCII_TYPE: i64 = 1;
pub(crate) const IMAGE_TYPE: i64 = 2;

/// `PHP_FTP_FAILED`, `PHP_FTP_FINISHED` and `PHP_FTP_MOREDATA`.
pub(crate) const TRANSFER_FAILED: i64 = 0;
pub(crate) const TRANSFER_FINISHED: i64 = 1;
pub(crate) const TRANSFER_MORE_DATA: i64 = 2;

/// The warning of a second transfer while one runs.
pub(crate) const IN_USE_MESSAGE: &str = "FTP\\Connection is already in use";

/// The stream of a "non-blocking" transfer (php-src's `ftp->stream`), with
/// its resource when the connection opened it.
#[derive(Clone)]
pub(crate) struct TransferStream {
    pub(crate) php_stream: Rc<PhpStream>,
    pub(crate) resource_handle: Option<ResourceHandle>,
}

impl TransferStream {
    /// `php_stream_close()`.
    pub(crate) fn close_transfer_stream(&self, native_context: &mut dyn NativeContext) {
        match &self.resource_handle {
            Some(resource_handle) => {
                php_stream::close_stream_resource(native_context, resource_handle)
            }
            None => self.php_stream.close_stream(native_context),
        }
    }
}

/// An FTP connection (php-src's `ftpbuf_t`).
pub(crate) struct FtpSession {
    session_state: RefCell<SessionState>,
    /// php-src's `last_ssl_session`, where libssl's callback writes.
    session_slot: Box<SessionSlot>,
}

/// php-src's `databuf_t`.
struct DataChannel {
    listener_descriptor: i32,
    data_descriptor: i32,
    ssl_handle: *mut ssl_sys::SSL,
    is_ssl_active: bool,
}

/// The fields of php-src's `ftpbuf_t`.
struct SessionState {
    control_descriptor: i32,
    local_address: libc::sockaddr_storage,
    reply_code: i32,
    reply_buffer: [u8; FTP_BUFFER_SIZE],
    extra_offset: Option<usize>,
    extra_length: usize,
    working_directory: Option<Vec<u8>>,
    system_type: Option<Vec<u8>>,
    transfer_type: i64,
    passive_state: i32,
    passive_address: libc::sockaddr_storage,
    timeout_seconds: i64,
    uses_autoseek: bool,
    uses_passive_address: bool,
    data_channel: Option<DataChannel>,
    transfer_stream: Option<TransferStream>,
    is_nonblocking: bool,
    is_in_use: bool,
    last_character: u8,
    is_sending: bool,
    closes_stream: bool,
    uses_ssl: bool,
    uses_ssl_for_data: bool,
    is_old_ssl: bool,
    is_ssl_active: bool,
    ssl_handle: *mut ssl_sys::SSL,
    ssl_context: *mut ssl_sys::SSL_CTX,
}

impl FtpSession {
    /// php-src's `ftp_open()`: connects and reads the `220` greeting.
    pub(crate) fn open_session(
        native_context: &mut dyn NativeContext,
        host_bytes: &[u8],
        port_number: u16,
        timeout_seconds: i64,
    ) -> Option<Rc<FtpSession>> {
        let control_descriptor =
            ftp_socket::connect_to_host(native_context, host_bytes, port_number, timeout_seconds)?;
        // SAFETY: a zeroed sockaddr_storage is valid storage for any address.
        let mut local_address: libc::sockaddr_storage = unsafe { std::mem::zeroed() };
        let mut address_length = std::mem::size_of::<libc::sockaddr_storage>() as libc::socklen_t;
        // SAFETY: the storage and its length are valid.
        let name_status = unsafe {
            libc::getsockname(
                control_descriptor,
                (&raw mut local_address).cast::<libc::sockaddr>(),
                &mut address_length,
            )
        };
        if name_status != 0 {
            let error_number = ftp_socket::read_error_number();
            native_context.report_warning(&format!(
                "getsockname failed: {} ({error_number})",
                describe_socket_error(error_number)
            ));
            ftp_socket::close_descriptor(control_descriptor);
            return None;
        }
        let ftp_session = Rc::new(FtpSession {
            session_state: RefCell::new(SessionState {
                control_descriptor,
                local_address,
                reply_code: 0,
                reply_buffer: [0; FTP_BUFFER_SIZE],
                extra_offset: None,
                extra_length: 0,
                working_directory: None,
                system_type: None,
                transfer_type: 0,
                passive_state: 0,
                // SAFETY: as above.
                passive_address: unsafe { std::mem::zeroed() },
                timeout_seconds,
                uses_autoseek: true,
                uses_passive_address: true,
                data_channel: None,
                transfer_stream: None,
                is_nonblocking: false,
                is_in_use: false,
                last_character: 0,
                is_sending: false,
                closes_stream: false,
                uses_ssl: false,
                uses_ssl_for_data: false,
                is_old_ssl: false,
                is_ssl_active: false,
                ssl_handle: std::ptr::null_mut(),
                ssl_context: std::ptr::null_mut(),
            }),
            session_slot: Box::new(Cell::new(std::ptr::null_mut())),
        });
        if !ftp_session.read_response(native_context) || ftp_session.get_reply_code() != 220 {
            ftp_session.release_descriptors();
            return None;
        }
        Some(ftp_session)
    }

    pub(crate) fn get_reply_code(&self) -> i32 {
        self.session_state.borrow().reply_code
    }

    /// php-src's `ftp->inbuf` as the C string the warnings print.
    pub(crate) fn get_reply_text(&self) -> Vec<u8> {
        cut_at_nul(&self.session_state.borrow().reply_buffer).to_vec()
    }

    /// php-src's `if (*ftp->inbuf) php_error_docref(..., "%s", ftp->inbuf)`.
    pub(crate) fn report_reply_warning(&self, native_context: &mut dyn NativeContext) {
        let reply_text = self.get_reply_text();
        if !reply_text.is_empty() {
            native_context.report_warning(&String::from_utf8_lossy(&reply_text));
        }
    }

    /// The same warning, even for an empty buffer.
    pub(crate) fn report_reply_always(&self, native_context: &mut dyn NativeContext) {
        let reply_text = self.get_reply_text();
        native_context.report_warning(&String::from_utf8_lossy(&reply_text));
    }

    pub(crate) fn is_in_use(&self) -> bool {
        self.session_state.borrow().is_in_use
    }

    pub(crate) fn is_nonblocking(&self) -> bool {
        self.session_state.borrow().is_nonblocking
    }

    pub(crate) fn is_sending(&self) -> bool {
        self.session_state.borrow().is_sending
    }

    pub(crate) fn closes_stream(&self) -> bool {
        self.session_state.borrow().closes_stream
    }

    /// Sets php-src's `direction` and `closestream` before a transfer.
    pub(crate) fn set_transfer_setting(&self, is_sending: bool, closes_stream: bool) {
        let mut state_guard = self.session_state.borrow_mut();
        state_guard.is_sending = is_sending;
        state_guard.closes_stream = closes_stream;
    }

    pub(crate) fn take_transfer_stream(&self) -> Option<TransferStream> {
        self.session_state.borrow_mut().transfer_stream.take()
    }

    pub(crate) fn clear_transfer_stream(&self) {
        let transfer_stream = self.take_transfer_stream();
        drop(transfer_stream);
    }

    pub(crate) fn get_timeout_seconds(&self) -> i64 {
        self.session_state.borrow().timeout_seconds
    }

    pub(crate) fn set_timeout_seconds(&self, timeout_seconds: i64) {
        self.session_state.borrow_mut().timeout_seconds = timeout_seconds;
    }

    pub(crate) fn uses_autoseek(&self) -> bool {
        self.session_state.borrow().uses_autoseek
    }

    pub(crate) fn set_autoseek(&self, uses_autoseek: bool) {
        self.session_state.borrow_mut().uses_autoseek = uses_autoseek;
    }

    pub(crate) fn uses_passive_address(&self) -> bool {
        self.session_state.borrow().uses_passive_address
    }

    pub(crate) fn set_passive_address_use(&self, uses_passive_address: bool) {
        self.session_state.borrow_mut().uses_passive_address = uses_passive_address;
    }

    pub(crate) fn set_ssl_use(&self, uses_ssl: bool) {
        self.session_state.borrow_mut().uses_ssl = uses_ssl;
    }

    /// php-src's `ftp_close()`: closes the data connection, the stream of a
    /// "non-blocking" transfer the connection opened, TLS and the control
    /// connection (without `QUIT`).
    pub(crate) fn close_session(&self, native_context: &mut dyn NativeContext) {
        {
            let state_guard = self.session_state.borrow();
            if state_guard.control_descriptor < 0 && state_guard.data_channel.is_none() {
                return;
            }
        }
        ftp_socket::free_session(self.session_slot.replace(std::ptr::null_mut()));
        self.close_data_channel(native_context);
        let (transfer_stream, closes_stream) = {
            let mut state_guard = self.session_state.borrow_mut();
            (
                state_guard.transfer_stream.take(),
                state_guard.closes_stream,
            )
        };
        if let Some(transfer_stream) = transfer_stream
            && closes_stream
        {
            transfer_stream.close_transfer_stream(native_context);
        }
        let (control_descriptor, ssl_handle, is_ssl_active) = {
            let mut state_guard = self.session_state.borrow_mut();
            let control_descriptor = state_guard.control_descriptor;
            state_guard.control_descriptor = -1;
            let ssl_handle = std::mem::replace(&mut state_guard.ssl_handle, std::ptr::null_mut());
            let is_ssl_active = std::mem::replace(&mut state_guard.is_ssl_active, false);
            state_guard.working_directory = None;
            state_guard.system_type = None;
            (control_descriptor, ssl_handle, is_ssl_active)
        };
        if control_descriptor >= 0 && is_ssl_active {
            ftp_socket::shut_down_tls(native_context, control_descriptor, ssl_handle);
        } else {
            ftp_socket::free_handle(ssl_handle);
        }
        ftp_socket::close_descriptor(control_descriptor);
        let ssl_context = std::mem::replace(
            &mut self.session_state.borrow_mut().ssl_context,
            std::ptr::null_mut(),
        );
        ftp_socket::free_context(ssl_context);
    }

    /// php-src's `ftp_quit()`.
    pub(crate) fn quit_session(&self, native_context: &mut dyn NativeContext) -> bool {
        if !self.put_command(native_context, b"QUIT", None) {
            return false;
        }
        if !self.read_response(native_context) || self.get_reply_code() != 221 {
            return false;
        }
        self.session_state.borrow_mut().working_directory = None;
        true
    }

    /// php-src's `ftp_login()`, with the `AUTH TLS` (or `AUTH SSL`),
    /// handshake, `PBSZ 0` and `PROT P` of `ftp_ssl_connect()`.
    pub(crate) fn log_in(
        &self,
        native_context: &mut dyn NativeContext,
        user_name: &[u8],
        password_bytes: &[u8],
    ) -> bool {
        let (uses_ssl, is_ssl_active) = {
            let state_guard = self.session_state.borrow();
            (state_guard.uses_ssl, state_guard.is_ssl_active)
        };
        if uses_ssl && !is_ssl_active && !self.start_control_tls(native_context) {
            return false;
        }
        if !self.put_command(native_context, b"USER", Some(user_name)) {
            return false;
        }
        if !self.read_response(native_context) {
            return false;
        }
        match self.get_reply_code() {
            230 => return true,
            331 => {}
            _ => return false,
        }
        if !self.put_command(native_context, b"PASS", Some(password_bytes)) {
            return false;
        }
        if !self.read_response(native_context) {
            return false;
        }
        self.get_reply_code() == 230
    }

    /// php-src's `ftp_syst()`: the first word of the `215` reply, cached.
    pub(crate) fn find_system_type(
        &self,
        native_context: &mut dyn NativeContext,
    ) -> Option<Vec<u8>> {
        if let Some(system_type) = &self.session_state.borrow().system_type {
            return Some(system_type.clone());
        }
        if !self.put_command(native_context, b"SYST", None) {
            return None;
        }
        if !self.read_response(native_context) || self.get_reply_code() != 215 {
            return None;
        }
        let reply_text = self.get_reply_text();
        let word_start = reply_text
            .iter()
            .position(|reply_byte| *reply_byte != b' ')
            .unwrap_or(reply_text.len());
        let word_bytes = &reply_text[word_start..];
        let word_end = word_bytes
            .iter()
            .position(|reply_byte| *reply_byte == b' ')
            .unwrap_or(word_bytes.len());
        let system_type = word_bytes[..word_end].to_vec();
        self.session_state.borrow_mut().system_type = Some(system_type.clone());
        Some(system_type)
    }

    /// php-src's `ftp_pwd()`: what the `257` reply quotes, cached.
    pub(crate) fn find_working_directory(
        &self,
        native_context: &mut dyn NativeContext,
    ) -> Option<Vec<u8>> {
        if let Some(working_directory) = &self.session_state.borrow().working_directory {
            return Some(working_directory.clone());
        }
        if !self.put_command(native_context, b"PWD", None) {
            return None;
        }
        if !self.read_response(native_context) || self.get_reply_code() != 257 {
            return None;
        }
        let reply_text = self.get_reply_text();
        let quote_start = reply_text
            .iter()
            .position(|reply_byte| *reply_byte == b'"')?
            + 1;
        let quote_end = quote_start
            + reply_text[quote_start..]
                .iter()
                .rposition(|reply_byte| *reply_byte == b'"')?;
        let working_directory = reply_text[quote_start..quote_end].to_vec();
        self.session_state.borrow_mut().working_directory = Some(working_directory.clone());
        Some(working_directory)
    }

    /// php-src's `ftp_exec()`: `SITE EXEC`.
    pub(crate) fn run_site_exec(
        &self,
        native_context: &mut dyn NativeContext,
        command_bytes: &[u8],
    ) -> bool {
        self.put_command(native_context, b"SITE EXEC", Some(command_bytes))
            && self.read_response(native_context)
            && self.get_reply_code() == 200
    }

    /// php-src's `ftp_raw()`: the reply lines, `None` when the command
    /// couldn't be sent.
    pub(crate) fn run_raw_command(
        &self,
        native_context: &mut dyn NativeContext,
        command_bytes: &[u8],
    ) -> Option<Vec<Vec<u8>>> {
        if !self.put_command(native_context, command_bytes, None) {
            return None;
        }
        let mut line_items = Vec::new();
        while self.read_line(native_context) {
            let reply_text = self.get_reply_text();
            let is_last = is_status_line(&self.session_state.borrow().reply_buffer);
            line_items.push(reply_text);
            if is_last {
                break;
            }
        }
        Some(line_items)
    }

    /// php-src's `ftp_chdir()`.
    pub(crate) fn change_directory(
        &self,
        native_context: &mut dyn NativeContext,
        directory_bytes: &[u8],
    ) -> bool {
        self.session_state.borrow_mut().working_directory = None;
        self.put_command(native_context, b"CWD", Some(directory_bytes))
            && self.read_response(native_context)
            && self.get_reply_code() == 250
    }

    /// php-src's `ftp_cdup()`.
    pub(crate) fn change_to_parent(&self, native_context: &mut dyn NativeContext) -> bool {
        self.session_state.borrow_mut().working_directory = None;
        self.put_command(native_context, b"CDUP", None)
            && self.read_response(native_context)
            && self.get_reply_code() == 250
    }

    /// php-src's `ftp_mkdir()`: the name the `257` reply quotes, or the
    /// name asked for when it quotes nothing.
    pub(crate) fn make_directory(
        &self,
        native_context: &mut dyn NativeContext,
        directory_bytes: &[u8],
    ) -> Option<Vec<u8>> {
        if !self.put_command(native_context, b"MKD", Some(directory_bytes)) {
            return None;
        }
        if !self.read_response(native_context) || self.get_reply_code() != 257 {
            return None;
        }
        let reply_text = self.get_reply_text();
        let Some(quote_index) = reply_text.iter().position(|reply_byte| *reply_byte == b'"') else {
            return Some(directory_bytes.to_vec());
        };
        let quote_start = quote_index + 1;
        let quote_end = quote_start
            + reply_text[quote_start..]
                .iter()
                .rposition(|reply_byte| *reply_byte == b'"')?;
        Some(reply_text[quote_start..quote_end].to_vec())
    }

    /// php-src's `ftp_rmdir()`.
    pub(crate) fn remove_directory(
        &self,
        native_context: &mut dyn NativeContext,
        directory_bytes: &[u8],
    ) -> bool {
        self.put_command(native_context, b"RMD", Some(directory_bytes))
            && self.read_response(native_context)
            && self.get_reply_code() == 250
    }

    /// php-src's `ftp_chmod()`: `SITE CHMOD <octal> <file>`.
    pub(crate) fn change_mode(
        &self,
        native_context: &mut dyn NativeContext,
        permission_mode: i32,
        file_name: &[u8],
    ) -> bool {
        if file_name.is_empty() {
            return false;
        }
        let mut argument_bytes = format!("CHMOD {:o} ", permission_mode as u32).into_bytes();
        argument_bytes.extend_from_slice(cut_at_nul(file_name));
        self.put_command(native_context, b"SITE", Some(&argument_bytes))
            && self.read_response(native_context)
            && self.get_reply_code() == 200
    }

    /// php-src's `ftp_alloc()`: whether `ALLO` succeeded, and the reply when
    /// one was read.
    pub(crate) fn allocate_space(
        &self,
        native_context: &mut dyn NativeContext,
        allocated_size: i64,
    ) -> (bool, Option<Vec<u8>>) {
        if allocated_size <= 0 {
            return (false, None);
        }
        let size_text = allocated_size.to_string();
        if !self.put_command(native_context, b"ALLO", Some(size_text.as_bytes())) {
            return (false, None);
        }
        if !self.read_response(native_context) {
            return (false, None);
        }
        let reply_text = self.get_reply_text();
        let reply_code = self.get_reply_code();
        ((200..300).contains(&reply_code), Some(reply_text))
    }

    /// php-src's `ftp_genlist()` (`NLST`, `LIST`, `LIST -R`, `MLSD`): the
    /// listing's CRLF-ended lines.
    pub(crate) fn collect_listing(
        &self,
        native_context: &mut dyn NativeContext,
        command_bytes: &[u8],
        path_bytes: &[u8],
    ) -> Option<Vec<Vec<u8>>> {
        if self.is_in_use() {
            native_context.report_warning(IN_USE_MESSAGE);
            return None;
        }
        // php-src's temporary file uses up a resource id.
        php_stream::consume_stream_id();
        let listing_bytes = self.receive_listing(native_context, command_bytes, path_bytes);
        if listing_bytes.is_none() {
            self.close_data_channel(native_context);
        }
        let listing_bytes = listing_bytes?;
        let Some(listing_bytes) = listing_bytes else {
            return Some(Vec::new());
        };
        let mut line_items = Vec::new();
        let mut line_start = 0;
        let mut byte_index = 0;
        while byte_index + 1 < listing_bytes.len() {
            if listing_bytes[byte_index] == b'\r' && listing_bytes[byte_index + 1] == b'\n' {
                line_items.push(cut_at_nul(&listing_bytes[line_start..byte_index]).to_vec());
                byte_index += 2;
                line_start = byte_index;
            } else {
                byte_index += 1;
            }
        }
        if !self.read_response(native_context) || !matches!(self.get_reply_code(), 226 | 250) {
            return None;
        }
        Some(line_items)
    }

    /// php-src's `ftp_pasv()`: turns passive mode off, or on with `EPSV`
    /// (over IPv6) or `PASV`.
    pub(crate) fn set_passive(
        &self,
        native_context: &mut dyn NativeContext,
        is_passive: bool,
    ) -> bool {
        {
            let mut state_guard = self.session_state.borrow_mut();
            if is_passive && state_guard.passive_state == 2 {
                return true;
            }
            state_guard.passive_state = 0;
        }
        if !is_passive {
            return true;
        }
        let control_descriptor = self.session_state.borrow().control_descriptor;
        // SAFETY: a zeroed sockaddr_storage is valid storage for any address.
        let mut peer_address: libc::sockaddr_storage = unsafe { std::mem::zeroed() };
        let mut address_length = std::mem::size_of::<libc::sockaddr_storage>() as libc::socklen_t;
        // SAFETY: the storage and its length are valid.
        let name_status = unsafe {
            libc::getpeername(
                control_descriptor,
                (&raw mut peer_address).cast::<libc::sockaddr>(),
                &mut address_length,
            )
        };
        if name_status < 0 {
            return false;
        }
        self.session_state.borrow_mut().passive_address = peer_address;
        if i32::from(peer_address.ss_family) == libc::AF_INET6 {
            if !self.put_command(native_context, b"EPSV", None) {
                return false;
            }
            if !self.read_response(native_context) {
                return false;
            }
            if self.get_reply_code() == 229 {
                let reply_text = self.get_reply_text();
                let Some(port_number) = parse_extended_passive_port(&reply_text) else {
                    return false;
                };
                let mut state_guard = self.session_state.borrow_mut();
                ftp_socket::set_address_port(&mut state_guard.passive_address, port_number);
                state_guard.passive_state = 2;
                return true;
            }
        }
        if !self.put_command(native_context, b"PASV", None) {
            return false;
        }
        if !self.read_response(native_context) || self.get_reply_code() != 227 {
            return false;
        }
        let reply_text = self.get_reply_text();
        let digit_start = reply_text
            .iter()
            .position(u8::is_ascii_digit)
            .unwrap_or(reply_text.len());
        let Some(address_bytes) = scan_unsigned_list(&reply_text[digit_start..]) else {
            return false;
        };
        let mut state_guard = self.session_state.borrow_mut();
        let uses_passive_address = state_guard.uses_passive_address;
        let passive_address = &mut state_guard.passive_address;
        if i32::from(passive_address.ss_family) == libc::AF_INET {
            // SAFETY: the family says the storage holds a sockaddr_in.
            let inet_address =
                unsafe { &mut *(&raw mut *passive_address).cast::<libc::sockaddr_in>() };
            if uses_passive_address {
                inet_address.sin_addr.s_addr = u32::from_ne_bytes([
                    address_bytes[0],
                    address_bytes[1],
                    address_bytes[2],
                    address_bytes[3],
                ]);
            }
            inet_address.sin_port = u16::from_ne_bytes([address_bytes[4], address_bytes[5]]);
        } else {
            // php-src writes a sockaddr_in over the IPv6 address: only the
            // port lands where an IPv6 address keeps it.
            // SAFETY: the family says the storage holds a sockaddr_in6.
            let inet_address =
                unsafe { &mut *(&raw mut *passive_address).cast::<libc::sockaddr_in6>() };
            inet_address.sin6_port = u16::from_ne_bytes([address_bytes[4], address_bytes[5]]);
        }
        state_guard.passive_state = 2;
        true
    }

    /// php-src's `ftp_get()`: retrieves `path` into `output_stream`,
    /// from `resume_position` on.
    pub(crate) fn get_file(
        &self,
        native_context: &mut dyn NativeContext,
        output_stream: &PhpStream,
        path_bytes: &[u8],
        transfer_type: i64,
        resume_position: i64,
    ) -> bool {
        if self.is_in_use() {
            native_context.report_warning(IN_USE_MESSAGE);
            return false;
        }
        self.session_state.borrow_mut().is_in_use = true;
        let is_done = self.receive_file(
            native_context,
            output_stream,
            path_bytes,
            transfer_type,
            resume_position,
        );
        self.close_data_channel(native_context);
        self.session_state.borrow_mut().is_in_use = false;
        is_done
    }

    /// php-src's `ftp_put()` (`STOR`) and `ftp_append()` (`APPE`, with no
    /// start position).
    pub(crate) fn put_file(
        &self,
        native_context: &mut dyn NativeContext,
        command_bytes: &[u8],
        path_bytes: &[u8],
        input_stream: &PhpStream,
        transfer_type: i64,
        start_position: i64,
    ) -> bool {
        if self.is_in_use() {
            native_context.report_warning(IN_USE_MESSAGE);
            return false;
        }
        self.session_state.borrow_mut().is_in_use = true;
        let is_done = self.send_file(
            native_context,
            command_bytes,
            path_bytes,
            input_stream,
            transfer_type,
            start_position,
        );
        self.close_data_channel(native_context);
        self.session_state.borrow_mut().is_in_use = false;
        is_done
    }

    /// php-src's `ftp_size()`: -1 when it failed.
    pub(crate) fn find_file_size(
        &self,
        native_context: &mut dyn NativeContext,
        path_bytes: &[u8],
    ) -> i64 {
        if !self.set_transfer_type(native_context, IMAGE_TYPE) {
            return -1;
        }
        if !self.put_command(native_context, b"SIZE", Some(path_bytes)) {
            return -1;
        }
        if !self.read_response(native_context) || self.get_reply_code() != 213 {
            return -1;
        }
        parse_c_long(&self.get_reply_text())
    }

    /// php-src's `ftp_mdtm()`: the `213` reply's `YYYYMMDDhhmmss` as a UTC
    /// time (through the C library's local time, as php-src computes
    /// it); -1 when it failed.
    pub(crate) fn find_modify_time(
        &self,
        native_context: &mut dyn NativeContext,
        path_bytes: &[u8],
    ) -> i64 {
        if !self.put_command(native_context, b"MDTM", Some(path_bytes)) {
            return -1;
        }
        if !self.read_response(native_context) || self.get_reply_code() != 213 {
            return -1;
        }
        let reply_text = self.get_reply_text();
        let digit_start = reply_text
            .iter()
            .position(u8::is_ascii_digit)
            .unwrap_or(reply_text.len());
        let Some(time_parts) = scan_time_parts(&reply_text[digit_start..]) else {
            return -1;
        };
        convert_utc_time(time_parts)
    }

    /// php-src's `ftp_delete()`.
    pub(crate) fn delete_file(
        &self,
        native_context: &mut dyn NativeContext,
        path_bytes: &[u8],
    ) -> bool {
        self.put_command(native_context, b"DELE", Some(path_bytes))
            && self.read_response(native_context)
            && self.get_reply_code() == 250
    }

    /// php-src's `ftp_rename()`.
    pub(crate) fn rename_file(
        &self,
        native_context: &mut dyn NativeContext,
        from_path: &[u8],
        to_path: &[u8],
    ) -> bool {
        if !self.put_command(native_context, b"RNFR", Some(from_path)) {
            return false;
        }
        if !self.read_response(native_context) || self.get_reply_code() != 350 {
            return false;
        }
        self.put_command(native_context, b"RNTO", Some(to_path))
            && self.read_response(native_context)
            && self.get_reply_code() == 250
    }

    /// php-src's `ftp_site()`.
    pub(crate) fn run_site_command(
        &self,
        native_context: &mut dyn NativeContext,
        command_bytes: &[u8],
    ) -> bool {
        self.put_command(native_context, b"SITE", Some(command_bytes))
            && self.read_response(native_context)
            && (200..300).contains(&self.get_reply_code())
    }

    /// php-src's `ftp_nb_get()`: starts a retrieval that
    /// [`Self::continue_nonblocking_read`] goes on with.
    pub(crate) fn start_nonblocking_get(
        &self,
        native_context: &mut dyn NativeContext,
        transfer_stream: TransferStream,
        path_bytes: &[u8],
        transfer_type: i64,
        resume_position: i64,
    ) -> i64 {
        if self.is_in_use() {
            native_context.report_warning(IN_USE_MESSAGE);
            return TRANSFER_FAILED;
        }
        if !self.prepare_nonblocking_get(native_context, path_bytes, transfer_type, resume_position)
        {
            self.close_data_channel(native_context);
            return TRANSFER_FAILED;
        }
        {
            let mut state_guard = self.session_state.borrow_mut();
            state_guard.transfer_stream = Some(transfer_stream);
            state_guard.last_character = 0;
            state_guard.is_nonblocking = true;
        }
        self.continue_nonblocking_read(native_context)
    }

    /// php-src's `ftp_nb_continue_read()`: one read of the data connection
    /// written to the stream.
    pub(crate) fn continue_nonblocking_read(&self, native_context: &mut dyn NativeContext) -> i64 {
        if self.is_in_use() {
            native_context.report_warning(IN_USE_MESSAGE);
            return TRANSFER_FAILED;
        }
        let data_descriptor = self.get_data_descriptor();
        if !ftp_socket::wait_until_readable(native_context, data_descriptor, false) {
            return TRANSFER_MORE_DATA;
        }
        let (transfer_type, mut last_character, transfer_stream) = {
            let mut state_guard = self.session_state.borrow_mut();
            state_guard.is_in_use = true;
            (
                state_guard.transfer_type,
                state_guard.last_character,
                state_guard.transfer_stream.clone(),
            )
        };
        let mut read_buffer = vec![0u8; FTP_BUFFER_SIZE];
        let received_count = self.receive_data(native_context, &mut read_buffer);
        if received_count != 0 {
            if received_count < 0 {
                return self.fail_nonblocking(native_context);
            }
            let received_bytes = &read_buffer[..received_count as usize];
            if let Some(transfer_stream) = &transfer_stream {
                let output_stream = &transfer_stream.php_stream;
                if transfer_type == ASCII_TYPE {
                    for received_byte in received_bytes {
                        if last_character == b'\r' && *received_byte != b'\n' {
                            output_stream.write_bytes(native_context, b"\r");
                        }
                        if *received_byte != b'\r' {
                            output_stream.write_bytes(native_context, &[*received_byte]);
                        }
                        last_character = *received_byte;
                    }
                } else if output_stream.write_bytes(native_context, received_bytes)
                    != Some(received_bytes.len())
                {
                    return self.fail_nonblocking(native_context);
                }
            }
            let mut state_guard = self.session_state.borrow_mut();
            state_guard.last_character = last_character;
            state_guard.is_in_use = false;
            return TRANSFER_MORE_DATA;
        }
        if transfer_type == ASCII_TYPE
            && last_character == b'\r'
            && let Some(transfer_stream) = &transfer_stream
        {
            transfer_stream
                .php_stream
                .write_bytes(native_context, b"\r");
        }
        self.close_data_channel(native_context);
        if !self.read_response(native_context) || !matches!(self.get_reply_code(), 226 | 250) {
            return self.fail_nonblocking(native_context);
        }
        let mut state_guard = self.session_state.borrow_mut();
        state_guard.is_nonblocking = false;
        state_guard.is_in_use = false;
        TRANSFER_FINISHED
    }

    /// php-src's `ftp_nb_put()`: starts a store that
    /// [`Self::continue_nonblocking_write`] goes on with.
    pub(crate) fn start_nonblocking_put(
        &self,
        native_context: &mut dyn NativeContext,
        transfer_stream: TransferStream,
        path_bytes: &[u8],
        transfer_type: i64,
        start_position: i64,
    ) -> i64 {
        if self.is_in_use() {
            native_context.report_warning(IN_USE_MESSAGE);
            return TRANSFER_FAILED;
        }
        if !self.open_store(
            native_context,
            b"STOR",
            path_bytes,
            transfer_type,
            start_position,
        ) {
            self.close_data_channel(native_context);
            return TRANSFER_FAILED;
        }
        {
            let mut state_guard = self.session_state.borrow_mut();
            state_guard.transfer_stream = Some(transfer_stream);
            state_guard.last_character = 0;
            state_guard.is_nonblocking = true;
        }
        self.continue_nonblocking_write(native_context)
    }

    /// php-src's `ftp_nb_continue_write()`: one buffer of the stream sent.
    pub(crate) fn continue_nonblocking_write(&self, native_context: &mut dyn NativeContext) -> i64 {
        if self.is_in_use() {
            native_context.report_warning(IN_USE_MESSAGE);
            return TRANSFER_FAILED;
        }
        let data_descriptor = self.get_data_descriptor();
        if !ftp_socket::wait_until_writable(native_context, data_descriptor) {
            return TRANSFER_MORE_DATA;
        }
        let (transfer_type, transfer_stream) = {
            let mut state_guard = self.session_state.borrow_mut();
            state_guard.is_in_use = true;
            (
                state_guard.transfer_type,
                state_guard.transfer_stream.clone(),
            )
        };
        let Some(transfer_stream) = transfer_stream else {
            return self.fail_nonblocking(native_context);
        };
        let input_stream = &transfer_stream.php_stream;
        if !self.send_stream_data(native_context, input_stream, transfer_type, true) {
            return self.fail_nonblocking(native_context);
        }
        if !input_stream.is_at_end(native_context) {
            self.session_state.borrow_mut().is_in_use = false;
            return TRANSFER_MORE_DATA;
        }
        self.close_data_channel(native_context);
        if !self.read_response(native_context) || !matches!(self.get_reply_code(), 226 | 250) {
            return self.fail_nonblocking(native_context);
        }
        let mut state_guard = self.session_state.borrow_mut();
        state_guard.is_nonblocking = false;
        state_guard.is_in_use = false;
        TRANSFER_FINISHED
    }

    /// Closes the sockets without a word to the server (the object's
    /// destruction when no code can run).
    fn release_descriptors(&self) {
        let Ok(mut state_guard) = self.session_state.try_borrow_mut() else {
            return;
        };
        if let Some(data_channel) = state_guard.data_channel.take() {
            ftp_socket::free_handle(data_channel.ssl_handle);
            ftp_socket::close_descriptor(data_channel.listener_descriptor);
            ftp_socket::close_descriptor(data_channel.data_descriptor);
        }
        ftp_socket::free_handle(std::mem::replace(
            &mut state_guard.ssl_handle,
            std::ptr::null_mut(),
        ));
        ftp_socket::free_context(std::mem::replace(
            &mut state_guard.ssl_context,
            std::ptr::null_mut(),
        ));
        ftp_socket::close_descriptor(std::mem::replace(&mut state_guard.control_descriptor, -1));
        ftp_socket::free_session(self.session_slot.replace(std::ptr::null_mut()));
    }

    /// The `AUTH`, handshake, `PBSZ` and `PROT` part of `ftp_login()`.
    fn start_control_tls(&self, native_context: &mut dyn NativeContext) -> bool {
        if !self.put_command(native_context, b"AUTH", Some(b"TLS")) {
            return false;
        }
        if !self.read_response(native_context) {
            return false;
        }
        if self.get_reply_code() != 234 {
            if !self.put_command(native_context, b"AUTH", Some(b"SSL")) {
                return false;
            }
            if !self.read_response(native_context) {
                return false;
            }
            if self.get_reply_code() != 334 {
                return false;
            }
            let mut state_guard = self.session_state.borrow_mut();
            state_guard.is_old_ssl = true;
            state_guard.uses_ssl_for_data = true;
        }
        let ssl_context = ftp_socket::create_client_context();
        if ssl_context.is_null() {
            native_context.report_warning("Failed to create the SSL context");
            return false;
        }
        let control_descriptor = self.session_state.borrow().control_descriptor;
        let ssl_handle =
            ftp_socket::create_client_handle(ssl_context, control_descriptor, &self.session_slot);
        if ssl_handle.is_null() {
            ftp_socket::free_context(ssl_context);
            native_context.report_warning("Failed to create the SSL handle");
            return false;
        }
        if !ftp_socket::run_client_handshake(ssl_handle, control_descriptor) {
            native_context.report_warning("SSL/TLS handshake failed");
            ftp_socket::shut_down_and_free(ssl_handle);
            ftp_socket::free_context(ssl_context);
            return false;
        }
        let is_old_ssl = {
            let mut state_guard = self.session_state.borrow_mut();
            ftp_socket::free_handle(std::mem::replace(&mut state_guard.ssl_handle, ssl_handle));
            ftp_socket::free_context(std::mem::replace(&mut state_guard.ssl_context, ssl_context));
            state_guard.is_ssl_active = true;
            state_guard.is_old_ssl
        };
        if !is_old_ssl {
            if !self.put_command(native_context, b"PBSZ", Some(b"0")) {
                return false;
            }
            if !self.read_response(native_context) {
                return false;
            }
            if !self.put_command(native_context, b"PROT", Some(b"P")) {
                return false;
            }
            if !self.read_response(native_context) {
                return false;
            }
            let reply_code = self.get_reply_code();
            self.session_state.borrow_mut().uses_ssl_for_data = (200..=299).contains(&reply_code);
        }
        true
    }

    /// php-src's `ftp_putcmd()`: sends `command argument\r\n` (or
    /// `command\r\n` when the argument is empty), refusing line breaks and
    /// lines longer than the buffer.
    fn put_command(
        &self,
        native_context: &mut dyn NativeContext,
        command_bytes: &[u8],
        argument_bytes: Option<&[u8]>,
    ) -> bool {
        let command_text = cut_at_nul(command_bytes);
        if has_line_break(command_text) {
            return false;
        }
        let mut line_bytes = command_text.to_vec();
        match argument_bytes {
            Some(argument_bytes)
                if argument_bytes
                    .first()
                    .is_some_and(|first_byte| *first_byte != 0) =>
            {
                if command_bytes.len() + argument_bytes.len() + 4 > FTP_BUFFER_SIZE {
                    return false;
                }
                let argument_text = cut_at_nul(argument_bytes);
                if has_line_break(argument_text) {
                    return false;
                }
                line_bytes.push(b' ');
                line_bytes.extend_from_slice(argument_text);
            }
            _ => {
                if command_bytes.len() + 3 > FTP_BUFFER_SIZE {
                    return false;
                }
            }
        }
        line_bytes.extend_from_slice(b"\r\n");
        let (socket_target, timeout_seconds) = {
            let mut state_guard = self.session_state.borrow_mut();
            state_guard.reply_buffer[0] = 0;
            state_guard.extra_offset = None;
            (
                state_guard.get_control_target(),
                state_guard.timeout_seconds,
            )
        };
        ftp_socket::send_socket_bytes(native_context, socket_target, timeout_seconds, &line_bytes)
            == line_bytes.len() as i64
    }

    /// php-src's `ftp_readline()`: the next reply line into the buffer
    /// (its end NUL-terminated), what follows it kept as `extra`.
    fn read_line(&self, native_context: &mut dyn NativeContext) -> bool {
        let mut state_guard = self.session_state.borrow_mut();
        let mut remaining_size = FTP_BUFFER_SIZE as i64;
        let mut received_count: i64 = 0;
        if let Some(extra_offset) = state_guard.extra_offset {
            let extra_length = state_guard.extra_length;
            let extra_end = (extra_offset + extra_length).min(FTP_BUFFER_SIZE);
            state_guard
                .reply_buffer
                .copy_within(extra_offset.min(extra_end)..extra_end, 0);
            received_count = (extra_end - extra_offset.min(extra_end)) as i64;
        }
        let mut data_index = 0usize;
        loop {
            remaining_size -= received_count;
            let mut line_end = data_index;
            while received_count > 0 && line_end < FTP_BUFFER_SIZE {
                let line_byte = state_guard.reply_buffer[line_end];
                if line_byte == b'\r' || line_byte == b'\n' {
                    state_guard.reply_buffer[line_end] = 0;
                    let mut extra_offset = line_end + 1;
                    if line_byte == b'\r'
                        && received_count > 1
                        && state_guard.reply_buffer.get(line_end + 1) == Some(&b'\n')
                    {
                        extra_offset += 1;
                        received_count -= 1;
                    }
                    received_count -= 1;
                    state_guard.extra_length = received_count as usize;
                    state_guard.extra_offset = (received_count != 0).then_some(extra_offset);
                    return true;
                }
                received_count -= 1;
                line_end += 1;
            }
            data_index = line_end;
            if remaining_size < 2 {
                if let Some(end_byte) = state_guard.reply_buffer.get_mut(data_index) {
                    *end_byte = 0;
                }
                return false;
            }
            let read_length = ((remaining_size - 1) as usize).min(FTP_BUFFER_SIZE - data_index);
            let socket_target = state_guard.get_control_target();
            let timeout_seconds = state_guard.timeout_seconds;
            drop(state_guard);
            let mut read_buffer = vec![0u8; read_length];
            let read_count = ftp_socket::receive_socket_bytes(
                native_context,
                socket_target,
                timeout_seconds,
                &mut read_buffer,
            );
            state_guard = self.session_state.borrow_mut();
            if read_count < 1 {
                if let Some(end_byte) = state_guard.reply_buffer.get_mut(data_index) {
                    *end_byte = 0;
                }
                return false;
            }
            let read_count = read_count as usize;
            state_guard.reply_buffer[data_index..data_index + read_count]
                .copy_from_slice(&read_buffer[..read_count]);
            received_count = read_count as i64;
        }
    }

    /// php-src's `ftp_getresp()`: reads lines up to the status line
    /// (`ddd `), keeps its code and leaves its text in the buffer.
    fn read_response(&self, native_context: &mut dyn NativeContext) -> bool {
        self.session_state.borrow_mut().reply_code = 0;
        loop {
            if !self.read_line(native_context) {
                return false;
            }
            if is_status_line(&self.session_state.borrow().reply_buffer) {
                break;
            }
        }
        let mut state_guard = self.session_state.borrow_mut();
        let reply_buffer = &state_guard.reply_buffer;
        state_guard.reply_code = 100 * i32::from(reply_buffer[0] - b'0')
            + 10 * i32::from(reply_buffer[1] - b'0')
            + i32::from(reply_buffer[2] - b'0');
        state_guard.reply_buffer.copy_within(4.., 0);
        if let Some(extra_offset) = state_guard.extra_offset {
            state_guard.extra_offset = Some(extra_offset.saturating_sub(4));
        }
        true
    }

    /// php-src's `ftp_type()`.
    fn set_transfer_type(
        &self,
        native_context: &mut dyn NativeContext,
        transfer_type: i64,
    ) -> bool {
        if self.session_state.borrow().transfer_type == transfer_type {
            return true;
        }
        let type_text: &[u8] = match transfer_type {
            ASCII_TYPE => b"A",
            IMAGE_TYPE => b"I",
            _ => return false,
        };
        if !self.put_command(native_context, b"TYPE", Some(type_text)) {
            return false;
        }
        if !self.read_response(native_context) || self.get_reply_code() != 200 {
            return false;
        }
        self.session_state.borrow_mut().transfer_type = transfer_type;
        true
    }

    /// php-src's `ftp_getdata()`: a passive data connection, or a listening
    /// socket announced with `PORT` (or `EPRT` over IPv6).
    fn open_data_channel(&self, native_context: &mut dyn NativeContext) -> bool {
        let passive_state = self.session_state.borrow().passive_state;
        if passive_state != 0 && !self.set_passive(native_context, true) {
            return false;
        }
        let (local_address, passive_state, passive_address, timeout_seconds) = {
            let state_guard = self.session_state.borrow();
            (
                state_guard.local_address,
                state_guard.passive_state,
                state_guard.passive_address,
                state_guard.timeout_seconds,
            )
        };
        let address_family = i32::from(local_address.ss_family);
        // SAFETY: creates a new socket.
        let file_descriptor =
            unsafe { libc::socket(address_family, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
        if file_descriptor < 0 {
            let error_number = ftp_socket::read_error_number();
            native_context.report_warning(&format!(
                "socket() failed: {} ({error_number})",
                describe_socket_error(error_number)
            ));
            return false;
        }
        if passive_state != 0 {
            self.session_state.borrow_mut().passive_state = 1;
            let connect_timeout = Duration::from_secs(timeout_seconds.max(0) as u64);
            if let Err(error_number) = ftp_socket::connect_with_timeout(
                file_descriptor,
                &passive_address,
                ftp_socket::get_address_length(&passive_address),
                Some(connect_timeout),
            ) {
                native_context.report_warning(&format!(
                    "php_connect_nonb() failed: {} ({error_number})",
                    describe_socket_error(error_number)
                ));
                ftp_socket::close_descriptor(file_descriptor);
                return false;
            }
            self.set_data_channel(DataChannel {
                listener_descriptor: -1,
                data_descriptor: file_descriptor,
                ssl_handle: std::ptr::null_mut(),
                is_ssl_active: false,
            });
            return true;
        }
        let Some(listen_port) =
            self.listen_for_data(native_context, file_descriptor, address_family)
        else {
            ftp_socket::close_descriptor(file_descriptor);
            return false;
        };
        let (command_bytes, argument_bytes): (&[u8], Vec<u8>) = if address_family == libc::AF_INET6
        {
            // SAFETY: the family says the storage holds a sockaddr_in6.
            let inet_address = unsafe { &*(&raw const local_address).cast::<libc::sockaddr_in6>() };
            let ip_address = std::net::Ipv6Addr::from(inet_address.sin6_addr.s6_addr);
            (
                b"EPRT",
                format!("|2|{ip_address}|{listen_port}|").into_bytes(),
            )
        } else {
            // SAFETY: an IPv4 control connection's address is a sockaddr_in.
            let inet_address = unsafe { &*(&raw const local_address).cast::<libc::sockaddr_in>() };
            let ip_bytes = inet_address.sin_addr.s_addr.to_ne_bytes();
            let port_bytes = listen_port.to_be_bytes();
            (
                b"PORT",
                format!(
                    "{},{},{},{},{},{}",
                    ip_bytes[0],
                    ip_bytes[1],
                    ip_bytes[2],
                    ip_bytes[3],
                    port_bytes[0],
                    port_bytes[1]
                )
                .into_bytes(),
            )
        };
        if !self.put_command(native_context, command_bytes, Some(&argument_bytes))
            || !self.read_response(native_context)
            || self.get_reply_code() != 200
        {
            ftp_socket::close_descriptor(file_descriptor);
            return false;
        }
        self.set_data_channel(DataChannel {
            listener_descriptor: file_descriptor,
            data_descriptor: -1,
            ssl_handle: std::ptr::null_mut(),
            is_ssl_active: false,
        });
        true
    }

    /// The bind, `getsockname()` and listen of an active data connection:
    /// its port.
    fn listen_for_data(
        &self,
        native_context: &mut dyn NativeContext,
        file_descriptor: i32,
        address_family: i32,
    ) -> Option<u16> {
        // SAFETY: a zeroed sockaddr_storage is valid storage for any address.
        let mut bind_address: libc::sockaddr_storage = unsafe { std::mem::zeroed() };
        bind_address.ss_family = address_family as libc::sa_family_t;
        let mut address_length = ftp_socket::get_address_length(&bind_address);
        // SAFETY: binds to an address valid for its length.
        if unsafe {
            libc::bind(
                file_descriptor,
                (&raw const bind_address).cast::<libc::sockaddr>(),
                address_length,
            )
        } != 0
        {
            report_call_failure(native_context, "bind()");
            return None;
        }
        // SAFETY: the storage and its length are valid.
        if unsafe {
            libc::getsockname(
                file_descriptor,
                (&raw mut bind_address).cast::<libc::sockaddr>(),
                &mut address_length,
            )
        } != 0
        {
            report_call_failure(native_context, "getsockname()");
            return None;
        }
        // SAFETY: listens on a bound socket.
        if unsafe { libc::listen(file_descriptor, 5) } != 0 {
            report_call_failure(native_context, "listen()");
            return None;
        }
        let listen_port = if address_family == libc::AF_INET6 {
            // SAFETY: the family says the storage holds a sockaddr_in6.
            u16::from_be(
                unsafe { &*(&raw const bind_address).cast::<libc::sockaddr_in6>() }.sin6_port,
            )
        } else {
            // SAFETY: the family says the storage holds a sockaddr_in.
            u16::from_be(
                unsafe { &*(&raw const bind_address).cast::<libc::sockaddr_in>() }.sin_port,
            )
        };
        Some(listen_port)
    }

    fn set_data_channel(&self, data_channel: DataChannel) {
        let old_channel = self
            .session_state
            .borrow_mut()
            .data_channel
            .replace(data_channel);
        if let Some(old_channel) = old_channel {
            ftp_socket::free_handle(old_channel.ssl_handle);
            ftp_socket::close_descriptor(old_channel.listener_descriptor);
            ftp_socket::close_descriptor(old_channel.data_descriptor);
        }
    }

    /// php-src's `data_accept()`: accepts an active data connection, then
    /// turns TLS on when the connection protects its data.
    fn accept_data_channel(&self, native_context: &mut dyn NativeContext) -> bool {
        let (listener_descriptor, data_descriptor, timeout_seconds) = {
            let state_guard = self.session_state.borrow();
            let Some(data_channel) = &state_guard.data_channel else {
                return false;
            };
            (
                data_channel.listener_descriptor,
                data_channel.data_descriptor,
                state_guard.timeout_seconds,
            )
        };
        let mut data_descriptor = data_descriptor;
        if data_descriptor == -1 {
            data_descriptor =
                ftp_socket::accept_socket(native_context, listener_descriptor, timeout_seconds);
            ftp_socket::close_descriptor(listener_descriptor);
            let mut state_guard = self.session_state.borrow_mut();
            let Some(data_channel) = state_guard.data_channel.as_mut() else {
                ftp_socket::close_descriptor(data_descriptor);
                return false;
            };
            data_channel.listener_descriptor = -1;
            data_channel.data_descriptor = data_descriptor;
            if data_descriptor == -1 {
                return false;
            }
        }
        let (uses_ssl, uses_ssl_for_data, is_old_ssl, control_handle, ssl_context) = {
            let state_guard = self.session_state.borrow();
            (
                state_guard.uses_ssl,
                state_guard.uses_ssl_for_data,
                state_guard.is_old_ssl,
                state_guard.ssl_handle,
                state_guard.ssl_context,
            )
        };
        if !(uses_ssl && uses_ssl_for_data) {
            return true;
        }
        if ssl_context.is_null() {
            native_context
                .report_warning("data_accept: failed to retrieve the existing SSL context");
            return false;
        }
        let ssl_handle =
            ftp_socket::create_client_handle(ssl_context, data_descriptor, &self.session_slot);
        if ssl_handle.is_null() {
            native_context.report_warning("data_accept: failed to create the SSL handle");
            return false;
        }
        if is_old_ssl {
            ftp_socket::copy_session_id(ssl_handle, control_handle);
        }
        let ssl_session = self.session_slot.get();
        if ssl_session.is_null() {
            native_context.report_warning(
                "data_accept: failed to retrieve the existing SSL session from the control connection. \
                 The server does not support TLS session resumption on the data connection, \
                 which is necessary to protect against session data stealing. \
                 PHP does not support such configuration.",
            );
            ftp_socket::free_handle(ssl_handle);
            return false;
        }
        if !ftp_socket::set_handle_session(ssl_handle, ssl_session) {
            native_context.report_warning("data_accept: failed to set the existing SSL session");
            ftp_socket::free_handle(ssl_handle);
            return false;
        }
        if !ftp_socket::run_client_handshake(ssl_handle, data_descriptor) {
            native_context.report_warning("data_accept: SSL/TLS handshake failed");
            ftp_socket::shut_down_and_free(ssl_handle);
            return false;
        }
        let mut state_guard = self.session_state.borrow_mut();
        match state_guard.data_channel.as_mut() {
            Some(data_channel) => {
                data_channel.ssl_handle = ssl_handle;
                data_channel.is_ssl_active = true;
                true
            }
            None => {
                ftp_socket::free_handle(ssl_handle);
                false
            }
        }
    }

    /// php-src's `data_close()`.
    fn close_data_channel(&self, native_context: &mut dyn NativeContext) {
        let Some(data_channel) = self.session_state.borrow_mut().data_channel.take() else {
            return;
        };
        if data_channel.listener_descriptor != -1 {
            ftp_socket::close_descriptor(data_channel.listener_descriptor);
        }
        if data_channel.data_descriptor != -1 && data_channel.is_ssl_active {
            ftp_socket::shut_down_tls(
                native_context,
                data_channel.data_descriptor,
                data_channel.ssl_handle,
            );
        } else {
            ftp_socket::free_handle(data_channel.ssl_handle);
        }
        ftp_socket::close_descriptor(data_channel.data_descriptor);
    }

    fn get_data_descriptor(&self) -> i32 {
        self.session_state
            .borrow()
            .data_channel
            .as_ref()
            .map_or(-1, |data_channel| data_channel.data_descriptor)
    }

    /// php-src's `my_recv()` on the data connection.
    fn receive_data(&self, native_context: &mut dyn NativeContext, read_buffer: &mut [u8]) -> i64 {
        let (socket_target, timeout_seconds) = {
            let state_guard = self.session_state.borrow();
            (state_guard.get_data_target(), state_guard.timeout_seconds)
        };
        ftp_socket::receive_socket_bytes(
            native_context,
            socket_target,
            timeout_seconds,
            read_buffer,
        )
    }

    /// php-src's `my_send()` on the data connection: whether all went.
    fn send_data(&self, native_context: &mut dyn NativeContext, sent_bytes: &[u8]) -> bool {
        let (socket_target, timeout_seconds) = {
            let state_guard = self.session_state.borrow();
            (state_guard.get_data_target(), state_guard.timeout_seconds)
        };
        ftp_socket::send_socket_bytes(native_context, socket_target, timeout_seconds, sent_bytes)
            == sent_bytes.len() as i64
    }

    /// `REST <position>` when the position is past the start.
    fn send_restart(&self, native_context: &mut dyn NativeContext, restart_position: i64) -> bool {
        if restart_position <= 0 {
            return true;
        }
        let position_text = restart_position.to_string();
        self.put_command(native_context, b"REST", Some(position_text.as_bytes()))
            && self.read_response(native_context)
            && self.get_reply_code() == 350
    }

    /// The body of `ftp_get()` up to its `bail:`.
    fn receive_file(
        &self,
        native_context: &mut dyn NativeContext,
        output_stream: &PhpStream,
        path_bytes: &[u8],
        transfer_type: i64,
        resume_position: i64,
    ) -> bool {
        if !self.set_transfer_type(native_context, transfer_type)
            || !self.open_data_channel(native_context)
            || !self.send_restart(native_context, resume_position)
            || !self.put_command(native_context, b"RETR", Some(path_bytes))
            || !self.read_response(native_context)
            || !matches!(self.get_reply_code(), 150 | 125)
            || !self.accept_data_channel(native_context)
        {
            return false;
        }
        let mut read_buffer = vec![0u8; FTP_BUFFER_SIZE];
        loop {
            let received_count = self.receive_data(native_context, &mut read_buffer);
            if received_count == 0 {
                break;
            }
            if received_count < 0 {
                return false;
            }
            let received_bytes = &read_buffer[..received_count as usize];
            if transfer_type == ASCII_TYPE {
                write_ascii_chunk(native_context, output_stream, received_bytes);
            } else if output_stream.write_bytes(native_context, received_bytes)
                != Some(received_bytes.len())
            {
                return false;
            }
        }
        self.close_data_channel(native_context);
        self.read_response(native_context) && matches!(self.get_reply_code(), 226 | 250)
    }

    /// The type, data connection, `REST` and store command a store starts
    /// with, up to the accepted data connection.
    fn open_store(
        &self,
        native_context: &mut dyn NativeContext,
        command_bytes: &[u8],
        path_bytes: &[u8],
        transfer_type: i64,
        start_position: i64,
    ) -> bool {
        self.set_transfer_type(native_context, transfer_type)
            && self.open_data_channel(native_context)
            && self.send_restart(native_context, start_position)
            && self.put_command(native_context, command_bytes, Some(path_bytes))
            && self.read_response(native_context)
            && matches!(self.get_reply_code(), 150 | 125)
            && self.accept_data_channel(native_context)
    }

    /// The body of `ftp_put()` and `ftp_append()` up to their `bail:`.
    fn send_file(
        &self,
        native_context: &mut dyn NativeContext,
        command_bytes: &[u8],
        path_bytes: &[u8],
        input_stream: &PhpStream,
        transfer_type: i64,
        start_position: i64,
    ) -> bool {
        if !self.open_store(
            native_context,
            command_bytes,
            path_bytes,
            transfer_type,
            start_position,
        ) || !self.send_stream_data(native_context, input_stream, transfer_type, false)
        {
            return false;
        }
        self.close_data_channel(native_context);
        self.read_response(native_context) && matches!(self.get_reply_code(), 226 | 250 | 200)
    }

    /// php-src's `ftp_send_stream_to_data_socket()`: the stream's bytes to
    /// the data connection, its lines ending in CRLF for ASCII; with
    /// `sends_once`, one buffer only.
    fn send_stream_data(
        &self,
        native_context: &mut dyn NativeContext,
        input_stream: &PhpStream,
        transfer_type: i64,
        sends_once: bool,
    ) -> bool {
        if transfer_type != ASCII_TYPE {
            while !input_stream.is_at_end(native_context) {
                let Some(chunk_bytes) = input_stream.read_bytes(native_context, FTP_BUFFER_SIZE)
                else {
                    return false;
                };
                if chunk_bytes.is_empty() {
                    break;
                }
                if !self.send_data(native_context, &chunk_bytes) {
                    return false;
                }
                if sends_once {
                    break;
                }
            }
            return true;
        }
        let mut send_buffer = vec![0u8; FTP_BUFFER_SIZE + 1];
        let mut buffer_offset = 0usize;
        while !input_stream.is_at_end(native_context) {
            let Some(line_bytes) =
                input_stream.read_line(native_context, Some(FTP_BUFFER_SIZE - buffer_offset))
            else {
                break;
            };
            if line_bytes.is_empty() {
                break;
            }
            send_buffer[buffer_offset..buffer_offset + line_bytes.len()]
                .copy_from_slice(&line_bytes);
            buffer_offset += line_bytes.len() - 1;
            if send_buffer[buffer_offset] == b'\n' {
                send_buffer[buffer_offset] = b'\r';
                buffer_offset += 1;
                send_buffer[buffer_offset] = b'\n';
            }
            buffer_offset += 1;
            if FTP_BUFFER_SIZE - buffer_offset.min(FTP_BUFFER_SIZE) < 2 {
                if !self.send_data(native_context, &send_buffer[..buffer_offset]) {
                    return false;
                }
                buffer_offset = 0;
                if sends_once {
                    break;
                }
            }
        }
        buffer_offset == 0 || self.send_data(native_context, &send_buffer[..buffer_offset])
    }

    /// The body of `ftp_nb_get()` up to the accepted data connection.
    fn prepare_nonblocking_get(
        &self,
        native_context: &mut dyn NativeContext,
        path_bytes: &[u8],
        transfer_type: i64,
        resume_position: i64,
    ) -> bool {
        let has_data_channel = self.session_state.borrow().data_channel.is_some();
        if has_data_channel {
            self.close_data_channel(native_context);
            if !self.read_response(native_context) || !matches!(self.get_reply_code(), 226 | 250) {
                return false;
            }
        }
        self.set_transfer_type(native_context, transfer_type)
            && self.open_data_channel(native_context)
            && self.send_restart(native_context, resume_position)
            && self.put_command(native_context, b"RETR", Some(path_bytes))
            && self.read_response(native_context)
            && matches!(self.get_reply_code(), 150 | 125)
            && self.accept_data_channel(native_context)
    }

    /// The `bail:` of the "non-blocking" continuations.
    fn fail_nonblocking(&self, native_context: &mut dyn NativeContext) -> i64 {
        {
            let mut state_guard = self.session_state.borrow_mut();
            state_guard.is_nonblocking = false;
            state_guard.is_in_use = false;
        }
        self.close_data_channel(native_context);
        TRANSFER_FAILED
    }

    /// The `genlist` transfer: `Some(None)` when the server answered `226`
    /// without a data connection, `None` when it failed (the data
    /// connection is still to be closed).
    fn receive_listing(
        &self,
        native_context: &mut dyn NativeContext,
        command_bytes: &[u8],
        path_bytes: &[u8],
    ) -> Option<Option<Vec<u8>>> {
        if !self.set_transfer_type(native_context, ASCII_TYPE)
            || !self.open_data_channel(native_context)
            || !self.put_command(native_context, command_bytes, Some(path_bytes))
            || !self.read_response(native_context)
            || !matches!(self.get_reply_code(), 150 | 125 | 226)
        {
            return None;
        }
        if self.get_reply_code() == 226 {
            self.close_data_channel(native_context);
            return Some(None);
        }
        if !self.accept_data_channel(native_context) {
            return None;
        }
        let mut listing_bytes = Vec::new();
        let mut read_buffer = vec![0u8; FTP_BUFFER_SIZE];
        loop {
            let received_count = self.receive_data(native_context, &mut read_buffer);
            if received_count == 0 {
                break;
            }
            if received_count < 0 {
                return None;
            }
            listing_bytes.extend_from_slice(&read_buffer[..received_count as usize]);
        }
        self.close_data_channel(native_context);
        Some(Some(listing_bytes))
    }
}

impl Drop for FtpSession {
    fn drop(&mut self) {
        self.release_descriptors();
    }
}

impl SessionState {
    /// The control connection, through TLS once it is on.
    fn get_control_target(&self) -> SocketTarget {
        SocketTarget {
            file_descriptor: self.control_descriptor,
            ssl_handle: if self.uses_ssl && self.is_ssl_active {
                self.ssl_handle
            } else {
                std::ptr::null_mut()
            },
        }
    }

    /// The data connection, through TLS when it has it.
    fn get_data_target(&self) -> SocketTarget {
        match &self.data_channel {
            Some(data_channel) => SocketTarget {
                file_descriptor: data_channel.data_descriptor,
                ssl_handle: if self.uses_ssl && self.uses_ssl_for_data && data_channel.is_ssl_active
                {
                    data_channel.ssl_handle
                } else {
                    std::ptr::null_mut()
                },
            },
            None => SocketTarget {
                file_descriptor: -1,
                ssl_handle: std::ptr::null_mut(),
            },
        }
    }
}

/// php-src's ASCII conversion of `ftp_get()`: CRLF becomes LF and a lone
/// CR is dropped, written piece by piece as php-src writes it.
fn write_ascii_chunk(
    native_context: &mut dyn NativeContext,
    output_stream: &PhpStream,
    chunk_bytes: &[u8],
) {
    let mut piece_start = 0;
    while let Some(return_offset) = chunk_bytes[piece_start..]
        .iter()
        .position(|chunk_byte| *chunk_byte == b'\r')
    {
        let mut return_index = piece_start + return_offset;
        output_stream.write_bytes(native_context, &chunk_bytes[piece_start..return_index]);
        if return_index + 1 < chunk_bytes.len() && chunk_bytes[return_index + 1] == b'\n' {
            return_index += 1;
            output_stream.write_bytes(native_context, b"\n");
        }
        piece_start = return_index + 1;
        if piece_start >= chunk_bytes.len() {
            break;
        }
    }
    if piece_start < chunk_bytes.len() {
        output_stream.write_bytes(native_context, &chunk_bytes[piece_start..]);
    }
}

/// Whether the buffer starts with a status line (`ddd `).
fn is_status_line(reply_buffer: &[u8]) -> bool {
    reply_buffer.len() > 3
        && reply_buffer[..3].iter().all(u8::is_ascii_digit)
        && reply_buffer[3] == b' '
}

fn has_line_break(text_bytes: &[u8]) -> bool {
    text_bytes
        .iter()
        .any(|text_byte| *text_byte == b'\r' || *text_byte == b'\n')
}

/// php-src's warning for a failed socket call: "bind() failed: ... (98)".
fn report_call_failure(native_context: &mut dyn NativeContext, call_name: &str) {
    let error_number = ftp_socket::read_error_number();
    native_context.report_warning(&format!(
        "{call_name} failed: {} ({error_number})",
        describe_socket_error(error_number)
    ));
}

/// The port of an `EPSV` reply (`(|||port|)`, any delimiter), as
/// php-src's `ftp_pasv()` reads it.
fn parse_extended_passive_port(reply_text: &[u8]) -> Option<u16> {
    let open_index = reply_text
        .iter()
        .position(|reply_byte| *reply_byte == b'(')?;
    let mut text_index = open_index + 1;
    let delimiter_byte = reply_text.get(text_index).copied().unwrap_or(0);
    let mut delimiter_count = 0;
    while text_index < reply_text.len() && delimiter_count < 3 {
        if reply_text[text_index] == delimiter_byte {
            delimiter_count += 1;
        }
        text_index += 1;
    }
    let (port_value, number_length) = scan_c_unsigned(&reply_text[text_index..])?;
    let end_byte = reply_text
        .get(text_index + number_length)
        .copied()
        .unwrap_or(0);
    if end_byte != delimiter_byte {
        return None;
    }
    Some(port_value as u16)
}

/// C's `strtoul(text, &end, 10)`: the value and how many bytes it took,
/// `None` when it took none.
fn scan_c_unsigned(text_bytes: &[u8]) -> Option<(u64, usize)> {
    let mut text_index = 0;
    while text_index < text_bytes.len() && is_c_space(text_bytes[text_index]) {
        text_index += 1;
    }
    let mut is_negative = false;
    if let Some(sign_byte @ (b'+' | b'-')) = text_bytes.get(text_index) {
        is_negative = *sign_byte == b'-';
        text_index += 1;
    }
    let digit_start = text_index;
    let mut parsed_value: u64 = 0;
    let mut has_overflow = false;
    while let Some(digit_byte) = text_bytes
        .get(text_index)
        .filter(|digit_byte| digit_byte.is_ascii_digit())
    {
        match parsed_value
            .checked_mul(10)
            .and_then(|scaled_value| scaled_value.checked_add(u64::from(digit_byte - b'0')))
        {
            Some(next_value) => parsed_value = next_value,
            None => has_overflow = true,
        }
        text_index += 1;
    }
    if text_index == digit_start {
        return None;
    }
    if has_overflow {
        return Some((u64::MAX, text_index));
    }
    Some((
        if is_negative {
            parsed_value.wrapping_neg()
        } else {
            parsed_value
        },
        text_index,
    ))
}

/// C's `isspace()`.
fn is_c_space(text_byte: u8) -> bool {
    matches!(text_byte, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
}

/// php-src's `sscanf(ptr, "%lu,%lu,%lu,%lu,%lu,%lu", ...)` of a `PASV`
/// reply, each number cut to a byte.
fn scan_unsigned_list(text_bytes: &[u8]) -> Option<[u8; 6]> {
    let mut number_items = [0u8; 6];
    let mut text_index = 0;
    for (number_index, number_item) in number_items.iter_mut().enumerate() {
        if number_index > 0 {
            if text_bytes.get(text_index) != Some(&b',') {
                return None;
            }
            text_index += 1;
        }
        let (parsed_value, number_length) = scan_c_unsigned(&text_bytes[text_index..])?;
        *number_item = parsed_value as u8;
        text_index += number_length;
    }
    Some(number_items)
}

/// php-src's `sscanf(ptr, "%4d%2d%2d%2d%2d%2d", ...)` of an `MDTM` reply.
fn scan_time_parts(text_bytes: &[u8]) -> Option<[i32; 6]> {
    let mut time_parts = [0i32; 6];
    let mut text_index = 0;
    for (part_index, time_part) in time_parts.iter_mut().enumerate() {
        let field_width = if part_index == 0 { 4 } else { 2 };
        while text_index < text_bytes.len() && is_c_space(text_bytes[text_index]) {
            text_index += 1;
        }
        let field_start = text_index;
        let mut is_negative = false;
        if let Some(sign_byte @ (b'+' | b'-')) = text_bytes.get(text_index) {
            is_negative = *sign_byte == b'-';
            text_index += 1;
        }
        let digit_start = text_index;
        let mut parsed_value: i32 = 0;
        while text_index - field_start < field_width
            && let Some(digit_byte) = text_bytes
                .get(text_index)
                .filter(|digit_byte| digit_byte.is_ascii_digit())
        {
            parsed_value = parsed_value * 10 + i32::from(digit_byte - b'0');
            text_index += 1;
        }
        if text_index == digit_start {
            return None;
        }
        *time_part = if is_negative {
            -parsed_value
        } else {
            parsed_value
        };
    }
    Some(time_parts)
}

/// The time computation of php-src's `ftp_mdtm()`: the parts read as UTC
/// through `mktime()` and the current GMT offset.
fn convert_utc_time(time_parts: [i32; 6]) -> i64 {
    // SAFETY: plain C library time calls on valid structs.
    unsafe {
        let mut broken_time: libc::tm = std::mem::zeroed();
        broken_time.tm_year = time_parts[0] - 1900;
        broken_time.tm_mon = time_parts[1] - 1;
        broken_time.tm_mday = time_parts[2];
        broken_time.tm_hour = time_parts[3];
        broken_time.tm_min = time_parts[4];
        broken_time.tm_sec = time_parts[5];
        broken_time.tm_isdst = -1;
        let current_stamp = libc::time(std::ptr::null_mut());
        let mut gmt_time: libc::tm = std::mem::zeroed();
        if libc::gmtime_r(&current_stamp, &mut gmt_time).is_null() {
            return -1;
        }
        gmt_time.tm_isdst = -1;
        let gmt_offset = current_stamp - libc::mktime(&mut gmt_time);
        broken_time.tm_sec = broken_time.tm_sec.wrapping_add(gmt_offset as i32);
        broken_time.tm_isdst = gmt_time.tm_isdst;
        libc::mktime(&mut broken_time)
    }
}

/// C's `strtol(text, NULL, 10)` (php-src's `ZEND_ATOL()`).
fn parse_c_long(text_bytes: &[u8]) -> i64 {
    let mut text_index = 0;
    while text_index < text_bytes.len() && is_c_space(text_bytes[text_index]) {
        text_index += 1;
    }
    let mut is_negative = false;
    if let Some(sign_byte @ (b'+' | b'-')) = text_bytes.get(text_index) {
        is_negative = *sign_byte == b'-';
        text_index += 1;
    }
    let mut parsed_value: i64 = 0;
    for digit_byte in text_bytes[text_index..]
        .iter()
        .take_while(|digit_byte| digit_byte.is_ascii_digit())
    {
        let digit_value = i64::from(digit_byte - b'0');
        parsed_value = if is_negative {
            parsed_value.saturating_mul(10).saturating_sub(digit_value)
        } else {
            parsed_value.saturating_mul(10).saturating_add(digit_value)
        };
    }
    parsed_value
}
