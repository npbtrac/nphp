//! php-fpm's status and ping pages (`fpm_status.c`): `pm.status_path`
//! answers the pool's scoreboard as text, or with `?html`, `?xml`,
//! `?json` or `?openmetrics`, and with `?full` each worker too;
//! `ping.path` answers `ping.response`. `nphp serve` answers the same
//! pages for its own pool (`--status-path`, `--ping-path`).

use crate::server_scoreboard::{BoardSnapshot, ProcSnapshot};

/// Where the pages are.
#[derive(Debug, Clone, Default)]
pub struct StatusSetting {
    /// `pm.status_path`.
    pub status_path: Option<String>,
    /// `ping.path`.
    pub ping_path: Option<String>,
    /// `ping.response`.
    pub ping_response: String,
}

/// A page's answer: its headers (in php-fpm's order and spelling) and
/// its body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusAnswer {
    pub header_items: Vec<String>,
    pub body_text: String,
}

const EXPIRES_HEADER: &str = "Expires: Thu, 01 Jan 1970 00:00:00 GMT";
const CACHE_CONTROL_HEADER: &str = "Cache-Control: no-cache, no-store, must-revalidate, max-age=0";

impl StatusSetting {
    /// Whether `request_uri` (the script's name) is one of the pages.
    pub fn is_status_uri(&self, request_uri: &str) -> bool {
        self.status_path.as_deref() == Some(request_uri)
            || self.ping_path.as_deref() == Some(request_uri)
    }

    /// The answer for `request_uri` (`fpm_status_handle_request()`), none
    /// when it isn't one of the pages. `query_string` gives the options
    /// (the keys of `$_GET`); `is_head` leaves the body out. The
    /// `charset` is php's `default_charset`, which php adds to a
    /// `text/...` type.
    pub fn answer_status_request(
        &self,
        request_uri: &str,
        query_string: &str,
        is_head: bool,
        charset: &str,
        take_snapshot: &dyn Fn() -> BoardSnapshot,
    ) -> Option<StatusAnswer> {
        if self.ping_path.as_deref() == Some(request_uri) {
            return Some(StatusAnswer {
                header_items: vec![
                    format_text_type("text/plain", charset),
                    EXPIRES_HEADER.to_string(),
                    CACHE_CONTROL_HEADER.to_string(),
                ],
                body_text: if is_head {
                    String::new()
                } else {
                    self.ping_response.clone()
                },
            });
        }
        if self.status_path.as_deref() != Some(request_uri) {
            return None;
        }
        let query_key_items = collect_query_keys(query_string);
        let has_key = |key_name: &str| query_key_items.iter().any(|item_key| item_key == key_name);
        let is_full = has_key("full");
        let status_format = if has_key("html") {
            StatusFormat::Html
        } else if has_key("xml") {
            StatusFormat::Xml
        } else if has_key("json") {
            StatusFormat::Json
        } else if has_key("openmetrics") {
            StatusFormat::OpenMetrics
        } else {
            StatusFormat::Text
        };
        let mut header_items = vec![EXPIRES_HEADER.to_string(), CACHE_CONTROL_HEADER.to_string()];
        if is_head {
            return Some(StatusAnswer {
                header_items,
                body_text: String::new(),
            });
        }
        header_items.push(match status_format {
            StatusFormat::Html => format_text_type("text/html", charset),
            StatusFormat::Xml => format_text_type("text/xml", charset),
            StatusFormat::Json => "Content-Type: application/json".to_string(),
            StatusFormat::OpenMetrics => {
                "Content-Type: application/openmetrics-text; version=1.0.0; charset=utf-8"
                    .to_string()
            }
            StatusFormat::Text => format_text_type("text/plain", charset),
        });
        let board_snapshot = take_snapshot();
        Some(StatusAnswer {
            header_items,
            body_text: format_status_body(&board_snapshot, status_format, is_full),
        })
    }
}

/// The status page's formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusFormat {
    Text,
    Html,
    Xml,
    Json,
    OpenMetrics,
}

/// The status page's body, as `fpm_status_handle_request()` prints it.
pub fn format_status_body(
    board_snapshot: &BoardSnapshot,
    status_format: StatusFormat,
    is_full: bool,
) -> String {
    let start_text = match status_format {
        StatusFormat::Html | StatusFormat::Text => {
            format_local_time(board_snapshot.start_epoch, "%d/%b/%Y:%H:%M:%S %z")
        }
        _ => board_snapshot.start_epoch.to_string(),
    };
    let start_since = board_snapshot
        .now_epoch
        .saturating_sub(board_snapshot.start_epoch);
    // php-fpm prints the pool's name as it is, in every format.
    let pool_text = board_snapshot.pool_name.clone();
    let total_count = board_snapshot.idle_count + board_snapshot.active_count;
    let snapshot = board_snapshot;
    let mut body_text = match status_format {
        StatusFormat::Html => format!(
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Strict//EN\" \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd\">\n\
<html xmlns=\"http://www.w3.org/1999/xhtml\" xml:lang=\"en\" lang=\"en\">\n\
<head><title>PHP-FPM Status Page</title></head>\n\
<body>\n\
<table>\n\
<tr><th>pool</th><td>{pool_text}</td></tr>\n\
<tr><th>process manager</th><td>{}</td></tr>\n\
<tr><th>start time</th><td>{start_text}</td></tr>\n\
<tr><th>start since</th><td>{start_since}</td></tr>\n\
<tr><th>accepted conn</th><td>{}</td></tr>\n\
<tr><th>listen queue</th><td>{}</td></tr>\n\
<tr><th>max listen queue</th><td>{}</td></tr>\n\
<tr><th>listen queue len</th><td>{}</td></tr>\n\
<tr><th>idle processes</th><td>{}</td></tr>\n\
<tr><th>active processes</th><td>{}</td></tr>\n\
<tr><th>total processes</th><td>{total_count}</td></tr>\n\
<tr><th>max active processes</th><td>{}</td></tr>\n\
<tr><th>max children reached</th><td>{}</td></tr>\n\
<tr><th>slow requests</th><td>{}</td></tr>\n\
<tr><th>memory peak</th><td>{}</td></tr>\n\
</table>\n",
            snapshot.process_manager,
            snapshot.accepted_count,
            snapshot.listen_queue,
            snapshot.listen_queue_max,
            snapshot.listen_queue_len,
            snapshot.idle_count,
            snapshot.active_count,
            snapshot.active_max,
            snapshot.max_children_reached,
            snapshot.slow_count,
            snapshot.memory_peak,
        ),
        StatusFormat::Xml => format!(
            "<?xml version=\"1.0\" ?>\n\
<status>\n\
<pool>{pool_text}</pool>\n\
<process-manager>{}</process-manager>\n\
<start-time>{start_text}</start-time>\n\
<start-since>{start_since}</start-since>\n\
<accepted-conn>{}</accepted-conn>\n\
<listen-queue>{}</listen-queue>\n\
<max-listen-queue>{}</max-listen-queue>\n\
<listen-queue-len>{}</listen-queue-len>\n\
<idle-processes>{}</idle-processes>\n\
<active-processes>{}</active-processes>\n\
<total-processes>{total_count}</total-processes>\n\
<max-active-processes>{}</max-active-processes>\n\
<max-children-reached>{}</max-children-reached>\n\
<slow-requests>{}</slow-requests>\n\
<memory-peak>{}</memory-peak>\n",
            snapshot.process_manager,
            snapshot.accepted_count,
            snapshot.listen_queue,
            snapshot.listen_queue_max,
            snapshot.listen_queue_len,
            snapshot.idle_count,
            snapshot.active_count,
            snapshot.active_max,
            snapshot.max_children_reached,
            snapshot.slow_count,
            snapshot.memory_peak,
        ),
        StatusFormat::Json => format!(
            "{{\"pool\":\"{}\",\"process manager\":\"{}\",\"start time\":{start_text},\"start since\":{start_since},\"accepted conn\":{},\"listen queue\":{},\"max listen queue\":{},\"listen queue len\":{},\"idle processes\":{},\"active processes\":{},\"total processes\":{total_count},\"max active processes\":{},\"max children reached\":{},\"slow requests\":{},\"memory peak\":{}",
            pool_text,
            snapshot.process_manager,
            snapshot.accepted_count,
            snapshot.listen_queue,
            snapshot.listen_queue_max,
            snapshot.listen_queue_len,
            snapshot.idle_count,
            snapshot.active_count,
            snapshot.active_max,
            snapshot.max_children_reached,
            snapshot.slow_count,
            snapshot.memory_peak,
        ),
        StatusFormat::OpenMetrics => format!(
            "# HELP phpfpm_up Could pool {pool_text} using a {} PM on PHP-FPM be reached?\n\
# TYPE phpfpm_up gauge\n\
phpfpm_up 1\n\
# HELP phpfpm_start_since The number of seconds since FPM has started.\n\
# TYPE phpfpm_start_since counter\n\
phpfpm_start_since {start_since}\n\
# HELP phpfpm_accepted_connections The number of requests accepted by the pool.\n\
# TYPE phpfpm_accepted_connections counter\n\
phpfpm_accepted_connections {}\n\
# HELP phpfpm_listen_queue The number of requests in the queue of pending connections.\n\
# TYPE phpfpm_listen_queue gauge\n\
phpfpm_listen_queue {}\n\
# HELP phpfpm_max_listen_queue The maximum number of requests in the queue of pending connections since FPM has started.\n\
# TYPE phpfpm_max_listen_queue counter\n\
phpfpm_max_listen_queue {}\n\
# TYPE phpfpm_listen_queue_length gauge\n\
# HELP phpfpm_listen_queue_length The size of the socket queue of pending connections.\n\
phpfpm_listen_queue_length {}\n\
# HELP phpfpm_idle_processes The number of idle processes.\n\
# TYPE phpfpm_idle_processes gauge\n\
phpfpm_idle_processes {}\n\
# HELP phpfpm_active_processes The number of active processes.\n\
# TYPE phpfpm_active_processes gauge\n\
phpfpm_active_processes {}\n\
# HELP phpfpm_total_processes The number of idle + active processes.\n\
# TYPE phpfpm_total_processes gauge\n\
phpfpm_total_processes {total_count}\n\
# HELP phpfpm_max_active_processes The maximum number of active processes since FPM has started.\n\
# TYPE phpfpm_max_active_processes counter\n\
phpfpm_max_active_processes {}\n\
# HELP phpfpm_max_children_reached The number of times, the process limit has been reached, when pm tries to start more children (works only for pm 'dynamic' and 'ondemand').\n\
# TYPE phpfpm_max_children_reached counter\n\
phpfpm_max_children_reached {}\n\
# HELP phpfpm_slow_requests The number of requests that exceeded your 'request_slowlog_timeout' value.\n\
# TYPE phpfpm_slow_requests counter\n\
phpfpm_slow_requests {}\n\
# HELP phpfpm_memory_peak The memory usage peak since FPM has started.\n\
# TYPE phpfpm_memory_peak gauge\n\
phpfpm_memory_peak {}\n\
# EOF\n",
            snapshot.process_manager,
            snapshot.accepted_count,
            snapshot.listen_queue,
            snapshot.listen_queue_max,
            snapshot.listen_queue_len,
            snapshot.idle_count,
            snapshot.active_count,
            snapshot.active_max,
            snapshot.max_children_reached,
            snapshot.slow_count,
            snapshot.memory_peak,
        ),
        StatusFormat::Text => format!(
            "pool:                 {pool_text}\n\
process manager:      {}\n\
start time:           {start_text}\n\
start since:          {start_since}\n\
accepted conn:        {}\n\
listen queue:         {}\n\
max listen queue:     {}\n\
listen queue len:     {}\n\
idle processes:       {}\n\
active processes:     {}\n\
total processes:      {total_count}\n\
max active processes: {}\n\
max children reached: {}\n\
slow requests:        {}\n\
memory peak:          {}\n",
            snapshot.process_manager,
            snapshot.accepted_count,
            snapshot.listen_queue,
            snapshot.listen_queue_max,
            snapshot.listen_queue_len,
            snapshot.idle_count,
            snapshot.active_count,
            snapshot.active_max,
            snapshot.max_children_reached,
            snapshot.slow_count,
            snapshot.memory_peak,
        ),
    };
    if !is_full {
        body_text.push_str(match status_format {
            StatusFormat::Html => "</body></html>",
            StatusFormat::Xml => "</status>",
            StatusFormat::Json => "}",
            StatusFormat::OpenMetrics | StatusFormat::Text => "",
        });
        return body_text;
    }
    match status_format {
        StatusFormat::Html => body_text.push_str(
            "<table border=\"1\">\n<tr><th>pid</th><th>state</th><th>start time</th><th>start since</th><th>requests</th><th>request duration</th><th>request method</th><th>request uri</th><th>content length</th><th>user</th><th>script</th><th>last request cpu</th><th>last request memory</th></tr>\n",
        ),
        StatusFormat::Xml => body_text.push_str("<processes>\n"),
        StatusFormat::Json => body_text.push_str(", \"processes\":["),
        StatusFormat::OpenMetrics | StatusFormat::Text => {}
    }
    if status_format != StatusFormat::OpenMetrics {
        for (proc_index, proc_snapshot) in snapshot.proc_items.iter().enumerate() {
            if proc_index > 0 && status_format == StatusFormat::Json {
                body_text.push(',');
            }
            body_text.push_str(&format_proc_entry(
                proc_snapshot,
                status_format,
                snapshot.now_epoch,
            ));
        }
    }
    body_text.push_str(match status_format {
        StatusFormat::Html => "</table></body></html>",
        StatusFormat::Xml => "</processes>\n</status>",
        StatusFormat::Json => "]}",
        StatusFormat::OpenMetrics | StatusFormat::Text => "",
    });
    body_text
}

/// One worker of the `?full` page.
fn format_proc_entry(
    proc_snapshot: &ProcSnapshot,
    status_format: StatusFormat,
    now_epoch: i64,
) -> String {
    let escape_value = |raw_text: &str| -> Option<String> {
        if raw_text.is_empty() {
            return None;
        }
        Some(match status_format {
            StatusFormat::Html | StatusFormat::Xml => escape_html_text(raw_text),
            StatusFormat::Json => escape_json_text(raw_text),
            _ => raw_text.to_string(),
        })
    };
    let request_description = &proc_snapshot.request_description;
    let request_method =
        escape_value(&request_description.request_method).unwrap_or_else(|| "-".to_string());
    let request_uri =
        escape_value(&request_description.request_uri).unwrap_or_else(|| "-".to_string());
    let query_string = escape_value(&request_description.query_string);
    let (query_mark, query_text) = match &query_string {
        Some(query_text) => ("?", query_text.as_str()),
        None => ("", ""),
    };
    let auth_user = escape_value(&request_description.auth_user).unwrap_or_else(|| "-".to_string());
    let script_filename =
        escape_value(&request_description.script_filename).unwrap_or_else(|| "-".to_string());
    let start_text = match status_format {
        StatusFormat::Html | StatusFormat::Text => {
            format_local_time(proc_snapshot.start_epoch, "%d/%b/%Y:%H:%M:%S %z")
        }
        _ => proc_snapshot.start_epoch.to_string(),
    };
    let start_since = now_epoch.saturating_sub(proc_snapshot.start_epoch);
    let content_length = request_description.content_length;
    let pid_number = proc_snapshot.thread_number;
    let state_name = proc_snapshot.state_name;
    let request_count = proc_snapshot.request_count;
    let request_duration = proc_snapshot.request_duration;
    let cpu_percent = proc_snapshot.cpu_percent;
    let request_memory = proc_snapshot.request_memory;
    match status_format {
        StatusFormat::Html => format!(
            "<tr><td>{pid_number}</td><td>{state_name}</td><td>{start_text}</td><td>{start_since}</td><td>{request_count}</td><td>{request_duration}</td><td>{request_method}</td><td>{request_uri}{query_mark}{query_text}</td><td>{content_length}</td><td>{auth_user}</td><td>{script_filename}</td><td>{cpu_percent:.2}</td><td>{request_memory}</td></tr>\n"
        ),
        StatusFormat::Xml => format!(
            "<process><pid>{pid_number}</pid><state>{state_name}</state><start-time>{start_text}</start-time><start-since>{start_since}</start-since><requests>{request_count}</requests><request-duration>{request_duration}</request-duration><request-method>{request_method}</request-method><request-uri>{request_uri}{query_mark}{query_text}</request-uri><content-length>{content_length}</content-length><user>{auth_user}</user><script>{script_filename}</script><last-request-cpu>{cpu_percent:.2}</last-request-cpu><last-request-memory>{request_memory}</last-request-memory></process>\n"
        ),
        StatusFormat::Json => format!(
            "{{\"pid\":{pid_number},\"state\":\"{state_name}\",\"start time\":{start_text},\"start since\":{start_since},\"requests\":{request_count},\"request duration\":{request_duration},\"request method\":\"{request_method}\",\"request uri\":\"{request_uri}{query_mark}{query_text}\",\"content length\":{content_length},\"user\":\"{auth_user}\",\"script\":\"{script_filename}\",\"last request cpu\":{cpu_percent:.2},\"last request memory\":{request_memory}}}"
        ),
        _ => format!(
            "\n************************\n\
pid:                  {pid_number}\n\
state:                {state_name}\n\
start time:           {start_text}\n\
start since:          {start_since}\n\
requests:             {request_count}\n\
request duration:     {request_duration}\n\
request method:       {request_method}\n\
request URI:          {request_uri}{query_mark}{query_text}\n\
content length:       {content_length}\n\
user:                 {auth_user}\n\
script:               {script_filename}\n\
last request cpu:     {cpu_percent:.2}\n\
last request memory:  {request_memory}\n"
        ),
    }
}

/// `Content-type: text/plain;charset=UTF-8`: php's `sapi_header_op()`
/// adds `default_charset` to a `text/...` type and spells the name so.
fn format_text_type(mime_type: &str, charset: &str) -> String {
    if charset.is_empty() {
        format!("Content-Type: {mime_type}")
    } else {
        format!("Content-type: {mime_type};charset={charset}")
    }
}

/// The keys of `$_GET` for a query string (`?json&full`): each part's
/// name, decoded, without what follows a `[`.
pub fn collect_query_keys(query_string: &str) -> Vec<String> {
    query_string
        .split(['&', ';'])
        .filter(|query_part| !query_part.is_empty())
        .map(|query_part| {
            let key_part = query_part.split('=').next().unwrap_or_default();
            let decoded_bytes =
                crate::cgi_gateway::decode_raw_url(key_part.replace('+', " ").as_bytes());
            let key_text = String::from_utf8_lossy(&decoded_bytes).into_owned();
            match key_text.find('[') {
                Some(bracket_index) if bracket_index > 0 => key_text[..bracket_index].to_string(),
                _ => key_text,
            }
        })
        .collect()
}

/// php's `htmlspecialchars()` with `ENT_COMPAT | ENT_HTML_DOC_XML1`: `&`,
/// `<`, `>` and `"`.
pub fn escape_html_text(raw_text: &str) -> String {
    let mut escaped_text = String::with_capacity(raw_text.len());
    for raw_char in raw_text.chars() {
        match raw_char {
            '&' => escaped_text.push_str("&amp;"),
            '<' => escaped_text.push_str("&lt;"),
            '>' => escaped_text.push_str("&gt;"),
            '"' => escaped_text.push_str("&quot;"),
            _ => escaped_text.push(raw_char),
        }
    }
    escaped_text
}

/// php's `json_encode()` of a string, without its quotes: `/` escaped,
/// and characters past ASCII as `\uXXXX`.
pub fn escape_json_text(raw_text: &str) -> String {
    let mut escaped_text = String::with_capacity(raw_text.len());
    for raw_char in raw_text.chars() {
        match raw_char {
            '"' => escaped_text.push_str("\\\""),
            '\\' => escaped_text.push_str("\\\\"),
            '/' => escaped_text.push_str("\\/"),
            '\u{8}' => escaped_text.push_str("\\b"),
            '\u{c}' => escaped_text.push_str("\\f"),
            '\n' => escaped_text.push_str("\\n"),
            '\r' => escaped_text.push_str("\\r"),
            '\t' => escaped_text.push_str("\\t"),
            control_char if (control_char as u32) < 0x20 => {
                escaped_text.push_str(&format!("\\u{:04x}", control_char as u32));
            }
            ascii_char if ascii_char.is_ascii() => escaped_text.push(ascii_char),
            other_char => {
                let mut unit_buffer = [0u16; 2];
                for code_unit in other_char.encode_utf16(&mut unit_buffer) {
                    escaped_text.push_str(&format!("\\u{code_unit:04x}"));
                }
            }
        }
    }
    escaped_text
}

/// C's `strftime()` of a time, in local time.
pub fn format_local_time(epoch_seconds: i64, time_format: &str) -> String {
    let Ok(format_cstring) = std::ffi::CString::new(time_format) else {
        return String::new();
    };
    let time_value = epoch_seconds as libc::time_t;
    // SAFETY: localtime_r() fills the zeroed struct; strftime() writes at
    // most the buffer's size and returns the length written.
    unsafe {
        let mut local_time: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&time_value, &mut local_time).is_null() {
            return String::new();
        }
        let mut time_buffer = [0u8; 129];
        let written_size = libc::strftime(
            time_buffer.as_mut_ptr().cast::<libc::c_char>(),
            time_buffer.len() - 1,
            format_cstring.as_ptr(),
            &local_time,
        );
        String::from_utf8_lossy(&time_buffer[..written_size]).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_scoreboard::RequestDescription;

    fn make_snapshot() -> BoardSnapshot {
        BoardSnapshot {
            pool_name: "www".to_string(),
            process_manager: "static",
            start_epoch: 1_796_474_662,
            now_epoch: 1_796_474_666,
            accepted_count: 2,
            listen_queue: 0,
            listen_queue_max: 0,
            listen_queue_len: 4096,
            idle_count: 1,
            active_count: 1,
            active_max: 1,
            max_children_reached: 0,
            slow_count: 0,
            memory_peak: 2_097_152,
            proc_items: vec![ProcSnapshot {
                thread_number: 1_765_511,
                state_name: "Idle",
                start_epoch: 1_796_474_662,
                request_count: 1,
                request_duration: 438,
                request_description: RequestDescription {
                    request_method: "GET".to_string(),
                    request_uri: "/status".to_string(),
                    ..RequestDescription::default()
                },
                cpu_percent: 0.0,
                request_memory: 2_097_152,
            }],
        }
    }

    /// The JSON page as the host's php-fpm 8.5.13 printed it.
    #[test]
    fn check_json_page_matches_php_fpm() {
        assert_eq!(
            format_status_body(&make_snapshot(), StatusFormat::Json, true),
            "{\"pool\":\"www\",\"process manager\":\"static\",\"start time\":1796474662,\"start since\":4,\"accepted conn\":2,\"listen queue\":0,\"max listen queue\":0,\"listen queue len\":4096,\"idle processes\":1,\"active processes\":1,\"total processes\":2,\"max active processes\":1,\"max children reached\":0,\"slow requests\":0,\"memory peak\":2097152, \"processes\":[{\"pid\":1765511,\"state\":\"Idle\",\"start time\":1796474662,\"start since\":4,\"requests\":1,\"request duration\":438,\"request method\":\"GET\",\"request uri\":\"\\/status\",\"content length\":0,\"user\":\"-\",\"script\":\"-\",\"last request cpu\":0.00,\"last request memory\":2097152}]}"
        );
    }

    #[test]
    fn check_query_keys_and_escaping() {
        assert_eq!(
            collect_query_keys("json&full=1&a%5Bb%5D=2&x[]=3"),
            vec!["json", "full", "a", "x"]
        );
        assert_eq!(
            escape_html_text("<a href=\"x\">&'"),
            "&lt;a href=&quot;x&quot;&gt;&amp;'"
        );
        assert_eq!(escape_json_text("/a\"é\n"), "\\/a\\\"\\u00e9\\n");
    }

    #[test]
    fn check_ping_and_head_answers() {
        let status_setting = StatusSetting {
            status_path: Some("/status".to_string()),
            ping_path: Some("/ping".to_string()),
            ping_response: "pong".to_string(),
        };
        let ping_answer = status_setting
            .answer_status_request("/ping", "", false, "UTF-8", &make_snapshot)
            .unwrap();
        assert_eq!(ping_answer.body_text, "pong");
        assert_eq!(
            ping_answer.header_items[0],
            "Content-type: text/plain;charset=UTF-8"
        );
        let head_answer = status_setting
            .answer_status_request("/status", "json", true, "UTF-8", &make_snapshot)
            .unwrap();
        assert_eq!(head_answer.body_text, "");
        assert_eq!(head_answer.header_items.len(), 2);
        assert!(
            status_setting
                .answer_status_request("/other", "", false, "UTF-8", &make_snapshot)
                .is_none()
        );
    }
}
