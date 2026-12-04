//! The `mysqli` class and the procedural functions on a connection,
//! ported from php-src's `mysqli_nonapi.c` (connecting, `mysqli_query()`,
//! `mysqli_multi_query()`, charsets, transactions) and `mysqli_api.c`.

use std::cell::RefCell;
use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, DiagnosticLevel, NativeContext, NativeContextShortcut, NativeError, NativeResult,
    ObjectHandle, PhpArray, PhpString, PhpValue,
};
use nphp_mysqlnd::mysql_charset;
use nphp_mysqlnd::mysql_protocol::{
    self, CommandFailed, ErrorInfo, FieldInfo, MysqlSession, ResultHeader,
};

use crate::mysqli_object::{
    ClientHandle, LinkState, MysqliCall, ObjectStatus, REPORT_INDEX, ResourceData, SharedLink,
    convert_affected_rows, convert_unsigned_count, fetch_link_resource, find_mysqli_payload,
    get_globals, read_report_mode, report_error_info, report_index_use, report_link_error,
    store_connect_error, store_object_slot, throw_sql_exception, update_object_slot,
};
use crate::result_function::{ResultState, create_result_object};
use crate::{CLIENT_VERSION, CLIENT_VERSION_ID};

/// `MYSQLI_STORE_RESULT`, `MYSQLI_USE_RESULT`, `MYSQLI_ASYNC` and
/// `MYSQLI_STORE_RESULT_COPY_DATA`.
pub const STORE_RESULT: i64 = 0;
pub const USE_RESULT: i64 = 1;
const ASYNC_FLAG: i64 = 8;
const STORE_RESULT_COPY_DATA: i64 = 16;

/// The `MYSQLI_OPT_*` options `mysqli_options()` knows.
const OPT_CONNECT_TIMEOUT: i64 = 0;
const OPT_COMPRESS: i64 = 1;
const OPT_NAMED_PIPE: i64 = 2;
const INIT_COMMAND: i64 = 3;
const READ_DEFAULT_FILE: i64 = 4;
const READ_DEFAULT_GROUP: i64 = 5;
const SET_CHARSET_NAME: i64 = 7;
const OPT_LOCAL_INFILE: i64 = 8;
const OPT_PROTOCOL: i64 = 9;
const OPT_READ_TIMEOUT: i64 = 11;
const OPT_WRITE_TIMEOUT: i64 = 12;
const OPT_SSL_VERIFY_SERVER_CERT: i64 = 21;
const SERVER_PUBLIC_KEY: i64 = 35;
const OPT_CAN_HANDLE_EXPIRED_PASSWORDS: i64 = 37;
const OPT_LOAD_DATA_LOCAL_DIR: i64 = 43;
const OPT_INT_AND_FLOAT_NATIVE: i64 = 201;
const OPT_NET_CMD_BUFFER_SIZE: i64 = 202;
const OPT_NET_READ_BUFFER_SIZE: i64 = 203;

/// `MYSQLI_TRANS_*`.
const TRANS_START_WITH_CONSISTENT_SNAPSHOT: i64 = 1;
const TRANS_START_READ_WRITE: i64 = 2;
const TRANS_START_READ_ONLY: i64 = 4;
const TRANS_COR_AND_CHAIN: i64 = 1;
const TRANS_COR_AND_NO_CHAIN: i64 = 2;
const TRANS_COR_RELEASE: i64 = 4;
const TRANS_COR_NO_RELEASE: i64 = 8;

// ---- connecting ----

/// `mysqli_connect()`.
/// `mysqli::connect()` is the same function: its `$this` is the link.
pub fn run_connect(native_context: &mut dyn NativeContext) -> NativeResult {
    connect_common(native_context, false, false)
}

/// `mysqli::__construct()`.
pub fn run_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    connect_common(native_context, false, true)
}

/// `mysqli_real_connect()` and `mysqli::real_connect()`.
pub fn run_real_connect(native_context: &mut dyn NativeContext) -> NativeResult {
    connect_common(native_context, true, false)
}

/// `mysqli_init()`.
pub fn run_init(native_context: &mut dyn NativeContext) -> NativeResult {
    let link_object = native_context.create_bare_object("mysqli")?;
    initialize_link_object(&link_object);
    Ok(PhpValue::Object(link_object))
}

/// `mysqli::init()` (deprecated).
pub fn run_init_method(native_context: &mut dyn NativeContext) -> NativeResult {
    if let Some(this_object) = native_context.get_this_object() {
        let has_slot =
            update_object_slot(&this_object, |object_slot| object_slot.is_some()).unwrap_or(false);
        if !has_slot {
            initialize_link_object(&this_object);
        }
    }
    Ok(PhpValue::Null)
}

/// php-src's `php_mysqli_init()`: a fresh, unconnected handle.
fn initialize_link_object(link_object: &ObjectHandle) {
    let shared_link = Rc::new(RefCell::new(LinkState {
        client_handle: Some(ClientHandle::create_unconnected()),
        is_multi_query: false,
        async_fetch_mode: STORE_RESULT,
    }));
    store_object_slot(
        link_object,
        ObjectStatus::Initialized,
        ResourceData::Link(shared_link),
    );
}

/// The link of an object, if it has one (php-src's `Z_MYSQLI_P(object)->ptr`).
fn find_object_link(link_object: &ObjectHandle) -> Option<(ObjectStatus, SharedLink)> {
    update_object_slot(link_object, |object_slot| match object_slot {
        Some(resource_slot) => match &resource_slot.resource_data {
            ResourceData::Link(shared_link) => {
                Some((resource_slot.object_status, shared_link.clone()))
            }
            _ => None,
        },
        None => None,
    })
    .flatten()
}

/// Sets an object's status (`MYSQLI_SET_STATUS`).
fn store_object_status(link_object: &ObjectHandle, object_status: ObjectStatus) {
    update_object_slot(link_object, |object_slot| {
        if let Some(resource_slot) = object_slot {
            resource_slot.object_status = object_status;
        }
    });
}

/// The value of a `mysqli.*` setting, `None` for no value or the empty
/// string.
fn read_ini_bytes(native_context: &dyn NativeContext, setting_name: &str) -> Option<Vec<u8>> {
    native_context
        .read_ini_value(setting_name)
        .map(|ini_value| ini_value.get_byte_slice().to_vec())
        .filter(|ini_bytes| !ini_bytes.is_empty())
}

fn read_ini_number(native_context: &dyn NativeContext, setting_name: &str) -> i64 {
    read_ini_bytes(native_context, setting_name)
        .map(|ini_bytes| {
            let text_value = String::from_utf8_lossy(&ini_bytes);
            let trimmed_text = text_value.trim();
            let digit_end = trimmed_text
                .char_indices()
                .find(|(char_index, digit_char)| {
                    !(digit_char.is_ascii_digit() || (*char_index == 0 && *digit_char == '-'))
                })
                .map_or(trimmed_text.len(), |(char_index, _)| char_index);
            trimmed_text[..digit_end].parse::<i64>().unwrap_or(0)
        })
        .unwrap_or(0)
}

/// php-src's `mysqli_common_connect()`.
fn connect_common(
    native_context: &mut dyn NativeContext,
    is_real_connect: bool,
    is_in_constructor: bool,
) -> NativeResult {
    let argument_count = native_context.get_argument_count();
    if is_in_constructor && argument_count == 0 {
        let this_object = native_context.get_this_object().ok_or_else(|| {
            NativeError::create_throw("Error", "Using $this when not in object context")
        })?;
        if find_mysqli_payload(&this_object).is_some()
            && update_object_slot(&this_object, |object_slot| object_slot.is_some())
                .unwrap_or(false)
        {
            return Err(NativeError::create_throw(
                "Error",
                "Cannot call constructor twice",
            ));
        }
        initialize_link_object(&this_object);
        return Ok(PhpValue::Null);
    }
    let (link_object, argument_offset): (Option<ObjectHandle>, usize) = if is_real_connect {
        let mysqli_call = MysqliCall::read_call(native_context)?;
        (Some(mysqli_call.target_object), mysqli_call.argument_offset)
    } else {
        (native_context.get_this_object(), 0)
    };
    let read_text = |argument_index: usize| -> Option<Vec<u8>> {
        match native_context
            .read_argument(argument_offset + argument_index)
            .resolve_reference()
        {
            PhpValue::String(string_value) => Some(string_value.get_byte_slice().to_vec()),
            _ => None,
        }
    };
    let mut host_name = read_text(0);
    let mut user_name = read_text(1);
    let mut password_bytes = read_text(2);
    let database_name = read_text(3);
    let port_number = match native_context
        .read_argument(argument_offset + 4)
        .resolve_reference()
    {
        PhpValue::Int(port_number) => Some(port_number),
        _ => None,
    };
    let mut socket_path = read_text(5);
    let mut connect_flags = if is_real_connect {
        match native_context
            .read_argument(argument_offset + 6)
            .resolve_reference()
        {
            PhpValue::Int(flag_bits) => flag_bits,
            _ => 0,
        }
    } else {
        0
    };
    connect_flags |= i64::from(mysql_protocol::CLIENT_MULTI_RESULTS);
    if is_real_connect {
        connect_flags &= !i64::from(mysql_protocol::CLIENT_MULTI_STATEMENTS);
    }

    let (mut existing_status, existing_link) = match &link_object {
        Some(link_object) => {
            if is_real_connect {
                let (link_status, shared_link) =
                    fetch_link_resource(link_object, ObjectStatus::Initialized)?;
                (Some(link_status), Some(shared_link))
            } else {
                match find_object_link(link_object) {
                    Some((link_status, shared_link)) => {
                        if is_in_constructor {
                            return Err(NativeError::create_throw(
                                "Error",
                                "Cannot call constructor twice",
                            ));
                        }
                        (Some(link_status), Some(shared_link))
                    }
                    None => (None, None),
                }
            }
        }
        None => (None, None),
    };

    if socket_path
        .as_ref()
        .is_none_or(|socket_text| socket_text.is_empty())
    {
        socket_path = read_ini_bytes(native_context, "mysqli.default_socket");
    }
    let port_number = match port_number {
        Some(port_number) if port_number != 0 => port_number,
        _ => read_ini_number(native_context, "mysqli.default_port"),
    };
    if password_bytes.is_none() {
        password_bytes = read_ini_bytes(native_context, "mysqli.default_pw");
    }
    if user_name.is_none() {
        user_name = read_ini_bytes(native_context, "mysqli.default_user");
    }
    if host_name
        .as_ref()
        .is_none_or(|host_text| host_text.is_empty())
    {
        host_name = read_ini_bytes(native_context, "mysqli.default_host");
    }

    let shared_link = existing_link.unwrap_or_else(|| {
        Rc::new(RefCell::new(LinkState {
            client_handle: None,
            is_multi_query: false,
            async_fetch_mode: STORE_RESULT,
        }))
    });
    if let Some(link_status) = existing_status
        && link_status > ObjectStatus::Initialized
    {
        // Already connected: close the connection; the link is not
        // connected any more, even if the new connection fails.
        close_link(native_context, &shared_link, link_status);
        if let Some(link_object) = &link_object {
            store_object_status(link_object, ObjectStatus::Initialized);
        }
        existing_status = Some(ObjectStatus::Initialized);
    }
    let _ = existing_status;

    if let Some(host_text) = &host_name
        && host_text.len() > 2
        && host_text[..2].eq_ignore_ascii_case(b"p:")
    {
        // Persistent connections are kept per request: the link is an
        // ordinary one.
        host_name = Some(host_text[2..].to_vec());
    }

    let max_links = read_ini_number(native_context, "mysqli.max_links");
    let link_count = get_globals(native_context).link_count;
    if max_links != -1 && link_count >= max_links {
        native_context.report_warning(&format!("Too many open links ({link_count})"));
        return Ok(PhpValue::Bool(false));
    }

    let mut client_handle = shared_link
        .borrow_mut()
        .client_handle
        .take()
        .unwrap_or_else(ClientHandle::create_unconnected);
    let mut connect_setting = client_handle.connect_setting.clone();
    connect_setting.host_name = host_name.unwrap_or_default();
    connect_setting.user_name = user_name.unwrap_or_default();
    connect_setting.password_bytes = password_bytes.unwrap_or_default();
    connect_setting.database_name = database_name.unwrap_or_default();
    connect_setting.port_number = port_number as u32;
    connect_setting.socket_path = socket_path;
    let mut client_flags = connect_flags as u32 | connect_setting.client_flags;
    if connect_setting.tls_setting.has_tls_option() {
        client_flags |= mysql_protocol::CLIENT_SSL;
    }
    if client_flags & mysql_protocol::CLIENT_SSL != 0 {
        // The defaults of ext/openssl's stream transport.
        let tls_setting = &mut connect_setting.tls_setting;
        for (ini_name, default_slot) in [
            ("openssl.cafile", &mut tls_setting.default_ca_file),
            ("openssl.capath", &mut tls_setting.default_ca_directory),
        ] {
            *default_slot = native_context
                .read_ini_value(ini_name)
                .map(|ini_value| ini_value.get_byte_slice().to_vec());
        }
    }
    connect_setting.client_flags = client_flags;
    if connect_setting.read_timeout.is_none() {
        // mysqlnd.net_read_timeout, unless MYSQLI_OPT_READ_TIMEOUT set one.
        let read_seconds = read_ini_number(native_context, "mysqlnd.net_read_timeout");
        connect_setting.read_timeout = u64::try_from(read_seconds).ok();
    }

    match MysqlSession::open_session(&connect_setting) {
        Ok(mysql_session) => {
            client_handle.mysql_session = Some(mysql_session);
            client_handle.connect_setting = connect_setting;
            client_handle.error_info = ErrorInfo::create_empty();
            client_handle.pending_field_items = None;
            store_connect_error(native_context, 0, b"");
            {
                let mut link_state = shared_link.borrow_mut();
                link_state.client_handle = Some(client_handle);
                link_state.is_multi_query = false;
            }
            get_globals(native_context).link_count += 1;
            match link_object {
                Some(link_object) => {
                    if find_object_link(&link_object).is_none() {
                        store_object_slot(
                            &link_object,
                            ObjectStatus::Valid,
                            ResourceData::Link(shared_link),
                        );
                    } else {
                        store_object_status(&link_object, ObjectStatus::Valid);
                    }
                    Ok(PhpValue::Bool(true))
                }
                None => {
                    let link_object = native_context.create_bare_object("mysqli")?;
                    store_object_slot(
                        &link_object,
                        ObjectStatus::Valid,
                        ResourceData::Link(shared_link),
                    );
                    Ok(PhpValue::Object(link_object))
                }
            }
        }
        Err(error_info) => {
            store_connect_error(
                native_context,
                error_info.error_number,
                &error_info.error_message,
            );
            client_handle.mysql_session = None;
            client_handle.error_info = error_info.clone();
            if is_real_connect {
                shared_link.borrow_mut().client_handle = Some(client_handle);
            }
            throw_sql_exception(
                native_context,
                &error_info.sql_state,
                i64::from(error_info.error_number),
                &error_info.error_message,
            )?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// php-src's `php_mysqli_close()`: the link count goes down for a
/// connected link, and the handle goes.
pub fn close_link(
    native_context: &mut dyn NativeContext,
    shared_link: &SharedLink,
    link_status: ObjectStatus,
) {
    if link_status > ObjectStatus::Initialized {
        get_globals(native_context).link_count -= 1;
    }
    let closed_handle = shared_link.borrow_mut().client_handle.take();
    drop(closed_handle);
}

/// `mysqli_close()`.
pub fn run_close(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let (link_status, shared_link) =
        fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Initialized)?;
    close_link(native_context, &shared_link, link_status);
    update_object_slot(&mysqli_call.target_object, |object_slot| {
        *object_slot = None
    });
    Ok(PhpValue::Bool(true))
}

/// `mysqli_connect_errno()`.
pub fn run_connect_errno(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(get_globals(native_context).error_number))
}

/// `mysqli_connect_error()`.
pub fn run_connect_error(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(match &get_globals(native_context).error_message {
        Some(error_message) => PhpValue::String(error_message.as_slice().into()),
        None => PhpValue::Null,
    })
}

// ---- running queries ----

/// Runs `session_action` on the link's session; `None` when the handle has
/// no session (it never connected), with mysqlnd's error.
pub fn run_on_session<ResultType>(
    shared_link: &SharedLink,
    session_action: impl FnOnce(&mut MysqlSession) -> ResultType,
) -> Option<ResultType> {
    let mut link_state = shared_link.borrow_mut();
    let client_handle = link_state.client_handle.as_mut()?;
    match client_handle.mysql_session.as_mut() {
        Some(mysql_session) => Some(session_action(mysql_session)),
        None => {
            client_handle.error_info = ErrorInfo::create_client_error(
                mysql_protocol::CR_SERVER_GONE_ERROR,
                mysql_protocol::SERVER_GONE_MESSAGE,
            );
            None
        }
    }
}

/// php-src's `mysql_real_query()`: sends the query and reads its result
/// set header; a result set stays on the line for `store_result()` or
/// `use_result()`. False when it failed (the error is the link's).
pub fn send_link_query(shared_link: &SharedLink, query_bytes: &[u8]) -> bool {
    let mut link_state = shared_link.borrow_mut();
    let Some(client_handle) = link_state.client_handle.as_mut() else {
        return false;
    };
    client_handle.pending_field_items = None;
    let Some(mysql_session) = client_handle.mysql_session.as_mut() else {
        client_handle.error_info = ErrorInfo::create_client_error(
            mysql_protocol::CR_SERVER_GONE_ERROR,
            mysql_protocol::SERVER_GONE_MESSAGE,
        );
        return false;
    };
    match mysql_session.send_query(query_bytes) {
        Ok(ResultHeader::ResultSet(field_items)) => {
            client_handle.pending_field_items = Some(field_items);
            client_handle.is_select_query = true;
            true
        }
        Ok(ResultHeader::Upsert) => {
            client_handle.is_select_query = false;
            true
        }
        Err(CommandFailed) => false,
    }
}

/// `MYSQLI_DISABLE_MQ` and `MYSQLI_ENABLE_MQ`.
fn change_multi_query(shared_link: &SharedLink, is_enabled: bool) {
    let mut link_state = shared_link.borrow_mut();
    if link_state.is_multi_query == is_enabled {
        return;
    }
    if let Some(mysql_session) = link_state
        .client_handle
        .as_mut()
        .and_then(|client_handle| client_handle.mysql_session.as_mut())
    {
        let _ = mysql_session.set_server_option(if is_enabled { 0 } else { 1 });
    }
    link_state.is_multi_query = is_enabled;
}

fn read_server_status(shared_link: &SharedLink) -> u16 {
    run_on_session(shared_link, |mysql_session| mysql_session.server_status).unwrap_or(0)
}

fn read_field_count(shared_link: &SharedLink) -> u32 {
    run_on_session(shared_link, |mysql_session| mysql_session.field_count).unwrap_or(0)
}

/// `mysql_store_result()`: reads the pending result set into a buffered
/// result; `None` when there is none (no error) or reading failed (the
/// link's error).
pub fn store_link_result(shared_link: &SharedLink) -> Option<ResultState> {
    let field_items = take_pending_fields(shared_link)?;
    let row_items = {
        let mut link_state = shared_link.borrow_mut();
        let mysql_session = link_state.client_handle.as_mut()?.mysql_session.as_mut()?;
        let mut row_items = Vec::new();
        loop {
            match mysql_session.read_row_packet() {
                Ok(Some(row_packet)) => {
                    match mysql_session.decode_text_row(&row_packet, &field_items) {
                        Some(cell_items) => row_items.push(cell_items),
                        None => {
                            mysql_session.error_info = ErrorInfo::create_client_error(
                                mysql_protocol::CR_MALFORMED_PACKET,
                                "Malformed packet",
                            );
                            return None;
                        }
                    }
                }
                Ok(None) => break,
                Err(CommandFailed) => return None,
            }
        }
        mysql_session.affected_rows = Some(row_items.len() as u64);
        row_items
    };
    Some(ResultState::create_buffered(
        field_items,
        row_items,
        Some(shared_link.clone()),
    ))
}

/// `mysql_use_result()`: an unbuffered result over the pending result set.
pub fn use_link_result(shared_link: &SharedLink) -> Option<ResultState> {
    let field_items = take_pending_fields(shared_link)?;
    Some(ResultState::create_unbuffered(
        field_items,
        shared_link.clone(),
    ))
}

/// The pending result set's columns (`conn->current_result`), checked as
/// `mysqlnd_conn_data::store_result()` checks them.
fn take_pending_fields(shared_link: &SharedLink) -> Option<Vec<FieldInfo>> {
    let mut link_state = shared_link.borrow_mut();
    let client_handle = link_state.client_handle.as_mut()?;
    let field_items = client_handle.pending_field_items.take()?;
    let mysql_session = client_handle.mysql_session.as_mut()?;
    if !client_handle.is_select_query
        || mysql_session.connection_state != mysql_protocol::ConnectionState::FetchingData
    {
        mysql_session.error_info = ErrorInfo::create_client_error(
            mysql_protocol::CR_COMMANDS_OUT_OF_SYNC,
            mysql_protocol::OUT_OF_SYNC_MESSAGE,
        );
        return None;
    }
    Some(field_items)
}

/// `mysqli_query()`.
pub fn run_query(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let query_bytes = mysqli_call.read_bytes(native_context, 0);
    let result_mode = if mysqli_call.is_passed(native_context, 1) {
        mysqli_call.read_int(native_context, 1)
    } else {
        STORE_RESULT
    };
    if query_bytes.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            mysqli_call.get_argument_number(2),
            "query",
            "must not be empty",
        ));
    }
    if (result_mode & !ASYNC_FLAG) != USE_RESULT
        && STORE_RESULT != (result_mode & !(ASYNC_FLAG | STORE_RESULT_COPY_DATA))
    {
        return Err(mysqli_call.create_value_error(
            native_context,
            3,
            "result_mode",
            "must be either MYSQLI_USE_RESULT or MYSQLI_STORE_RESULT with MYSQLI_ASYNC as an optional bitmask flag",
        ));
    }
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    change_multi_query(&shared_link, false);
    if result_mode & ASYNC_FLAG != 0 {
        // mysqlnd_async_query(): sent now, read by mysqli_reap_async_query().
        let send_result = run_on_session(&shared_link, |mysql_session| {
            mysql_session.send_query_only(&query_bytes)
        });
        if !matches!(send_result, Some(Ok(()))) {
            report_link_error(native_context, &shared_link)?;
            return Ok(PhpValue::Bool(false));
        }
        shared_link.borrow_mut().async_fetch_mode = result_mode & !ASYNC_FLAG;
        return Ok(PhpValue::Bool(true));
    }
    if !send_link_query(&shared_link, &query_bytes) {
        report_link_error(native_context, &shared_link)?;
        return Ok(PhpValue::Bool(false));
    }
    if read_field_count(&shared_link) == 0 {
        if read_report_mode(native_context) & REPORT_INDEX != 0 {
            report_index_use(
                native_context,
                &query_bytes,
                read_server_status(&shared_link),
            )?;
        }
        return Ok(PhpValue::Bool(true));
    }
    let result_state = match result_mode & !(ASYNC_FLAG | STORE_RESULT_COPY_DATA) {
        USE_RESULT => use_link_result(&shared_link),
        _ => store_link_result(&shared_link),
    };
    let Some(result_state) = result_state else {
        report_link_error(native_context, &shared_link)?;
        return Ok(PhpValue::Bool(false));
    };
    if read_report_mode(native_context) & REPORT_INDEX != 0 {
        report_index_use(
            native_context,
            &query_bytes,
            read_server_status(&shared_link),
        )?;
    }
    Ok(PhpValue::Object(create_result_object(
        native_context,
        result_state,
    )?))
}

/// `mysqli_real_query()`.
pub fn run_real_query(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let query_bytes = mysqli_call.read_bytes(native_context, 0);
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    change_multi_query(&shared_link, false);
    if !send_link_query(&shared_link, &query_bytes) {
        report_link_error(native_context, &shared_link)?;
        return Ok(PhpValue::Bool(false));
    }
    if read_field_count(&shared_link) == 0 && read_report_mode(native_context) & REPORT_INDEX != 0 {
        report_index_use(
            native_context,
            &query_bytes,
            read_server_status(&shared_link),
        )?;
    }
    Ok(PhpValue::Bool(true))
}

/// `mysqli_multi_query()`.
pub fn run_multi_query(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let query_bytes = mysqli_call.read_bytes(native_context, 0);
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    change_multi_query(&shared_link, true);
    if !send_link_query(&shared_link, &query_bytes) {
        let error_info = read_link_error(&shared_link);
        report_error_info(native_context, &error_info)?;
        change_multi_query(&shared_link, false);
        store_link_error(&shared_link, error_info);
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

/// `mysqli_reap_async_query()`.
pub fn run_reap_async_query(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    let reap_result = {
        let mut link_state = shared_link.borrow_mut();
        match link_state.client_handle.as_mut() {
            Some(client_handle) => match client_handle.mysql_session.as_mut() {
                Some(mysql_session) => match mysql_session.reap_query() {
                    Ok(ResultHeader::ResultSet(field_items)) => {
                        client_handle.pending_field_items = Some(field_items);
                        client_handle.is_select_query = true;
                        true
                    }
                    Ok(ResultHeader::Upsert) => {
                        client_handle.is_select_query = false;
                        true
                    }
                    Err(CommandFailed) => false,
                },
                None => false,
            },
            None => false,
        }
    };
    if !reap_result {
        report_link_error(native_context, &shared_link)?;
        return Ok(PhpValue::Bool(false));
    }
    if read_field_count(&shared_link) == 0 {
        return Ok(PhpValue::Bool(true));
    }
    let fetch_mode = shared_link.borrow().async_fetch_mode;
    let result_state = if fetch_mode == USE_RESULT {
        use_link_result(&shared_link)
    } else {
        store_link_result(&shared_link)
    };
    let Some(result_state) = result_state else {
        report_link_error(native_context, &shared_link)?;
        return Ok(PhpValue::Bool(false));
    };
    Ok(PhpValue::Object(create_result_object(
        native_context,
        result_state,
    )?))
}

/// The links waiting for an answer (with their sockets) and the others.
type SortedPollLinks = (Vec<(PhpValue, i32)>, Vec<PhpValue>);

/// The links of a `mysqli_poll()` array with their sockets: those waiting
/// for an asynchronous query's answer, and the others (php-src's
/// `mysqlnd_zval_array_to_mysqlnd_array()` and the "don't poll" list).
fn sort_poll_links(
    link_array: &PhpArray,
    is_every_link_polled: bool,
) -> Result<SortedPollLinks, NativeError> {
    let mut waiting_items = Vec::new();
    let mut idle_items = Vec::new();
    for (array_index, (_, link_value)) in link_array.iterate_entry_items().enumerate() {
        let link_value = link_value.resolve_reference();
        let PhpValue::Object(link_object) = &link_value else {
            return Err(NativeError::create_type_error(format!(
                "mysqli_poll(): Argument #{} must be an instance of mysqli, {} given",
                array_index + 1,
                describe_value_kind(&link_value)
            )));
        };
        let (_, shared_link) = fetch_link_resource(link_object, ObjectStatus::Valid)?;
        let poll_descriptor = run_on_session(&shared_link, |mysql_session| {
            if is_every_link_polled
                || mysql_session.connection_state == mysql_protocol::ConnectionState::QuerySent
            {
                mysql_session.get_raw_descriptor()
            } else {
                None
            }
        })
        .flatten();
        match poll_descriptor {
            Some(raw_descriptor) => waiting_items.push((link_value.clone(), raw_descriptor)),
            None => idle_items.push(link_value.clone()),
        }
    }
    Ok((waiting_items, idle_items))
}

fn describe_value_kind(php_value: &PhpValue) -> &'static str {
    match php_value {
        PhpValue::Null => "null",
        PhpValue::Bool(_) => "bool",
        PhpValue::Int(_) => "int",
        PhpValue::Float(_) => "float",
        PhpValue::String(_) => "string",
        PhpValue::Array(_) => "array",
        _ => "object",
    }
}

/// `mysqli_poll()` (php-src's `mysqlnd_poll()`): waits until a link's
/// asynchronous query has its answer.
pub fn run_poll(native_context: &mut dyn NativeContext) -> NativeResult {
    let second_count = native_context.read_int_argument(3);
    let microsecond_count = native_context.read_int_argument(4);
    if second_count < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            4,
            "seconds",
            "must be greater than or equal to 0",
        ));
    }
    if microsecond_count < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            5,
            "microseconds",
            "must be greater than or equal to 0",
        ));
    }
    let read_array = match native_context.read_argument(0).resolve_reference() {
        PhpValue::Array(read_array) => Some(read_array),
        _ => None,
    };
    let error_array = match native_context.read_argument(1).resolve_reference() {
        PhpValue::Array(error_array) => Some(error_array),
        _ => None,
    };
    if read_array.is_none() && error_array.is_none() {
        return Err(NativeError::create_value_error(
            "No stream arrays were passed",
        ));
    }
    let (read_waiting, read_idle) = match &read_array {
        Some(read_array) => sort_poll_links(read_array, false)?,
        None => (Vec::new(), Vec::new()),
    };
    let error_waiting = match &error_array {
        // php-src polls every link of the error array.
        Some(error_array) => sort_poll_links(error_array, true)?.0,
        None => Vec::new(),
    };
    let idle_array = PhpArray::create_list(read_idle);
    native_context.write_reference_argument(2, PhpValue::Array(idle_array));
    if read_waiting.is_empty() && error_waiting.is_empty() {
        native_context.report_warning(if read_array.is_some() {
            "All arrays passed are clear"
        } else {
            "No stream arrays were passed"
        });
        if read_array.is_some() {
            native_context.write_reference_argument(0, PhpValue::Array(PhpArray::create_empty()));
        }
        return Ok(PhpValue::Bool(false));
    }
    let mut poll_items: Vec<libc::pollfd> = read_waiting
        .iter()
        .map(|(_, raw_descriptor)| libc::pollfd {
            fd: *raw_descriptor,
            events: libc::POLLIN,
            revents: 0,
        })
        .chain(
            error_waiting
                .iter()
                .map(|(_, raw_descriptor)| libc::pollfd {
                    fd: *raw_descriptor,
                    events: libc::POLLPRI,
                    revents: 0,
                }),
        )
        .collect();
    let timeout_millis = second_count
        .saturating_mul(1000)
        .saturating_add(microsecond_count / 1000)
        .min(i64::from(i32::MAX)) as i32;
    // SAFETY: `poll_items` is a valid array of `pollfd` for the call.
    let poll_result = unsafe {
        libc::poll(
            poll_items.as_mut_ptr(),
            poll_items.len() as libc::nfds_t,
            timeout_millis,
        )
    };
    if poll_result < 0 {
        return Ok(PhpValue::Bool(false));
    }
    let mut ready_count = 0;
    let mut ready_read = PhpArray::create_empty();
    for (poll_index, (link_value, _)) in read_waiting.iter().enumerate() {
        if poll_items[poll_index].revents != 0 {
            let _ = ready_read.push_value(link_value.clone());
            ready_count += 1;
        }
    }
    let mut ready_error = PhpArray::create_empty();
    for (poll_index, (link_value, _)) in error_waiting.iter().enumerate() {
        if poll_items[read_waiting.len() + poll_index].revents & libc::POLLPRI != 0 {
            let _ = ready_error.push_value(link_value.clone());
            ready_count += 1;
        }
    }
    if read_array.is_some() {
        native_context.write_reference_argument(0, PhpValue::Array(ready_read));
    }
    if error_array.is_some() {
        native_context.write_reference_argument(1, PhpValue::Array(ready_error));
    }
    Ok(PhpValue::Int(ready_count))
}

fn read_link_error(shared_link: &SharedLink) -> ErrorInfo {
    shared_link
        .borrow()
        .client_handle
        .as_ref()
        .map(|client_handle| client_handle.read_error_info().clone())
        .unwrap_or_else(ErrorInfo::create_empty)
}

fn store_link_error(shared_link: &SharedLink, error_info: ErrorInfo) {
    if let Some(client_handle) = shared_link.borrow_mut().client_handle.as_mut() {
        client_handle.store_error_info(error_info);
    }
}

/// `mysqli_store_result()`.
pub fn run_store_result(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    if (mysqli_call.is_method() && native_context.get_argument_count() == 1)
        || native_context.get_argument_count() == 2
    {
        native_context.report_diagnostic(
            DiagnosticLevel::Deprecated,
            "Passing the $mode parameter is deprecated since 8.4, as it has been ignored since 8.1"
                .to_string(),
        );
    }
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    let Some(result_state) = store_link_result(&shared_link) else {
        report_link_error(native_context, &shared_link)?;
        return Ok(PhpValue::Bool(false));
    };
    if read_report_mode(native_context) & REPORT_INDEX != 0 {
        report_index_use(
            native_context,
            b"from previous query",
            read_server_status(&shared_link),
        )?;
    }
    Ok(PhpValue::Object(create_result_object(
        native_context,
        result_state,
    )?))
}

/// `mysqli_use_result()`.
pub fn run_use_result(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    let Some(result_state) = use_link_result(&shared_link) else {
        report_link_error(native_context, &shared_link)?;
        return Ok(PhpValue::Bool(false));
    };
    if read_report_mode(native_context) & REPORT_INDEX != 0 {
        report_index_use(
            native_context,
            b"from previous query",
            read_server_status(&shared_link),
        )?;
    }
    Ok(PhpValue::Object(create_result_object(
        native_context,
        result_state,
    )?))
}

/// `mysqli_more_results()`.
pub fn run_more_results(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    Ok(PhpValue::Bool(
        run_on_session(&shared_link, |mysql_session| {
            mysql_session.has_more_results()
        })
        .unwrap_or(false),
    ))
}

/// `mysqli_next_result()`.
pub fn run_next_result(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    let next_outcome = {
        let mut link_state = shared_link.borrow_mut();
        let client_handle = link_state.client_handle.as_mut();
        match client_handle {
            Some(client_handle) => match client_handle.mysql_session.as_mut() {
                Some(mysql_session) => {
                    mysql_session.error_info = ErrorInfo::create_empty();
                    if mysql_session.connection_state
                        != mysql_protocol::ConnectionState::NextResultPending
                    {
                        Err(CommandFailed)
                    } else {
                        client_handle.pending_field_items = None;
                        match mysql_session.move_next_result() {
                            Ok(Some(ResultHeader::ResultSet(field_items))) => {
                                client_handle.pending_field_items = Some(field_items);
                                client_handle.is_select_query = true;
                                Ok(())
                            }
                            Ok(_) => {
                                client_handle.is_select_query = false;
                                Ok(())
                            }
                            Err(command_failed) => Err(command_failed),
                        }
                    }
                }
                None => Err(CommandFailed),
            },
            None => Err(CommandFailed),
        }
    };
    if next_outcome.is_err() {
        report_link_error(native_context, &shared_link)?;
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

/// The link of a call's object, which must be connected
/// (`MYSQLI_FETCH_RESOURCE_CONN(..., MYSQLI_STATUS_VALID)`).
pub fn fetch_call_link(native_context: &mut dyn NativeContext) -> Result<SharedLink, NativeError> {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    Ok(fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?.1)
}

// ---- connection information ----

/// `mysqli_affected_rows()`.
pub fn run_affected_rows(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    Ok(convert_affected_rows(
        run_on_session(&shared_link, |mysql_session| mysql_session.affected_rows).flatten(),
    ))
}

/// `mysqli_insert_id()`.
pub fn run_insert_id(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    Ok(convert_unsigned_count(
        run_on_session(&shared_link, |mysql_session| mysql_session.last_insert_id).unwrap_or(0),
    ))
}

/// `mysqli_errno()`.
pub fn run_errno(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    Ok(PhpValue::Int(i64::from(
        read_link_error(&shared_link).error_number,
    )))
}

/// `mysqli_error()`.
pub fn run_error(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    Ok(PhpValue::String(
        read_link_error(&shared_link).error_message.into(),
    ))
}

/// `mysqli_sqlstate()`.
pub fn run_sqlstate(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    Ok(PhpValue::from(
        read_link_error(&shared_link).sql_state.as_str(),
    ))
}

/// The error list of a connection or statement (php-src's loop over
/// `error_info->error_list`): the error, if there is one.
pub fn make_error_list(error_info: &ErrorInfo) -> PhpValue {
    let mut error_list = PhpArray::create_empty();
    if error_info.error_number != 0 {
        let mut error_entry = PhpArray::create_empty();
        error_entry.set_value(
            ArrayKey::String(PhpString::from("errno")),
            PhpValue::Int(i64::from(error_info.error_number)),
        );
        error_entry.set_value(
            ArrayKey::String(PhpString::from("sqlstate")),
            PhpValue::from(error_info.sql_state.as_str()),
        );
        error_entry.set_value(
            ArrayKey::String(PhpString::from("error")),
            PhpValue::String(error_info.error_message.as_slice().into()),
        );
        let _ = error_list.push_value(PhpValue::Array(error_entry));
    }
    PhpValue::Array(error_list)
}

/// `mysqli_error_list()`.
pub fn run_error_list(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    Ok(make_error_list(&read_link_error(&shared_link)))
}

/// `mysqli_field_count()`.
pub fn run_field_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    Ok(PhpValue::Int(i64::from(read_field_count(&shared_link))))
}

/// `mysqli_warning_count()`.
pub fn run_warning_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    Ok(PhpValue::Int(i64::from(
        run_on_session(&shared_link, |mysql_session| mysql_session.warning_count).unwrap_or(0),
    )))
}

/// `mysqli_info()`.
pub fn run_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    Ok(
        match run_on_session(&shared_link, |mysql_session| {
            mysql_session.info_message.clone()
        })
        .flatten()
        {
            Some(info_message) => PhpValue::String(info_message.into()),
            None => PhpValue::Null,
        },
    )
}

/// `mysqli_thread_id()`.
pub fn run_thread_id(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    Ok(PhpValue::Int(i64::from(
        run_on_session(&shared_link, |mysql_session| mysql_session.thread_id).unwrap_or(0),
    )))
}

/// `mysqli_get_host_info()`.
pub fn run_get_host_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    Ok(PhpValue::from(
        run_on_session(&shared_link, |mysql_session| {
            mysql_session.host_info.clone()
        })
        .unwrap_or_default()
        .as_str(),
    ))
}

/// `mysqli_get_proto_info()`.
pub fn run_get_proto_info(native_context: &mut dyn NativeContext) -> NativeResult {
    fetch_call_link(native_context)?;
    Ok(PhpValue::Int(10))
}

/// `mysqli_get_server_info()`.
pub fn run_get_server_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    Ok(PhpValue::from(
        run_on_session(&shared_link, |mysql_session| {
            mysql_session.server_version.clone()
        })
        .unwrap_or_default()
        .as_str(),
    ))
}

/// `mysqli_get_server_version()`.
pub fn run_get_server_version(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    Ok(PhpValue::Int(
        run_on_session(&shared_link, |mysql_session| {
            mysql_session.get_server_version_number()
        })
        .unwrap_or(0) as i64,
    ))
}

/// `mysqli_get_client_info()`.
pub fn run_get_client_info(native_context: &mut dyn NativeContext) -> NativeResult {
    if native_context.get_this_object().is_none() && native_context.get_argument_count() > 0 {
        native_context.report_deprecation("Passing connection object as an argument is deprecated");
    }
    Ok(PhpValue::from(CLIENT_VERSION))
}

/// `mysqli_get_client_version()`.
pub fn run_get_client_version(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(CLIENT_VERSION_ID))
}

/// `mysqli_thread_safe()`.
pub fn run_thread_safe(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(true))
}

/// `mysqli_get_links_stats()`.
pub fn run_get_links_stats(native_context: &mut dyn NativeContext) -> NativeResult {
    let link_count = get_globals(native_context).link_count;
    let mut stats_array = PhpArray::create_empty();
    for (stats_name, stats_value) in [
        ("total", link_count),
        ("active_plinks", 0),
        ("cached_plinks", 0),
    ] {
        stats_array.set_value(
            ArrayKey::String(PhpString::from(stats_name)),
            PhpValue::Int(stats_value),
        );
    }
    Ok(PhpValue::Array(stats_array))
}

/// `mysqli_get_connection_stats()`: mysqlnd's statistics, which nphp
/// doesn't collect (every count is 0).
pub fn run_get_connection_stats(native_context: &mut dyn NativeContext) -> NativeResult {
    fetch_call_link(native_context)?;
    Ok(PhpValue::Array(make_zero_stats()))
}

/// `mysqli_get_client_stats()`.
pub fn run_get_client_stats(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Array(make_zero_stats()))
}

fn make_zero_stats() -> PhpArray {
    let mut stats_array = PhpArray::create_empty();
    for stats_name in crate::STATISTIC_NAME_ITEMS {
        stats_array.set_value(
            ArrayKey::String(PhpString::from(*stats_name)),
            PhpValue::from("0"),
        );
    }
    stats_array
}

// ---- charsets and escaping ----

/// `mysqli_character_set_name()`.
pub fn run_character_set_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    let charset_number = run_on_session(&shared_link, |mysql_session| {
        mysql_session.charset_entry.charset_number
    })
    .unwrap_or(0);
    Ok(PhpValue::from(
        mysql_charset::describe_charset(charset_number)
            .map_or("", |charset_description| charset_description.charset_name),
    ))
}

/// `mysqli_set_charset()`.
pub fn run_set_charset(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let charset_name = mysqli_call.read_bytes(native_context, 0);
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    let change_result = run_on_session(&shared_link, |mysql_session| {
        mysql_session.change_charset(&charset_name)
    });
    if !matches!(change_result, Some(Ok(()))) {
        report_link_error(native_context, &shared_link)?;
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

/// `mysqli_get_charset()`.
pub fn run_get_charset(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    let charset_number = run_on_session(&shared_link, |mysql_session| {
        mysql_session.charset_entry.charset_number
    })
    .unwrap_or(0);
    let Some(charset_description) = mysql_charset::describe_charset(charset_number) else {
        native_context.report_warning("The connection has no charset associated");
        return Ok(PhpValue::Null);
    };
    let charset_object = native_context.create_bare_object("stdClass")?;
    for (property_name, property_value) in [
        ("charset", PhpValue::from(charset_description.charset_name)),
        (
            "collation",
            PhpValue::from(charset_description.collation_name),
        ),
        ("dir", PhpValue::from("")),
        (
            "min_length",
            PhpValue::Int(i64::from(charset_description.minimum_length)),
        ),
        (
            "max_length",
            PhpValue::Int(i64::from(charset_description.maximum_length)),
        ),
        ("number", PhpValue::Int(i64::from(charset_number))),
        ("state", PhpValue::Int(1)),
        (
            "comment",
            PhpValue::from(charset_description.charset_comment),
        ),
    ] {
        charset_object.write_property(PhpString::from(property_name), property_value);
    }
    Ok(PhpValue::Object(charset_object))
}

/// `mysqli_real_escape_string()` and `mysqli_escape_string()`.
pub fn run_real_escape_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let unescaped_bytes = mysqli_call.read_bytes(native_context, 0);
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    let escaped_bytes = run_on_session(&shared_link, |mysql_session| {
        mysql_session.escape_string(&unescaped_bytes)
    })
    .unwrap_or_default();
    Ok(PhpValue::String(escaped_bytes.into()))
}

/// `mysqli_select_db()`.
pub fn run_select_db(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let database_name = mysqli_call.read_bytes(native_context, 0);
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    let select_result = run_on_session(&shared_link, |mysql_session| {
        mysql_session.select_database(&database_name)
    });
    finish_link_command(native_context, &shared_link, select_result)
}

/// The result of a command: true, or false after reporting the link's
/// error.
fn finish_link_command(
    native_context: &mut dyn NativeContext,
    shared_link: &SharedLink,
    command_result: Option<Result<(), CommandFailed>>,
) -> NativeResult {
    if matches!(command_result, Some(Ok(()))) {
        return Ok(PhpValue::Bool(true));
    }
    report_link_error(native_context, shared_link)?;
    Ok(PhpValue::Bool(false))
}

/// A query whose result is read and thrown away (php-src's
/// `conn->m->query()` for transactions).
fn run_link_statement(
    shared_link: &SharedLink,
    query_bytes: &[u8],
) -> Option<Result<(), CommandFailed>> {
    if !send_link_query(shared_link, query_bytes) {
        return Some(Err(CommandFailed));
    }
    Some(Ok(()))
}

// ---- transactions ----

/// `mysqli_autocommit()`.
pub fn run_autocommit(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let is_enabled = matches!(
        mysqli_call.read_value(native_context, 0),
        PhpValue::Bool(true)
    );
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    let query_bytes: &[u8] = if is_enabled {
        b"SET AUTOCOMMIT=1"
    } else {
        b"SET AUTOCOMMIT=0"
    };
    let command_result = run_link_statement(&shared_link, query_bytes);
    finish_link_command(native_context, &shared_link, command_result)
}

/// php-src's `mysqlnd_escape_string_for_tx_name_in_comment()`.
fn make_transaction_comment(
    native_context: &mut dyn NativeContext,
    transaction_name: Option<&[u8]>,
) -> Vec<u8> {
    let Some(transaction_name) = transaction_name else {
        return Vec::new();
    };
    let mut comment_bytes = b" /*".to_vec();
    let mut has_warned = false;
    for name_byte in transaction_name.iter().copied() {
        if name_byte == 0 {
            break;
        }
        if name_byte.is_ascii_alphanumeric() || matches!(name_byte, b'-' | b'_' | b' ' | b'=') {
            comment_bytes.push(name_byte);
        } else if !has_warned {
            native_context.report_warning(
                "Transaction name has been truncated, since it can only contain the A-Z, a-z, 0-9, \"\\\", \"-\", \"_\", and \"=\" characters",
            );
            has_warned = true;
        }
    }
    comment_bytes.extend_from_slice(b"*/");
    comment_bytes
}

/// `mysqli_begin_transaction()`.
pub fn run_begin_transaction(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let transaction_flags = mysqli_call.read_int(native_context, 0);
    let transaction_name = mysqli_call.read_optional_bytes(native_context, 1);
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    if transaction_flags < 0 {
        return Err(mysqli_call.create_value_error(
            native_context,
            2,
            "flags",
            "must be one of the MYSQLI_TRANS_* constants",
        ));
    }
    if transaction_name.as_ref().is_some_and(Vec::is_empty) {
        return Err(mysqli_call.create_value_error(native_context, 3, "name", "must not be empty"));
    }
    let mut option_text = String::new();
    if transaction_flags & TRANS_START_WITH_CONSISTENT_SNAPSHOT != 0 {
        option_text.push_str("WITH CONSISTENT SNAPSHOT");
    }
    if transaction_flags & TRANS_START_READ_WRITE != 0 {
        if !option_text.is_empty() {
            option_text.push_str(", ");
        }
        option_text.push_str("READ WRITE");
    } else if transaction_flags & TRANS_START_READ_ONLY != 0 {
        if !option_text.is_empty() {
            option_text.push_str(", ");
        }
        option_text.push_str("READ ONLY");
    }
    let mut query_bytes = b"START TRANSACTION".to_vec();
    query_bytes.extend(make_transaction_comment(
        native_context,
        transaction_name.as_deref(),
    ));
    query_bytes.push(b' ');
    query_bytes.extend_from_slice(option_text.as_bytes());
    let command_result = run_link_statement(&shared_link, &query_bytes);
    if matches!(command_result, Some(Err(_)))
        && transaction_flags & (TRANS_START_READ_WRITE | TRANS_START_READ_ONLY) != 0
        && read_link_error(&shared_link).error_number == 1064
    {
        store_link_error(
            &shared_link,
            ErrorInfo::create_client_error(
                mysql_protocol::CR_NOT_IMPLEMENTED,
                "This server version doesn't support 'READ WRITE' and 'READ ONLY'. Minimum 5.6.5 is required",
            ),
        );
    }
    finish_link_command(native_context, &shared_link, command_result)
}

/// `mysqli_commit()` and `mysqli_rollback()` (php-src's
/// `tx_commit_or_rollback()`).
fn end_transaction(native_context: &mut dyn NativeContext, is_commit: bool) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let transaction_flags = mysqli_call.read_int(native_context, 0);
    let transaction_name = mysqli_call.read_optional_bytes(native_context, 1);
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    let mut option_items: Vec<&str> = Vec::new();
    if transaction_flags & TRANS_COR_AND_CHAIN != 0
        && transaction_flags & TRANS_COR_AND_NO_CHAIN == 0
    {
        option_items.push("AND CHAIN");
    } else if transaction_flags & TRANS_COR_AND_NO_CHAIN != 0
        && transaction_flags & TRANS_COR_AND_CHAIN == 0
    {
        option_items.push("AND NO CHAIN");
    }
    if transaction_flags & TRANS_COR_RELEASE != 0 && transaction_flags & TRANS_COR_NO_RELEASE == 0 {
        option_items.push("RELEASE");
    } else if transaction_flags & TRANS_COR_NO_RELEASE != 0
        && transaction_flags & TRANS_COR_RELEASE == 0
    {
        option_items.push("NO RELEASE");
    }
    let mut query_bytes = if is_commit {
        b"COMMIT".to_vec()
    } else {
        b"ROLLBACK".to_vec()
    };
    query_bytes.extend(make_transaction_comment(
        native_context,
        transaction_name.as_deref(),
    ));
    query_bytes.push(b' ');
    query_bytes.extend_from_slice(option_items.join(" ").as_bytes());
    let command_result = run_link_statement(&shared_link, &query_bytes);
    finish_link_command(native_context, &shared_link, command_result)
}

/// `mysqli_commit()`.
pub fn run_commit(native_context: &mut dyn NativeContext) -> NativeResult {
    end_transaction(native_context, true)
}

/// `mysqli_rollback()`.
pub fn run_rollback(native_context: &mut dyn NativeContext) -> NativeResult {
    end_transaction(native_context, false)
}

/// `mysqli_savepoint()` and `mysqli_release_savepoint()`.
fn run_savepoint_query(
    native_context: &mut dyn NativeContext,
    query_prefix: &[u8],
) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let savepoint_name = mysqli_call.read_bytes(native_context, 0);
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    if savepoint_name.is_empty() {
        return Err(mysqli_call.create_value_error(native_context, 2, "name", "must not be empty"));
    }
    let mut query_bytes = query_prefix.to_vec();
    query_bytes.push(b'`');
    query_bytes.extend(
        savepoint_name
            .iter()
            .take_while(|name_byte| **name_byte != 0),
    );
    query_bytes.push(b'`');
    let command_result = run_link_statement(&shared_link, &query_bytes);
    finish_link_command(native_context, &shared_link, command_result)
}

/// `mysqli_savepoint()`.
pub fn run_savepoint(native_context: &mut dyn NativeContext) -> NativeResult {
    run_savepoint_query(native_context, b"SAVEPOINT ")
}

/// `mysqli_release_savepoint()`.
pub fn run_release_savepoint(native_context: &mut dyn NativeContext) -> NativeResult {
    run_savepoint_query(native_context, b"RELEASE SAVEPOINT ")
}

// ---- server commands ----

/// `mysqli_ping()`.
pub fn run_ping(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    let ping_result = run_on_session(&shared_link, MysqlSession::send_ping);
    report_link_error(native_context, &shared_link)?;
    Ok(PhpValue::Bool(matches!(ping_result, Some(Ok(())))))
}

/// `mysqli_stat()`.
pub fn run_stat(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    Ok(
        match run_on_session(&shared_link, MysqlSession::read_statistics) {
            Some(Ok(statistics_bytes)) => PhpValue::String(statistics_bytes.into()),
            _ => PhpValue::Bool(false),
        },
    )
}

/// `mysqli_kill()`.
pub fn run_kill(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let process_id = mysqli_call.read_int(native_context, 0);
    if process_id <= 0 {
        return Err(mysqli_call.create_value_error(
            native_context,
            2,
            "process_id",
            "must be greater than 0",
        ));
    }
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    let kill_result = run_on_session(&shared_link, |mysql_session| {
        let is_answer_read = process_id as u32 != mysql_session.thread_id;
        let kill_result = mysql_session.run_simple_command(
            mysql_protocol::COM_PROCESS_KILL,
            &(process_id as u32).to_le_bytes(),
            is_answer_read,
        );
        if is_answer_read {
            mysql_session.affected_rows = None;
        }
        kill_result
    });
    finish_link_command(native_context, &shared_link, kill_result)
}

/// `mysqli_refresh()`.
pub fn run_refresh(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let refresh_options = mysqli_call.read_int(native_context, 0);
    let (_, shared_link) =
        fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Initialized)?;
    let refresh_result = run_on_session(&shared_link, |mysql_session| {
        mysql_session.run_simple_command(
            mysql_protocol::COM_REFRESH,
            &[refresh_options as u8],
            true,
        )
    });
    Ok(PhpValue::Bool(matches!(refresh_result, Some(Ok(())))))
}

/// `mysqli_dump_debug_info()`.
pub fn run_dump_debug_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    let dump_result = run_on_session(&shared_link, |mysql_session| {
        mysql_session.run_simple_command(mysql_protocol::COM_DEBUG, &[], true)
    });
    Ok(PhpValue::Bool(matches!(dump_result, Some(Ok(())))))
}

/// `mysqli_debug()`: nphp has no debug trace.
pub fn run_debug(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(true))
}

/// `mysqli_report()`.
pub fn run_report(native_context: &mut dyn NativeContext) -> NativeResult {
    let report_mode = native_context.read_int_argument(0);
    get_globals(native_context).report_mode = report_mode;
    Ok(PhpValue::Bool(true))
}

/// `mysqli_change_user()` (`COM_CHANGE_USER`).
pub fn run_change_user(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let user_name = mysqli_call.read_bytes(native_context, 0);
    let password_bytes = mysqli_call.read_bytes(native_context, 1);
    let database_name = mysqli_call
        .read_optional_bytes(native_context, 2)
        .unwrap_or_default();
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    if let Some(client_handle) = shared_link.borrow_mut().client_handle.as_mut() {
        client_handle.pending_field_items = None;
    }
    let change_result = run_on_session(&shared_link, |mysql_session| {
        mysql_session.change_user(&user_name, &password_bytes, &database_name)
    });
    report_link_error(native_context, &shared_link)?;
    Ok(PhpValue::Bool(matches!(change_result, Some(Ok(())))))
}

/// php-src's `mysqli_options_get_option_zval_type()`: 1 for an int
/// option, 2 for a string one, 0 for an unknown one.
fn find_option_kind(option_number: i64) -> u8 {
    match option_number {
        OPT_NET_CMD_BUFFER_SIZE
        | OPT_NET_READ_BUFFER_SIZE
        | OPT_INT_AND_FLOAT_NATIVE
        | OPT_CONNECT_TIMEOUT
        | OPT_LOCAL_INFILE
        | OPT_NAMED_PIPE
        | OPT_PROTOCOL
        | OPT_READ_TIMEOUT
        | OPT_WRITE_TIMEOUT
        | OPT_SSL_VERIFY_SERVER_CERT
        | OPT_COMPRESS
        | OPT_CAN_HANDLE_EXPIRED_PASSWORDS => 1,
        READ_DEFAULT_FILE
        | READ_DEFAULT_GROUP
        | INIT_COMMAND
        | SET_CHARSET_NAME
        | SERVER_PUBLIC_KEY
        | OPT_LOAD_DATA_LOCAL_DIR => 2,
        _ => 0,
    }
}

/// `mysqli_options()` and `mysqli_set_opt()`.
pub fn run_options(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let option_number = mysqli_call.read_int(native_context, 0);
    let option_value = mysqli_call.read_value(native_context, 1);
    let (_, shared_link) =
        fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Initialized)?;
    let option_kind = find_option_kind(option_number);
    let (int_value, text_value) = match option_kind {
        1 => {
            let mut diagnostic_items = Vec::new();
            let int_value = nphp_ext_api::nphp_runtime::value_conversion::convert_to_int(
                &option_value,
                &mut diagnostic_items,
            );
            (int_value, Vec::new())
        }
        2 => (
            0,
            native_context
                .convert_to_string(&option_value)?
                .get_byte_slice()
                .to_vec(),
        ),
        _ => return Ok(PhpValue::Bool(false)),
    };
    let option_result = {
        let mut link_state = shared_link.borrow_mut();
        let client_handle = link_state
            .client_handle
            .as_mut()
            .expect("the link was checked");
        let unsigned_value = int_value as u32;
        let connect_setting = &mut client_handle.connect_setting;
        match option_number {
            OPT_CONNECT_TIMEOUT => {
                connect_setting.connect_timeout = Some(u64::from(unsigned_value));
                Ok(())
            }
            OPT_READ_TIMEOUT => {
                connect_setting.read_timeout = Some(u64::from(unsigned_value));
                Ok(())
            }
            OPT_INT_AND_FLOAT_NATIVE => {
                connect_setting.is_int_and_float_native = unsigned_value != 0;
                if let Some(mysql_session) = client_handle.mysql_session.as_mut() {
                    mysql_session.is_int_and_float_native = unsigned_value != 0;
                }
                Ok(())
            }
            OPT_LOCAL_INFILE => {
                if unsigned_value != 0 {
                    connect_setting.client_flags |= mysql_protocol::CLIENT_LOCAL_FILES;
                } else {
                    connect_setting.client_flags &= !mysql_protocol::CLIENT_LOCAL_FILES;
                }
                Ok(())
            }
            OPT_SSL_VERIFY_SERVER_CERT => {
                if unsigned_value != 0 {
                    connect_setting.client_flags |= mysql_protocol::CLIENT_SSL_VERIFY_SERVER_CERT;
                } else {
                    connect_setting.client_flags &= !mysql_protocol::CLIENT_SSL_VERIFY_SERVER_CERT;
                }
                Ok(())
            }
            INIT_COMMAND => {
                let command_bytes: Vec<u8> = text_value
                    .iter()
                    .copied()
                    .take_while(|command_byte| *command_byte != 0)
                    .collect();
                connect_setting.init_command_items.push(command_bytes);
                Ok(())
            }
            SET_CHARSET_NAME => {
                let charset_name: Vec<u8> = text_value
                    .iter()
                    .copied()
                    .take_while(|name_byte| *name_byte != 0)
                    .collect();
                match mysql_charset::find_charset_by_name(&charset_name) {
                    Some(charset_entry) => {
                        connect_setting.charset_entry = Some(charset_entry);
                        Ok(())
                    }
                    None => {
                        client_handle.store_error_info(ErrorInfo::create_client_error(
                            mysql_protocol::CR_CANT_FIND_CHARSET,
                            "Unknown character set",
                        ));
                        Err(CommandFailed)
                    }
                }
            }
            SERVER_PUBLIC_KEY => {
                connect_setting.server_public_key =
                    std::fs::read(String::from_utf8_lossy(&text_value).as_ref()).ok();
                Ok(())
            }
            _ => Ok(()),
        }
    };
    if option_result.is_err() {
        report_link_error(native_context, &shared_link)?;
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

/// `mysqli_ssl_set()`.
pub fn run_ssl_set(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let ssl_value_items: Vec<Option<Vec<u8>>> = (0..5)
        .map(|argument_index| {
            mysqli_call
                .read_optional_bytes(native_context, argument_index)
                .filter(|ssl_bytes| !ssl_bytes.is_empty())
        })
        .collect();
    let (_, shared_link) =
        fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Initialized)?;
    let mut link_state = shared_link.borrow_mut();
    let tls_setting = &mut link_state
        .client_handle
        .as_mut()
        .expect("the link was checked")
        .connect_setting
        .tls_setting;
    tls_setting.key_path = ssl_value_items[0].clone();
    tls_setting.cert_path = ssl_value_items[1].clone();
    tls_setting.ca_file_path = ssl_value_items[2].clone();
    tls_setting.ca_directory_path = ssl_value_items[3].clone();
    tls_setting.cipher_list = ssl_value_items[4].clone();
    Ok(PhpValue::Bool(true))
}

/// `mysqli_get_warnings()`.
pub fn run_get_warnings(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_link = fetch_call_link(native_context)?;
    let warning_count =
        run_on_session(&shared_link, |mysql_session| mysql_session.warning_count).unwrap_or(0);
    if warning_count == 0 {
        return Ok(PhpValue::Bool(false));
    }
    crate::result_function::create_warning_object(native_context, &shared_link)
}
