//! A request as a CGI program sees it: the CGI variables (FastCGI's
//! parameters, or a CGI program's environment), the script worked out from
//! them as php-src's `init_request_info()` does (`cgi.fix_pathinfo`), the
//! request's `$_SERVER`, and the CGI response head. `nphp fpm` (php-fpm's
//! `fpm_main.c`) and `nphp-cgi` (php-cgi's `cgi_main.c`) share it; the two
//! programs differ only in a few places, which [`GatewayKind`] says.

use std::io::Write;
use std::rc::Rc;

use nphp_ext_api::sapi_request::SapiRequest;
use nphp_vm::VmSetting;

use crate::request_runner::{describe_os_error, run_script_code, run_script_file};
use crate::response_channel::{ResponseChannel, ResponseHead};

/// Which program's behaviour a request follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GatewayKind {
    /// php-fpm (`nphp fpm`): `php_sapi_name()` is `fpm-fcgi`; a script
    /// must end in one of `security.limit_extensions`; a missing one is
    /// logged as `Primary script unknown`.
    ProcessManager,
    /// php-cgi answering FastCGI (`nphp-cgi -b`, or a socket on standard
    /// input): `cgi-fcgi`.
    CgiFastCgi,
    /// php-cgi run as a CGI program (or from a shell): the variables are
    /// its environment.
    CgiProgram,
}

impl GatewayKind {
    /// `php_sapi_name()`.
    pub fn get_sapi_name(self) -> &'static str {
        match self {
            GatewayKind::ProcessManager => "fpm-fcgi",
            GatewayKind::CgiFastCgi | GatewayKind::CgiProgram => "cgi-fcgi",
        }
    }
}

/// What a server gives every request.
pub struct GatewayContext {
    pub gateway_kind: GatewayKind,
    /// The number of workers (`FCGI_MAX_CONNS` and `FCGI_MAX_REQS`).
    pub worker_count: usize,
    /// The worker's environment (php-fpm's `clear_env` and `env[...]`, or
    /// php-cgi's own environment), before the request's variables.
    pub environment_items: Vec<(Vec<u8>, Vec<u8>)>,
    /// php-fpm's `security.limit_extensions` (empty: any script).
    pub limit_extension_items: Vec<String>,
    /// php-fpm's status page, access log and scoreboard (`nphp fpm`).
    pub pool_reporting: Option<PoolReporting>,
    /// nphp's limits on what a FastCGI client sends.
    pub fastcgi_limit: crate::fastcgi_connection::FastCgiLimit,
}

/// What `nphp fpm` reports of its requests.
pub struct PoolReporting {
    /// The pool's name (`[www]`).
    pub pool_name: String,
    pub server_scoreboard: std::sync::Arc<crate::server_scoreboard::ServerScoreboard>,
    /// `pm.status_path`, `ping.path`, `ping.response`.
    pub status_setting: crate::status_page::StatusSetting,
    /// `access.log` and `access.format`.
    pub access_setting: Option<AccessSetting>,
}

/// php-fpm's access log of a pool.
pub struct AccessSetting {
    pub log_file: std::sync::Arc<crate::access_log::LogFile>,
    pub access_format: String,
    /// `access.suppress_path[]`: successful `GET`s of these paths (no
    /// query, no body) aren't logged.
    pub suppress_path_items: Vec<String>,
}

/// A request, as read.
pub struct GatewayRequest {
    pub parameter_environment: ParameterEnvironment,
    pub request_body: Vec<u8>,
    /// php-cgi from a shell: the script named on the command line, when
    /// the environment names none.
    pub script_override: Option<Vec<u8>>,
    /// php-cgi from a shell: the arguments after the script, joined with
    /// `&`, as the query string.
    pub query_override: Option<Vec<u8>>,
    /// php-cgi from a shell with no script: the code read from standard
    /// input.
    pub standard_input_code: Option<Vec<u8>>,
    /// Whether the script runs from its own folder (php-cgi's `-C` says
    /// no).
    pub is_changing_dir: bool,
}

/// php-src's `fcgi_hash` of a request's parameters: a name keeps its
/// place when set again; a removed one leaves its place empty; a new one
/// goes after the others. `$_SERVER` lists them newest first.
///
/// The places of the names set are kept in a map, so a request with many
/// parameters is read in linear time (a hostile client can send hundreds
/// of thousands).
#[derive(Default, Clone)]
pub struct ParameterEnvironment {
    entry_items: Vec<(Vec<u8>, Option<Vec<u8>>)>,
    /// The place in `entry_items` of each name that is set.
    entry_index_map: std::collections::HashMap<Vec<u8>, usize>,
}

impl ParameterEnvironment {
    pub fn find_value(&self, entry_name: &[u8]) -> Option<&[u8]> {
        let entry_index = *self.entry_index_map.get(entry_name)?;
        self.entry_items[entry_index].1.as_deref()
    }

    /// The number of parameters set.
    pub fn count_set_items(&self) -> usize {
        self.entry_index_map.len()
    }

    pub fn find_owned(&self, entry_name: &[u8]) -> Option<Vec<u8>> {
        self.find_value(entry_name).map(<[u8]>::to_vec)
    }

    /// php-src's `FCGI_PUTENV()`: `None` removes.
    pub fn set_value(&mut self, entry_name: &[u8], entry_value: Option<&[u8]>) {
        let existing_index = self.entry_index_map.get(entry_name).copied();
        match (existing_index, entry_value) {
            (Some(existing_index), Some(entry_value)) => {
                self.entry_items[existing_index].1 = Some(entry_value.to_vec())
            }
            (Some(existing_index), None) => {
                self.entry_items[existing_index].1 = None;
                self.entry_index_map.remove(entry_name);
            }
            (None, Some(entry_value)) => {
                self.entry_index_map
                    .insert(entry_name.to_vec(), self.entry_items.len());
                self.entry_items
                    .push((entry_name.to_vec(), Some(entry_value.to_vec())));
            }
            (None, None) => {}
        }
    }

    /// A CGI program's environment in its own order (`environ`), values
    /// cut at a NUL byte.
    pub fn collect_ordered_items(&self) -> Vec<(Vec<u8>, Vec<u8>)> {
        self.entry_items
            .iter()
            .filter_map(|(item_name, item_value)| {
                let item_value = item_value.as_ref()?;
                Some((cut_at_nul(item_name), cut_at_nul(item_value)))
            })
            .collect()
    }

    /// The parameters as `$_SERVER` lists them: newest first, values cut
    /// at a NUL byte (php-src reads them as C strings).
    pub fn collect_listed_items(&self) -> Vec<(Vec<u8>, Vec<u8>)> {
        self.entry_items
            .iter()
            .rev()
            .filter_map(|(item_name, item_value)| {
                let item_value = item_value.as_ref()?;
                Some((cut_at_nul(item_name), cut_at_nul(item_value)))
            })
            .collect()
    }
}

pub fn cut_at_nul(text_bytes: &[u8]) -> Vec<u8> {
    text_bytes[..text_bytes
        .iter()
        .position(|text_byte| *text_byte == 0)
        .unwrap_or(text_bytes.len())]
        .to_vec()
}

/// What php-fpm's `init_request_info()` works out.
pub struct RequestInfo {
    /// The script to run (`SG(request_info).path_translated`).
    pub path_translated: Option<Vec<u8>>,
    /// `SG(request_info).request_uri`: the script's name, for `PHP_SELF`.
    pub request_uri: Option<Vec<u8>>,
    pub request_method: Option<Vec<u8>>,
    pub query_string: Vec<u8>,
    pub content_type: Vec<u8>,
    pub response_code: i64,
}

/// php-src's `is_valid_path()`: no `..` path segment.
pub fn is_valid_path(path_bytes: &[u8]) -> bool {
    !path_bytes
        .split(|path_byte| *path_byte == b'/' || *path_byte == b'\\')
        .any(|path_segment| path_segment == b"..")
}

fn is_regular_file(path_bytes: &[u8]) -> bool {
    use std::os::unix::ffi::OsStrExt;
    std::fs::metadata(std::ffi::OsStr::from_bytes(path_bytes))
        .is_ok_and(|file_metadata| file_metadata.is_file())
}

fn has_real_path(path_bytes: &[u8]) -> bool {
    use std::os::unix::ffi::OsStrExt;
    std::fs::canonicalize(std::ffi::OsStr::from_bytes(path_bytes)).is_ok()
}

/// php-src's `php_raw_url_decode()`.
pub fn decode_raw_url(encoded_bytes: &[u8]) -> Vec<u8> {
    let mut decoded_bytes = Vec::with_capacity(encoded_bytes.len());
    let mut byte_index = 0;
    while byte_index < encoded_bytes.len() {
        if encoded_bytes[byte_index] == b'%'
            && byte_index + 2 < encoded_bytes.len()
            && let (Some(high_digit), Some(low_digit)) = (
                (encoded_bytes[byte_index + 1] as char).to_digit(16),
                (encoded_bytes[byte_index + 2] as char).to_digit(16),
            )
        {
            decoded_bytes.push((high_digit * 16 + low_digit) as u8);
            byte_index += 3;
            continue;
        }
        decoded_bytes.push(encoded_bytes[byte_index]);
        byte_index += 1;
    }
    decoded_bytes
}

/// php-fpm's `init_request_info()`: the script's path and name, worked
/// out from the CGI variables as `cgi.fix_pathinfo` says (the variables
/// it corrects are changed in `parameter_environment`, keeping the
/// originals as `ORIG_*`).
pub fn init_request_info(
    parameter_environment: &mut ParameterEnvironment,
    is_fixing_pathinfo: bool,
    is_discarding_path: bool,
    document_root_setting: Option<&[u8]>,
) -> RequestInfo {
    let mut request_info = RequestInfo {
        path_translated: None,
        request_uri: None,
        request_method: parameter_environment.find_owned(b"REQUEST_METHOD"),
        query_string: Vec::new(),
        content_type: Vec::new(),
        response_code: 200,
    };
    let mut env_script_filename = parameter_environment.find_owned(b"SCRIPT_FILENAME");
    let env_path_translated = parameter_environment.find_owned(b"PATH_TRANSLATED");
    let mut script_path_translated = env_script_filename
        .clone()
        .or_else(|| env_path_translated.clone());
    let Some(mut translated_path) = script_path_translated.take() else {
        return request_info;
    };
    let mut env_path_info = parameter_environment.find_owned(b"PATH_INFO");
    let mut env_script_name = parameter_environment.find_owned(b"SCRIPT_NAME");
    let mut is_path_info_changed = false;
    // The IIS hack: its PATH_INFO starts with SCRIPT_NAME.
    if let (Some(server_software), Some(script_name), Some(path_info)) = (
        parameter_environment.find_owned(b"SERVER_SOFTWARE"),
        env_script_name.as_ref(),
        env_path_info.clone(),
    ) && server_software.starts_with(b"Microsoft-IIS")
        && path_info.starts_with(script_name)
    {
        parameter_environment.set_value(b"ORIG_PATH_INFO", Some(&path_info));
        let rest_info = path_info[script_name.len()..].to_vec();
        env_path_info = (!rest_info.is_empty()).then_some(rest_info);
        parameter_environment.set_value(b"PATH_INFO", env_path_info.as_deref());
        is_path_info_changed = true;
    }
    // Apache's mod_proxy_fcgi: `proxy:fcgi://host:port/path?query`.
    let mut is_apache_proxy = false;
    if let Some(script_filename) = env_script_filename.clone() {
        for proxy_prefix in [&b"proxy:fcgi://"[..], b"proxy:balancer://"] {
            let current_filename = env_script_filename
                .clone()
                .unwrap_or(script_filename.clone());
            if current_filename.len() >= proxy_prefix.len()
                && current_filename[..proxy_prefix.len()].eq_ignore_ascii_case(proxy_prefix)
            {
                let mut new_filename = current_filename.clone();
                if let Some(slash_offset) = current_filename[proxy_prefix.len()..]
                    .iter()
                    .position(|path_byte| *path_byte == b'/')
                {
                    new_filename = current_filename[proxy_prefix.len() + slash_offset..].to_vec();
                    is_apache_proxy = true;
                }
                if let Some(query_index) =
                    new_filename.iter().position(|path_byte| *path_byte == b'?')
                {
                    new_filename.truncate(query_index);
                }
                parameter_environment.set_value(b"SCRIPT_FILENAME", Some(&new_filename));
                env_script_filename = Some(new_filename);
            }
        }
        if is_apache_proxy && let Some(script_filename) = &env_script_filename {
            let decoded_filename = decode_raw_url(script_filename);
            parameter_environment.set_value(b"SCRIPT_FILENAME", Some(&decoded_filename));
            env_script_filename = Some(decoded_filename);
        }
        if let Some(script_filename) = &env_script_filename {
            translated_path = script_filename.clone();
        }
    }
    if is_fixing_pathinfo {
        let env_redirect_url = parameter_environment.find_owned(b"REDIRECT_URL");
        let mut env_document_root = parameter_environment.find_owned(b"DOCUMENT_ROOT");
        let orig_path_translated = env_path_translated.clone();
        let orig_path_info = env_path_info.clone();
        let orig_script_name = env_script_name.clone();
        let orig_script_filename = env_script_filename.clone();
        let mut is_script_name_changed = false;
        if env_document_root.is_none()
            && let Some(document_root) =
                document_root_setting.filter(|root_bytes| !root_bytes.is_empty())
        {
            parameter_environment.set_value(b"DOCUMENT_ROOT", Some(document_root));
            env_document_root = Some(document_root.to_vec());
        }
        if !is_apache_proxy
            && let (Some(path_translated), Some(redirect_url)) =
                (&env_path_translated, &env_redirect_url)
            && *path_translated != translated_path
        {
            translated_path = path_translated.clone();
            env_script_name = Some(redirect_url.clone());
            is_script_name_changed = true;
        }
        if !translated_path.is_empty()
            && (translated_path.ends_with(b"/") || !has_real_path(&translated_path))
        {
            // The file doesn't exist: look for the script by cutting
            // `/...` off the end (`/info.php/test`).
            let full_length = translated_path.len();
            let mut base_path = translated_path.clone();
            let mut is_found = false;
            loop {
                let slash_index = base_path
                    .iter()
                    .rposition(|path_byte| *path_byte == b'/')
                    .or_else(|| base_path.iter().rposition(|path_byte| *path_byte == b'\\'));
                let Some(slash_index) = slash_index else {
                    break;
                };
                base_path.truncate(slash_index);
                if !is_regular_file(&base_path) {
                    continue;
                }
                is_found = true;
                let stripped_length = full_length - base_path.len();
                let path_info_length = env_path_info.as_ref().map_or(0, Vec::len);
                let (new_path_info, is_new_path_info) = if is_apache_proxy {
                    let new_path_info = translated_path[base_path.len()..].to_vec();
                    let is_new = stripped_length != 0
                        && orig_path_info
                            .as_ref()
                            .is_none_or(|orig_info| *orig_info != new_path_info);
                    (Some(new_path_info), is_new)
                } else {
                    match &env_path_info {
                        Some(path_info) if path_info_length > stripped_length => {
                            let info_offset = path_info_length - stripped_length;
                            (
                                Some(path_info[info_offset..].to_vec()),
                                info_offset != 0 || is_path_info_changed,
                            )
                        }
                        _ => (None, false),
                    }
                };
                if is_new_path_info && let Some(new_path_info) = &new_path_info {
                    if let Some(orig_info) = &orig_path_info {
                        parameter_environment.set_value(b"ORIG_PATH_INFO", Some(orig_info));
                        let current_info = env_path_info.clone().unwrap_or_default();
                        let script_part = if current_info.ends_with(new_path_info) {
                            current_info[..current_info.len() - new_path_info.len()].to_vec()
                        } else {
                            current_info
                        };
                        if orig_script_name
                            .as_ref()
                            .is_none_or(|orig_name| *orig_name != script_part)
                        {
                            if let Some(orig_name) = &orig_script_name {
                                parameter_environment
                                    .set_value(b"ORIG_SCRIPT_NAME", Some(orig_name));
                            }
                            parameter_environment.set_value(b"SCRIPT_NAME", Some(&script_part));
                            request_info.request_uri = Some(script_part);
                        } else {
                            request_info.request_uri = orig_script_name.clone();
                        }
                    } else if is_apache_proxy
                        && let Some(script_name) = &env_script_name
                        && script_name.len() > stripped_length
                        && script_name.ends_with(new_path_info)
                    {
                        if let Some(orig_name) = &orig_script_name {
                            parameter_environment.set_value(b"ORIG_SCRIPT_NAME", Some(orig_name));
                        }
                        let cut_name =
                            script_name[..script_name.len() - new_path_info.len()].to_vec();
                        parameter_environment.set_value(b"SCRIPT_NAME", Some(&cut_name));
                        request_info.request_uri = Some(cut_name);
                    }
                    parameter_environment.set_value(b"PATH_INFO", Some(new_path_info));
                    env_path_info = Some(new_path_info.clone());
                }
                if orig_script_filename
                    .as_ref()
                    .is_none_or(|orig_filename| *orig_filename != base_path)
                {
                    if let Some(orig_filename) = &orig_script_filename {
                        parameter_environment
                            .set_value(b"ORIG_SCRIPT_FILENAME", Some(orig_filename));
                    }
                    parameter_environment.set_value(b"SCRIPT_FILENAME", Some(&base_path));
                }
                translated_path = base_path.clone();
                // PATH_TRANSLATED = DOCUMENT_ROOT + PATH_INFO, or the
                // script's path without SCRIPT_NAME, plus PATH_INFO.
                let path_info_bytes = env_path_info.clone().unwrap_or_default();
                let new_translated = if let Some(document_root) = &env_document_root {
                    let mut root_bytes = document_root.clone();
                    if root_bytes.ends_with(b"/") {
                        root_bytes.pop();
                    }
                    root_bytes.extend_from_slice(&path_info_bytes);
                    Some(root_bytes)
                } else if let Some(script_name) = &env_script_name
                    && nphp_ext_api::sapi_request::find_bytes(&base_path, script_name, 0).is_some()
                {
                    let mut prefix_bytes =
                        base_path[..base_path.len() - script_name.len()].to_vec();
                    prefix_bytes.extend_from_slice(&path_info_bytes);
                    Some(prefix_bytes)
                } else {
                    None
                };
                if let Some(new_translated) = new_translated {
                    if let Some(orig_translated) = &orig_path_translated {
                        parameter_environment
                            .set_value(b"ORIG_PATH_TRANSLATED", Some(orig_translated));
                    }
                    parameter_environment.set_value(b"PATH_TRANSLATED", Some(&new_translated));
                }
                break;
            }
            if !is_found {
                if let Some(orig_filename) = &orig_script_filename {
                    parameter_environment.set_value(b"ORIG_SCRIPT_FILENAME", Some(orig_filename));
                }
                parameter_environment.set_value(b"SCRIPT_FILENAME", None);
                translated_path.clear();
                request_info.response_code = 404;
            }
            if request_info.request_uri.is_none() {
                if orig_script_name != env_script_name {
                    if let Some(orig_name) = &orig_script_name {
                        parameter_environment.set_value(b"ORIG_SCRIPT_NAME", Some(orig_name));
                    }
                    parameter_environment.set_value(b"SCRIPT_NAME", env_script_name.as_deref());
                }
                request_info.request_uri = env_script_name.clone();
            }
            if !is_found {
                request_info.query_string = parameter_environment
                    .find_owned(b"QUERY_STRING")
                    .unwrap_or_default();
                request_info.content_type = parameter_environment
                    .find_owned(b"CONTENT_TYPE")
                    .unwrap_or_default();
                return request_info;
            }
        } else {
            if orig_script_filename
                .as_ref()
                .is_none_or(|orig_filename| *orig_filename != translated_path)
            {
                if let Some(orig_filename) = &orig_script_filename {
                    parameter_environment.set_value(b"ORIG_SCRIPT_FILENAME", Some(orig_filename));
                }
                parameter_environment.set_value(b"SCRIPT_FILENAME", Some(&translated_path));
            }
            if !is_apache_proxy && env_redirect_url.is_some() {
                if let Some(orig_info) = &orig_path_info {
                    parameter_environment.set_value(b"ORIG_PATH_INFO", Some(orig_info));
                    parameter_environment.set_value(b"PATH_INFO", None);
                }
                if let Some(orig_translated) = &orig_path_translated {
                    parameter_environment.set_value(b"ORIG_PATH_TRANSLATED", Some(orig_translated));
                    parameter_environment.set_value(b"PATH_TRANSLATED", None);
                }
            }
            if is_script_name_changed {
                if let Some(orig_name) = &orig_script_name {
                    parameter_environment.set_value(b"ORIG_SCRIPT_NAME", Some(orig_name));
                }
                parameter_environment.set_value(b"SCRIPT_NAME", env_script_name.as_deref());
            }
            request_info.request_uri = env_script_name.clone();
        }
    } else {
        request_info.request_uri = env_path_info.clone().or_else(|| env_script_name.clone());
        if !is_discarding_path && let Some(path_translated) = &env_path_translated {
            translated_path = path_translated.clone();
        }
    }
    if is_valid_path(&translated_path) && !translated_path.is_empty() {
        request_info.path_translated = Some(cut_at_nul(&translated_path));
    }
    request_info.query_string = parameter_environment
        .find_owned(b"QUERY_STRING")
        .unwrap_or_default();
    request_info.content_type = parameter_environment
        .find_owned(b"CONTENT_TYPE")
        .unwrap_or_default();
    request_info
}

/// php-src's `http_status_map` (the text of a `Status:` line).
pub fn find_status_text(status_code: i64) -> Option<&'static str> {
    let status_text = crate::http_status::find_status_text(status_code);
    (status_text != "Unknown Status Code").then_some(status_text)
}

/// php-cgi's and php-fpm's `sapi_cgi_send_headers()`: `Status:` first when
/// the code isn't 200 (and no `Status:` header was set), then the headers
/// in order (no `Content-Type` for a 304), then the default content type,
/// and the empty line.
pub fn format_cgi_head(response_head: &ResponseHead) -> Vec<u8> {
    let mut response_code = response_head.response_code;
    let mut header_bytes = Vec::new();
    let is_status_header = |header_line: &Vec<u8>| {
        header_line.len() > 7 && header_line[..7].eq_ignore_ascii_case(b"status:")
    };
    let mut is_status_sent = false;
    // `header("HTTP/1.1 403 Forbidden")`: `Status:` and what follows the
    // protocol, and the `Status:` headers are left out.
    let status_rest = response_head
        .status_line
        .as_ref()
        .filter(|status_line| {
            status_line.len() >= 5 && status_line[..5].eq_ignore_ascii_case(b"HTTP/")
        })
        .and_then(|status_line| {
            let space_index = status_line
                .iter()
                .position(|line_byte| *line_byte == b' ')?;
            (space_index >= 5).then(|| status_line[space_index..].to_vec())
        });
    if response_code != 200
        && let Some(status_rest) = status_rest
    {
        header_bytes.extend_from_slice(b"Status:");
        header_bytes.extend_from_slice(&status_rest);
        header_bytes.extend_from_slice(b"\r\n");
        let code_text: String = String::from_utf8_lossy(&status_rest)
            .trim_start()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        response_code = code_text.parse().unwrap_or(0);
        is_status_sent = true;
    } else if response_code != 200 && !response_head.header_items.iter().any(is_status_header) {
        match find_status_text(response_code) {
            Some(status_text) => header_bytes
                .extend_from_slice(format!("Status: {response_code} {status_text}\r\n").as_bytes()),
            None => {
                header_bytes.extend_from_slice(format!("Status: {response_code}\r\n").as_bytes())
            }
        }
        is_status_sent = true;
    }
    let mut has_content_type = false;
    for header_line in &response_head.header_items {
        if header_line.is_empty() {
            continue;
        }
        let is_content_type =
            header_line.len() > 13 && header_line[..13].eq_ignore_ascii_case(b"content-type:");
        has_content_type |= is_content_type;
        if is_status_header(header_line) {
            if is_status_sent {
                continue;
            }
            is_status_sent = true;
        } else if response_code == 304 && is_content_type {
            continue;
        }
        header_bytes.extend_from_slice(header_line);
        header_bytes.extend_from_slice(b"\r\n");
    }
    if !has_content_type && response_code != 304 {
        header_bytes.extend_from_slice(b"Content-type: text/html; charset=UTF-8\r\n");
    }
    header_bytes.extend_from_slice(b"\r\n");
    header_bytes
}

/// Reads an INI flag as configured for the server (php.ini, `-d`, the
/// pool's `php_value`).
pub fn read_configured_flag(
    vm_setting: &VmSetting,
    setting_name: &str,
    default_value: bool,
) -> bool {
    vm_setting
        .configured_ini_items
        .iter()
        .rev()
        .find(|(configured_name, _)| configured_name == setting_name)
        .map_or(default_value, |(_, configured_value)| {
            !matches!(
                configured_value.trim().to_ascii_lowercase().as_str(),
                "0" | "" | "off" | "no" | "false" | "none"
            )
        })
}

/// Runs one request: works out the script, then runs it with the
/// request's variables, the response going to `response_channel`.
/// Returns the script's exit status (php-cgi exits with it).
pub fn run_gateway_request(
    gateway_request: &GatewayRequest,
    response_channel: &Rc<ResponseChannel>,
    gateway_context: &GatewayContext,
    base_setting: &VmSetting,
    worker_slot: Option<&crate::server_scoreboard::WorkerSlot>,
) -> u8 {
    let gateway_kind = gateway_context.gateway_kind;
    let is_fixing_pathinfo = read_configured_flag(base_setting, "cgi.fix_pathinfo", true);
    let is_discarding_path = read_configured_flag(base_setting, "cgi.discard_path", false);
    let document_root_setting = base_setting
        .configured_ini_items
        .iter()
        .rev()
        .find(|(configured_name, _)| configured_name == "doc_root")
        .map(|(_, configured_value)| configured_value.as_bytes().to_vec());
    let mut parameter_environment = gateway_request.parameter_environment.clone();
    let mut request_info = init_request_info(
        &mut parameter_environment,
        is_fixing_pathinfo,
        is_discarding_path,
        document_root_setting.as_deref(),
    );
    let has_script_variable = gateway_request
        .parameter_environment
        .find_value(b"SCRIPT_FILENAME")
        .or_else(|| {
            gateway_request
                .parameter_environment
                .find_value(b"PATH_TRANSLATED")
        })
        .is_some();
    if gateway_kind != GatewayKind::ProcessManager {
        // php-cgi's init_request_info() reads the method and the content
        // type only along with a script variable.
        if !has_script_variable {
            request_info.request_method = None;
            request_info.content_type.clear();
        }
        // From a shell: the script named on the command line wins, and
        // the arguments make the query string when there is none.
        if let Some(script_override) = &gateway_request.script_override {
            request_info.path_translated = Some(script_override.clone());
        }
        let has_query_string =
            has_script_variable && parameter_environment.find_value(b"QUERY_STRING").is_some();
        if !has_query_string && let Some(query_override) = &gateway_request.query_override {
            request_info.query_string = query_override.clone();
        }
    }
    let mut vm_setting = base_setting.clone();
    // PHP_VALUE and PHP_ADMIN_VALUE: settings for this request, one per
    // line (php-fpm only).
    if gateway_kind == GatewayKind::ProcessManager {
        for value_name in [&b"PHP_VALUE"[..], b"PHP_ADMIN_VALUE"] {
            if let Some(setting_lines) = parameter_environment.find_value(value_name) {
                for setting_line in String::from_utf8_lossy(setting_lines).lines() {
                    if let Some((setting_name, setting_value)) = setting_line.split_once('=') {
                        let setting_value = setting_value.trim().trim_matches('"');
                        vm_setting.apply_ini_setting(setting_name.trim(), setting_value);
                    }
                }
            }
        }
    }
    // `.user.ini` files (php-src's `sapi_cgi_activate()`): after
    // PHP_VALUE, but never over a PHP_ADMIN_VALUE setting, which php-fpm
    // makes `INI_SYSTEM`.
    if let (Some(script_path), Some(document_root)) = (
        request_info.path_translated.as_deref(),
        gateway_request
            .parameter_environment
            .find_value(b"DOCUMENT_ROOT"),
    ) {
        let admin_name_items: Vec<String> = if gateway_kind == GatewayKind::ProcessManager {
            gateway_request
                .parameter_environment
                .find_value(b"PHP_ADMIN_VALUE")
                .map(|setting_lines| {
                    String::from_utf8_lossy(setting_lines)
                        .lines()
                        .filter_map(|setting_line| setting_line.split_once('='))
                        .map(|(setting_name, _)| setting_name.trim().to_string())
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        for (setting_name, setting_value) in
            crate::user_ini::collect_user_settings(&vm_setting, script_path, document_root)
        {
            if !admin_name_items.contains(&setting_name) {
                vm_setting.apply_ini_setting(&setting_name, &setting_value);
            }
        }
    }
    let is_expose_php = read_configured_flag(&vm_setting, "expose_php", true);
    {
        let response_state = response_channel.find_response_state();
        let mut sapi_response = response_state.borrow_mut();
        sapi_response.response_code = Some(request_info.response_code);
        // A body over `post_max_size` is reported while php-src reads it
        // (`sapi_activate()`), before `X-Powered-By` is added: a shown
        // warning sends the headers without it.
        let is_warning_shown_early = request_info.request_method.as_deref() == Some(b"POST")
            && is_body_over_limit(&vm_setting, gateway_request.request_body.len())
            && vm_setting.error_display != nphp_vm::error_output::ErrorDisplay::Hidden;
        if is_expose_php && !is_warning_shown_early {
            sapi_response
                .header_items
                .push(b"X-Powered-By: PHP/8.5.13".to_vec());
        }
    }
    if let Some(worker_slot) = worker_slot {
        worker_slot.describe_request(describe_scoreboard_request(
            &parameter_environment,
            &request_info,
        ));
    }
    let request_method = match request_info.request_method.clone() {
        Some(request_method) => request_method,
        // php-fpm: not an HTTP request, the empty answer.
        None if gateway_kind == GatewayKind::ProcessManager => return 0,
        None => Vec::new(),
    };
    let mut response_writer = response_channel.create_writer();
    // php-fpm's status and ping pages, before the script is looked for.
    if let Some(pool_reporting) = &gateway_context.pool_reporting {
        let request_uri =
            String::from_utf8_lossy(request_info.request_uri.as_deref().unwrap_or_default())
                .into_owned();
        if pool_reporting.status_setting.is_status_uri(&request_uri) {
            if let Some(worker_slot) = worker_slot {
                worker_slot.mark_executing();
            }
            let charset = base_setting
                .configured_ini_items
                .iter()
                .rev()
                .find(|(setting_name, _)| setting_name == "default_charset")
                .map_or_else(
                    || "UTF-8".to_string(),
                    |(_, setting_value)| setting_value.clone(),
                );
            let server_scoreboard = pool_reporting.server_scoreboard.clone();
            if let Some(status_answer) = pool_reporting.status_setting.answer_status_request(
                &request_uri,
                &String::from_utf8_lossy(&request_info.query_string),
                request_method == b"HEAD",
                &charset,
                &move || server_scoreboard.take_snapshot(),
            ) {
                response_channel.set_response_code(200);
                {
                    let response_state = response_channel.find_response_state();
                    let mut sapi_response = response_state.borrow_mut();
                    for header_line in status_answer.header_items {
                        sapi_response.header_items.push(header_line.into_bytes());
                    }
                }
                let _ = response_writer.write_all(status_answer.body_text.as_bytes());
                return 0;
            }
        }
    }
    if request_info.path_translated.is_none()
        && let Some(source_code) = &gateway_request.standard_input_code
    {
        // php-cgi from a shell with no script: the code on standard input.
        vm_setting.sapi_request = build_sapi_request(
            &parameter_environment,
            &request_info,
            request_method,
            gateway_request,
            gateway_context,
            is_fixing_pathinfo,
        );
        vm_setting.sapi_response = response_channel.find_response_state();
        return run_script_code(
            source_code.clone(),
            "Standard input code",
            &vm_setting,
            &mut response_writer,
        )
        .exit_code;
    }
    let Some(script_path) = request_info.path_translated.clone() else {
        response_channel.set_response_code(404);
        if gateway_kind == GatewayKind::ProcessManager {
            response_channel.write_error_text(b"Primary script unknown");
            let _ = response_writer.write_all(b"File not found.\n");
        } else {
            let _ = response_writer.write_all(b"No input file specified.\n");
        }
        return 255;
    };
    let script_text = String::from_utf8_lossy(&script_path).into_owned();
    if gateway_kind == GatewayKind::ProcessManager
        && !gateway_context.limit_extension_items.is_empty()
        && !gateway_context
            .limit_extension_items
            .iter()
            .any(|extension_text| script_text.ends_with(extension_text.as_str()))
    {
        response_channel.write_error_text(
            format!(
                "Access to the script '{script_text}' has been denied (see security.limit_extensions)"
            )
            .as_bytes(),
        );
        response_channel.set_response_code(403);
        let _ = response_writer.write_all(b"Access denied.\n");
        return 255;
    }
    vm_setting.sapi_request = build_sapi_request(
        &parameter_environment,
        &request_info,
        request_method,
        gateway_request,
        gateway_context,
        is_fixing_pathinfo,
    );
    vm_setting.sapi_response = response_channel.find_response_state();
    if let Some(worker_slot) = worker_slot {
        worker_slot.mark_executing();
    }
    let script_file_path = std::path::PathBuf::from(&script_text);
    match run_script_file(
        &script_file_path,
        &vm_setting,
        &mut response_writer,
        gateway_request.is_changing_dir,
    ) {
        Ok(run_outcome) => run_outcome.exit_code,
        Err(read_error) => {
            let is_denied = read_error.kind() == std::io::ErrorKind::PermissionDenied;
            if gateway_kind == GatewayKind::ProcessManager {
                response_channel.write_error_text(
                    format!(
                        "Unable to open primary script: {script_text} ({})",
                        describe_os_error(&read_error)
                    )
                    .as_bytes(),
                );
            }
            response_channel.set_response_code(if is_denied { 403 } else { 404 });
            let _ = response_writer.write_all(if is_denied {
                b"Access denied.\n"
            } else {
                b"No input file specified.\n"
            });
            255
        }
    }
}

/// What the scoreboard keeps of a request (php-fpm's
/// `fpm_request_info()`): the method, the script's name, the query, the
/// Basic auth user, the script and the body's length.
fn describe_scoreboard_request(
    parameter_environment: &ParameterEnvironment,
    request_info: &RequestInfo,
) -> crate::server_scoreboard::RequestDescription {
    let read_text = |text_bytes: Option<&[u8]>| {
        String::from_utf8_lossy(&cut_at_nul(text_bytes.unwrap_or_default())).into_owned()
    };
    let auth_user = parameter_environment
        .find_value(b"HTTP_AUTHORIZATION")
        .and_then(decode_basic_authorization)
        .map(|(user_name, _)| String::from_utf8_lossy(&user_name).into_owned())
        .unwrap_or_default();
    crate::server_scoreboard::RequestDescription {
        request_method: read_text(request_info.request_method.as_deref()),
        request_uri: read_text(request_info.request_uri.as_deref()),
        query_string: read_text(Some(&request_info.query_string)),
        auth_user,
        script_filename: read_text(request_info.path_translated.as_deref()),
        content_length: parameter_environment
            .find_value(b"CONTENT_LENGTH")
            .and_then(|length_bytes| std::str::from_utf8(length_bytes).ok())
            .and_then(|length_text| length_text.trim().parse::<u64>().ok())
            .unwrap_or(0),
    }
}

/// Whether a body of `body_size` bytes is over `post_max_size`.
fn is_body_over_limit(vm_setting: &VmSetting, body_size: usize) -> bool {
    let post_max_size = vm_setting
        .configured_ini_items
        .iter()
        .rev()
        .find(|(setting_name, _)| setting_name == "post_max_size")
        .map_or(8 * 1024 * 1024, |(_, setting_value)| {
            nphp_ext_api::ini_syntax::parse_quantity_with_error(setting_value.as_bytes(), false).0
        });
    post_max_size > 0 && body_size as i64 > post_max_size
}

/// The request for the engine (php-fpm's and php-cgi's
/// `sapi_cgi_register_variables()`): `$_SERVER` is the worker's
/// environment, then the request's variables (a FastCGI request's newest
/// first; a CGI program's environment in its order), then `PHP_SELF`,
/// then the user and password of an `Authorization: Basic` header.
fn build_sapi_request(
    parameter_environment: &ParameterEnvironment,
    request_info: &RequestInfo,
    request_method: Vec<u8>,
    gateway_request: &GatewayRequest,
    gateway_context: &GatewayContext,
    is_fixing_pathinfo: bool,
) -> SapiRequest {
    let is_cgi_program = gateway_context.gateway_kind == GatewayKind::CgiProgram;
    let listed_items = if is_cgi_program {
        parameter_environment.collect_ordered_items()
    } else {
        parameter_environment.collect_listed_items()
    };
    let mut server_items = gateway_context.environment_items.clone();
    server_items.extend(listed_items.iter().cloned());
    let mut php_self = request_info.request_uri.clone().unwrap_or_default();
    if is_fixing_pathinfo && let Some(path_info) = parameter_environment.find_value(b"PATH_INFO") {
        php_self.extend_from_slice(&cut_at_nul(path_info));
    }
    server_items.push((b"PHP_SELF".to_vec(), php_self));
    if let Some(authorization_value) = parameter_environment.find_value(b"HTTP_AUTHORIZATION")
        && let Some((user_name, user_password)) = decode_basic_authorization(authorization_value)
    {
        server_items.push((b"PHP_AUTH_USER".to_vec(), user_name));
        server_items.push((b"PHP_AUTH_PW".to_vec(), user_password));
    }
    let (sapi_environment_items, process_environment_items) = if is_cgi_program {
        // getenv() reads the program's environment, as the request changed
        // it.
        (Vec::new(), listed_items.clone())
    } else {
        (
            listed_items.clone(),
            gateway_context.environment_items.clone(),
        )
    };
    SapiRequest {
        sapi_name: gateway_context.gateway_kind.get_sapi_name().to_string(),
        argv_items: Vec::new(),
        server_variable_items: server_items,
        query_string: request_info.query_string.clone(),
        cookie_header: parameter_environment
            .find_owned(b"HTTP_COOKIE")
            .unwrap_or_default(),
        content_type: request_info.content_type.clone(),
        request_method,
        request_body: gateway_request.request_body.clone(),
        upload_dir: None,
        request_header_items: collect_request_header_items(&listed_items),
        sapi_environment_items,
        process_environment_items: Some(process_environment_items),
    }
}

/// The request's headers from the CGI variables (php-src's
/// `sapi_add_request_header()`): `HTTP_X_FOO` as `X-Foo`, and the content
/// type and length.
pub fn collect_request_header_items(
    variable_items: &[(Vec<u8>, Vec<u8>)],
) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut header_items = Vec::new();
    for (variable_name, variable_value) in variable_items {
        let header_name = if variable_name.len() > 5 && variable_name.starts_with(b"HTTP_") {
            // The first letter as it is; `_` becomes `-` and the byte after
            // it stays as it is; other capitals are lowered.
            let name_bytes = &variable_name[5..];
            let mut header_name = vec![name_bytes[0]];
            let mut byte_index = 1;
            while byte_index < name_bytes.len() {
                let name_byte = name_bytes[byte_index];
                byte_index += 1;
                if name_byte == b'_' {
                    header_name.push(b'-');
                    if byte_index < name_bytes.len() {
                        header_name.push(name_bytes[byte_index]);
                        byte_index += 1;
                    }
                } else {
                    header_name.push(name_byte.to_ascii_lowercase());
                }
            }
            header_name
        } else if variable_name == b"CONTENT_TYPE" {
            b"Content-Type".to_vec()
        } else if variable_name == b"CONTENT_LENGTH" {
            b"Content-Length".to_vec()
        } else {
            continue;
        };
        header_items.push((header_name, variable_value.clone()));
    }
    header_items
}

/// php-src's `php_handle_auth_data()` for `Basic`: the user and the
/// password, base64-decoded.
pub fn decode_basic_authorization(authorization_value: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    if authorization_value.len() < 6 || !authorization_value[..6].eq_ignore_ascii_case(b"basic ") {
        return None;
    }
    let decoded_bytes = decode_base64(&authorization_value[6..])?;
    let colon_index = decoded_bytes
        .iter()
        .position(|decoded_byte| *decoded_byte == b':')?;
    Some((
        decoded_bytes[..colon_index].to_vec(),
        decoded_bytes[colon_index + 1..].to_vec(),
    ))
}

fn decode_base64(encoded_bytes: &[u8]) -> Option<Vec<u8>> {
    let mut decoded_bytes = Vec::new();
    let mut bit_buffer = 0u32;
    let mut bit_count = 0;
    for encoded_byte in encoded_bytes {
        let sextet_value = match encoded_byte {
            b'A'..=b'Z' => encoded_byte - b'A',
            b'a'..=b'z' => encoded_byte - b'a' + 26,
            b'0'..=b'9' => encoded_byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        bit_buffer = (bit_buffer << 6) | u32::from(sextet_value);
        bit_count += 6;
        if bit_count >= 8 {
            bit_count -= 8;
            decoded_bytes.push((bit_buffer >> bit_count) as u8);
        }
    }
    Some(decoded_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_environment(entry_items: &[(&str, &str)]) -> ParameterEnvironment {
        let mut parameter_environment = ParameterEnvironment::default();
        for (entry_name, entry_value) in entry_items {
            parameter_environment.set_value(entry_name.as_bytes(), Some(entry_value.as_bytes()));
        }
        parameter_environment
    }

    #[test]
    fn check_path_info_is_split_off() {
        let root_dir = std::env::temp_dir().join(format!("nphp-fpm-info-{}", std::process::id()));
        std::fs::create_dir_all(&root_dir).unwrap();
        std::fs::write(root_dir.join("info.php"), "<?php").unwrap();
        let root_text = root_dir.display().to_string();
        let mut parameter_environment = make_environment(&[
            (
                "SCRIPT_FILENAME",
                &format!("{root_text}/info.php/test/more"),
            ),
            ("SCRIPT_NAME", "/info.php/test/more"),
            ("PATH_INFO", "/info.php/test/more"),
            ("DOCUMENT_ROOT", &root_text),
            ("REQUEST_METHOD", "GET"),
        ]);
        let request_info = init_request_info(&mut parameter_environment, true, false, None);
        assert_eq!(
            request_info.path_translated.as_deref(),
            Some(format!("{root_text}/info.php").as_bytes())
        );
        assert_eq!(request_info.request_uri.as_deref(), Some(&b"/info.php"[..]));
        assert_eq!(
            parameter_environment.find_value(b"PATH_INFO"),
            Some(&b"/test/more"[..])
        );
        assert_eq!(
            parameter_environment.find_value(b"ORIG_SCRIPT_FILENAME"),
            Some(format!("{root_text}/info.php/test/more").as_bytes())
        );
        std::fs::remove_dir_all(&root_dir).unwrap();
    }

    #[test]
    fn check_missing_script_and_dot_dot() {
        let mut parameter_environment = make_environment(&[
            ("SCRIPT_FILENAME", "/no/such/dir/x.php"),
            ("REQUEST_METHOD", "GET"),
        ]);
        let request_info = init_request_info(&mut parameter_environment, true, false, None);
        assert!(request_info.path_translated.is_none());
        assert_eq!(request_info.response_code, 404);
        assert!(!is_valid_path(b"/var/www/../etc/passwd"));
        assert!(is_valid_path(b"/var/www/a..b/c.php"));
    }

    #[test]
    fn check_basic_authorization() {
        assert_eq!(
            decode_basic_authorization(b"Basic dXNlcjpwYXNz"),
            Some((b"user".to_vec(), b"pass".to_vec()))
        );
        assert_eq!(decode_basic_authorization(b"Bearer abc"), None);
        assert_eq!(decode_basic_authorization(b"Basic !!!"), None);
    }

    #[test]
    fn check_request_header_names() {
        let variable_items: Vec<(Vec<u8>, Vec<u8>)> = [
            "HTTP_X_TEST",
            "HTTP_X__TEST",
            "HTTP_X_",
            "CONTENT_TYPE",
            "SERVER_NAME",
        ]
        .iter()
        .map(|variable_name| (variable_name.as_bytes().to_vec(), b"v".to_vec()))
        .collect();
        let header_name_items: Vec<Vec<u8>> = collect_request_header_items(&variable_items)
            .into_iter()
            .map(|(header_name, _)| header_name)
            .collect();
        assert_eq!(
            header_name_items,
            [&b"X-Test"[..], b"X-_test", b"X-", b"Content-Type"]
        );
    }

    #[test]
    fn check_cgi_head_status_line() {
        let response_head = ResponseHead {
            response_code: 403,
            status_line: Some(b"HTTP/1.1 403 Forbidden".to_vec()),
            header_items: vec![b"Status: 403 Also Forbidden".to_vec()],
        };
        assert_eq!(
            format_cgi_head(&response_head),
            b"Status: 403 Forbidden\r\nContent-type: text/html; charset=UTF-8\r\n\r\n"
        );
        let response_head = ResponseHead {
            response_code: 304,
            status_line: None,
            header_items: vec![b"Content-Type: text/plain".to_vec(), b"X-A: 1".to_vec()],
        };
        assert_eq!(
            format_cgi_head(&response_head),
            b"Status: 304 Not Modified\r\nX-A: 1\r\n\r\n"
        );
    }
}
