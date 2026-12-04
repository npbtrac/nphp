//! The request's variables: `$argv`, `$argc` and the auto-globals
//! (`$_SERVER`, `$_GET`, `$_POST`, `$_COOKIE`, `$_FILES`, `$_ENV`,
//! `$_REQUEST`), made from the [`SapiRequest`] of the setting as php-src's
//! `php_hash_environment()` makes them.
//!
//! `$_GET`, `$_POST`, `$_COOKIE`, `$_FILES` and `$_SERVER` (and `$argv`,
//! `$argc` on the command line) exist when the script starts. `$_ENV` and
//! `$_REQUEST` are made the first time code uses them (php-src's
//! `auto_globals_jit`): the compiler binds every auto-global a function or
//! file uses to the global variable (`BindGlobal`), and that binding
//! defines them.

use std::collections::HashMap;

use nphp_ext_api::sapi_request::{
    SapiRequest, SapiState, parse_cookie_header, parse_form_data, parse_multipart_body,
};
use nphp_runtime::{ArrayKey, PhpArray, PhpString, PhpValue};

use super::{ScriptRunner, make_index_reference};

/// The auto-globals: a function's variable of one of these names is the
/// global variable.
pub(crate) fn is_superglobal_name(variable_name: &[u8]) -> bool {
    matches!(
        variable_name,
        b"_SERVER"
            | b"_GET"
            | b"_POST"
            | b"_COOKIE"
            | b"_FILES"
            | b"_ENV"
            | b"_REQUEST"
            | b"_SESSION"
    )
}

impl ScriptRunner<'_> {
    /// Defines the request's variables in the main script's frame (the
    /// last frame on the stack), and keeps the request in the extensions'
    /// state.
    pub(super) fn define_request_variable_items(&mut self) {
        let sapi_request = &self.vm_setting.sapi_request;
        self.extension_registry
            .extension_state
            .insert_state(SapiState {
                sapi_request: std::rc::Rc::new(sapi_request.clone()),
                sapi_response: self.vm_setting.sapi_response.clone(),
            });
        let variables_order = self
            .read_startup_setting("variables_order")
            .unwrap_or_else(|| "EGPCS".to_string())
            .to_ascii_uppercase();
        let request_order = self
            .read_startup_setting("request_order")
            .filter(|order_text| !order_text.is_empty());
        let max_input_vars = self
            .read_startup_setting("max_input_vars")
            .and_then(|limit_text| limit_text.trim().parse::<usize>().ok())
            .unwrap_or(1000);
        let separator_text = self
            .read_startup_setting("arg_separator.input")
            .filter(|separator_text| !separator_text.is_empty())
            .unwrap_or_else(|| "&".to_string());

        let mut get_array = PhpArray::create_empty();
        let mut post_array = PhpArray::create_empty();
        let mut cookie_array = PhpArray::create_empty();
        let mut files_array = PhpArray::create_empty();
        let mut server_array = PhpArray::create_empty();
        let mut env_array = PhpArray::create_empty();
        if variables_order.contains('G') {
            parse_form_data(
                &mut get_array,
                &sapi_request.query_string,
                separator_text.as_bytes(),
                max_input_vars,
            );
        }
        if variables_order.contains('P') && sapi_request.request_method == b"POST" {
            let lower_type = sapi_request.content_type.to_ascii_lowercase();
            if lower_type.starts_with(b"application/x-www-form-urlencoded") {
                parse_form_data(
                    &mut post_array,
                    &sapi_request.request_body,
                    separator_text.as_bytes(),
                    max_input_vars,
                );
            } else if lower_type.starts_with(b"multipart/form-data") {
                let uploaded_items = parse_multipart_body(
                    &mut post_array,
                    &sapi_request.request_body,
                    &sapi_request.content_type,
                );
                for uploaded_file in uploaded_items {
                    self.register_uploaded_file(&mut files_array, uploaded_file);
                }
            }
        }
        if variables_order.contains('C') {
            parse_cookie_header(&mut cookie_array, &sapi_request.cookie_header);
        }
        if variables_order.contains('E') {
            for (variable_name, variable_value) in std::env::vars_os() {
                use std::os::unix::ffi::OsStrExt;
                env_array.set_value(
                    ArrayKey::create_from_string(PhpString::from(variable_name.as_bytes())),
                    PhpValue::String(PhpString::from(variable_value.as_bytes())),
                );
            }
        }
        if variables_order.contains('S') {
            for (variable_name, variable_value) in &sapi_request.server_variable_items {
                server_array.set_value(
                    ArrayKey::create_from_string(PhpString::from(variable_name.as_slice())),
                    PhpValue::String(PhpString::from(variable_value.as_slice())),
                );
            }
            let request_time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed_time| elapsed_time.as_secs_f64())
                .unwrap_or(0.0);
            server_array.set_value(
                ArrayKey::create_from_string(PhpString::from("REQUEST_TIME_FLOAT")),
                PhpValue::Float(request_time),
            );
            server_array.set_value(
                ArrayKey::create_from_string(PhpString::from("REQUEST_TIME")),
                PhpValue::Int(request_time as i64),
            );
        }
        let argv_value = sapi_request.is_command_line().then(|| {
            PhpValue::Array(PhpArray::create_list(
                sapi_request
                    .argv_items
                    .iter()
                    .map(|argument_bytes| {
                        PhpValue::String(PhpString::from(argument_bytes.as_slice()))
                    })
                    .collect(),
            ))
        });
        let argc_value = PhpValue::Int(sapi_request.argv_items.len() as i64);
        if let Some(argv_value) = &argv_value
            && variables_order.contains('S')
        {
            server_array.set_value(
                ArrayKey::create_from_string(PhpString::from("argv")),
                argv_value.clone(),
            );
            server_array.set_value(
                ArrayKey::create_from_string(PhpString::from("argc")),
                argc_value.clone(),
            );
        }
        // `$_REQUEST`: `request_order`, or else `variables_order`, says
        // which of GET, POST and cookies go in, later ones winning.
        let mut request_array = PhpArray::create_empty();
        for order_char in request_order
            .as_deref()
            .unwrap_or(&variables_order)
            .to_ascii_uppercase()
            .chars()
        {
            let source_array = match order_char {
                'G' => &get_array,
                'P' => &post_array,
                'C' => &cookie_array,
                _ => continue,
            };
            for (array_key, array_value) in source_array.iterate_entry_items() {
                request_array.set_value(array_key, array_value.clone());
            }
        }

        let mut variable_items: Vec<(&[u8], PhpValue)> = Vec::new();
        if let Some(argv_value) = argv_value {
            variable_items.push((b"argv", argv_value));
            variable_items.push((b"argc", argc_value));
        }
        variable_items.push((b"_GET", PhpValue::Array(get_array)));
        variable_items.push((b"_POST", PhpValue::Array(post_array)));
        variable_items.push((b"_COOKIE", PhpValue::Array(cookie_array)));
        variable_items.push((b"_FILES", PhpValue::Array(files_array)));
        variable_items.push((b"_SERVER", PhpValue::Array(server_array)));
        let global_frame = self
            .frame_items
            .last_mut()
            .expect("the main script's frame is on the stack");
        for (variable_name, variable_value) in variable_items {
            let slot_index = global_frame.find_or_add_variable(variable_name);
            global_frame.variable_slot_items[slot_index] = Some(variable_value);
        }
        self.pending_superglobal_map = HashMap::from([
            (b"_ENV".to_vec(), PhpValue::Array(env_array)),
            (b"_REQUEST".to_vec(), PhpValue::Array(request_array)),
        ]);
    }

    /// Defines `$_ENV` or `$_REQUEST` the first time code uses it;
    /// `current_frame` is the running frame (out of the stack).
    pub(super) fn define_pending_superglobal(
        &mut self,
        variable_name: &[u8],
        current_frame: &mut super::CallFrame,
    ) {
        let Some(variable_value) = self.pending_superglobal_map.remove(variable_name) else {
            return;
        };
        let global_frame = if current_frame.is_global_scope {
            Some(current_frame)
        } else {
            self.frame_items
                .iter_mut()
                .rev()
                .find(|call_frame| call_frame.is_global_scope)
                .map(|boxed_frame| &mut **boxed_frame)
        };
        if let Some(global_frame) = global_frame {
            let slot_index = global_frame.find_or_add_variable(variable_name);
            let global_cell = make_index_reference(global_frame, slot_index);
            global_cell.set_value(variable_value);
        }
    }

    /// A setting's startup value: the last php.ini or `-d` value.
    pub(super) fn read_startup_setting(&self, setting_name: &str) -> Option<String> {
        self.vm_setting
            .configured_ini_items
            .iter()
            .rev()
            .find(|(configured_name, _)| configured_name == setting_name)
            .map(|(_, configured_value)| configured_value.clone())
    }

    /// Writes an uploaded file to the upload folder and adds it to
    /// `$_FILES` (php-src's `rfc1867.c`).
    fn register_uploaded_file(
        &mut self,
        files_array: &mut PhpArray,
        uploaded_file: nphp_ext_api::sapi_request::UploadedFile,
    ) {
        let upload_dir = self
            .vm_setting
            .sapi_request
            .upload_dir
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().as_os_str().as_encoded_bytes().to_vec());
        let mut error_code = 0;
        let mut temp_path = Vec::new();
        if uploaded_file.file_name.is_empty() {
            error_code = 4;
        } else {
            let unique_part = format!(
                "php{:06x}{:x}",
                std::process::id() & 0xff_ffff,
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|elapsed_time| elapsed_time.subsec_nanos())
                    .unwrap_or(0)
                    ^ (self
                        .vm_setting
                        .sapi_response
                        .borrow()
                        .uploaded_path_items
                        .len() as u32)
            );
            temp_path = upload_dir;
            if !temp_path.ends_with(b"/") {
                temp_path.push(b'/');
            }
            temp_path.extend_from_slice(unique_part.as_bytes());
            use std::os::unix::ffi::OsStrExt;
            let write_result = self.file_access.write_file_bytes(
                std::path::Path::new(std::ffi::OsStr::from_bytes(&temp_path)),
                &uploaded_file.content_bytes,
                nphp_ext_api::FileWriteMode::ReplaceContent,
            );
            if write_result.is_err() {
                error_code = 7;
                temp_path.clear();
            } else {
                self.vm_setting
                    .sapi_response
                    .borrow_mut()
                    .uploaded_path_items
                    .push(temp_path.clone());
            }
        }
        let content_size = if error_code == 0 {
            uploaded_file.content_bytes.len() as i64
        } else {
            0
        };
        let field_name = uploaded_file.field_name;
        // `a[b]` puts each part under its own key: `$_FILES['a']['name']['b']`.
        let (base_name, index_suffix) =
            match field_name.iter().position(|name_byte| *name_byte == b'[') {
                Some(bracket_index) => (
                    field_name[..bracket_index].to_vec(),
                    field_name[bracket_index..].to_vec(),
                ),
                None => (field_name.clone(), Vec::new()),
            };
        let part_items: [(&[u8], PhpValue); 6] = [
            (
                b"name",
                PhpValue::String(PhpString::from(uploaded_file.file_name.clone())),
            ),
            (
                b"full_path",
                PhpValue::String(PhpString::from(uploaded_file.file_name)),
            ),
            (
                b"type",
                PhpValue::String(PhpString::from(uploaded_file.mime_type)),
            ),
            (b"tmp_name", PhpValue::String(PhpString::from(temp_path))),
            (b"error", PhpValue::Int(error_code)),
            (b"size", PhpValue::Int(content_size)),
        ];
        for (part_name, part_value) in part_items {
            let mut variable_name = base_name.clone();
            variable_name.push(b'[');
            variable_name.extend_from_slice(part_name);
            variable_name.push(b']');
            variable_name.extend_from_slice(&index_suffix);
            nphp_ext_api::sapi_request::register_query_variable(
                files_array,
                &variable_name,
                part_value,
            );
        }
    }
}

/// The `$_SERVER` entries of a command-line run: the environment, then
/// the script's names (php-src's `sapi_cli_register_variables()`).
pub fn build_cli_server_items(php_self: &[u8], script_filename: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
    use std::os::unix::ffi::OsStrExt;
    let mut server_items: Vec<(Vec<u8>, Vec<u8>)> = std::env::vars_os()
        .map(|(variable_name, variable_value)| {
            (
                variable_name.as_bytes().to_vec(),
                variable_value.as_bytes().to_vec(),
            )
        })
        .collect();
    server_items.push((b"PHP_SELF".to_vec(), php_self.to_vec()));
    server_items.push((b"SCRIPT_NAME".to_vec(), php_self.to_vec()));
    server_items.push((b"SCRIPT_FILENAME".to_vec(), script_filename.to_vec()));
    server_items.push((b"PATH_TRANSLATED".to_vec(), script_filename.to_vec()));
    server_items.push((b"DOCUMENT_ROOT".to_vec(), Vec::new()));
    server_items
}

/// The request of a command-line run: `php_self` is the script as given
/// (or `Standard input code`), `script_filename` the file (empty for code
/// from `-r` or standard input).
pub fn build_cli_request(
    php_self: &[u8],
    script_filename: &[u8],
    argument_items: &[Vec<u8>],
) -> SapiRequest {
    let mut argv_items = vec![php_self.to_vec()];
    argv_items.extend(argument_items.iter().cloned());
    SapiRequest {
        sapi_name: "cli".to_string(),
        argv_items,
        server_variable_items: build_cli_server_items(php_self, script_filename),
        ..SapiRequest::default()
    }
}
