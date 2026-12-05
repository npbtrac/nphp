//! Access logs: php-fpm's (`access.log`, `access.format`, `fpm_log.c`)
//! for `nphp fpm`, and the common and combined formats of Apache and
//! nginx for `nphp serve` (`--access-log`). The files can be opened
//! again (`SIGUSR1`, after a log rotation moved them).

use std::io::Write;
use std::sync::Mutex;
use std::time::Duration;

use crate::status_page::format_local_time;

/// php-fpm's default `access.format`.
pub const DEFAULT_ACCESS_FORMAT: &str = "%R - %u %t \"%m %r\" %s";

/// A log file, appended to, that can be opened again.
pub struct LogFile {
    log_path: String,
    open_file: Mutex<Option<std::fs::File>>,
}

impl LogFile {
    /// Opens (creates) the file for appending, as php-fpm opens its logs
    /// (`O_WRONLY | O_APPEND | O_CREAT`, mode 0600).
    pub fn open_log(log_path: &str) -> std::io::Result<LogFile> {
        let log_file = open_append_file(log_path)?;
        Ok(LogFile {
            log_path: log_path.to_string(),
            open_file: Mutex::new(Some(log_file)),
        })
    }

    pub fn get_path(&self) -> &str {
        &self.log_path
    }

    /// Opens the file again (it was moved away by a log rotation).
    pub fn reopen_log(&self) -> std::io::Result<()> {
        let log_file = open_append_file(&self.log_path)?;
        *self
            .open_file
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner()) = Some(log_file);
        Ok(())
    }

    /// Writes a line (the newline is added) in one write.
    pub fn write_line(&self, line_text: &str) {
        let mut line_bytes = Vec::with_capacity(line_text.len() + 1);
        line_bytes.extend_from_slice(line_text.as_bytes());
        line_bytes.push(b'\n');
        self.write_bytes(&line_bytes);
    }

    pub fn write_bytes(&self, written_bytes: &[u8]) {
        if let Some(log_file) = self
            .open_file
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
            .as_mut()
        {
            let _ = log_file.write_all(written_bytes);
        }
    }
}

fn open_append_file(log_path: &str) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(log_path)
}

/// What php-fpm's access log knows of a request (its scoreboard slot,
/// the request's parameters and the response's headers).
pub struct AccessRecord<'record> {
    /// `%R`: the FastCGI client's address (none for a Unix socket).
    pub client_address: Option<&'record str>,
    pub auth_user: &'record str,
    pub request_method: &'record str,
    pub request_uri: &'record str,
    pub query_string: &'record str,
    pub script_filename: &'record str,
    pub status_code: i64,
    pub content_length: u64,
    /// When the request was accepted, and now.
    pub accepted_epoch: i64,
    pub now_epoch: i64,
    pub request_duration: Duration,
    pub request_memory: usize,
    pub cpu_percent: f64,
    pub pool_name: &'record str,
    /// `%{NAME}e`: a request parameter.
    pub find_parameter: &'record dyn Fn(&str) -> Option<String>,
    /// `%{Name}o`: the response's headers, `Name: value`.
    pub header_items: &'record [Vec<u8>],
}

/// Checks a format (php-fpm's `fpm_log_write()` in test mode), with
/// php-fpm's warning for what is wrong.
pub fn check_access_format(access_format: &str) -> Result<(), String> {
    format_access_line(access_format, None).map(|_| ())
}

/// A line of php-fpm's access log for `access_record`, as
/// `fpm_log_write()` formats it (without the newline). With no record,
/// only checks the format.
pub fn format_access_line(
    access_format: &str,
    access_record: Option<&AccessRecord>,
) -> Result<String, String> {
    let format_bytes = access_format.as_bytes();
    let mut line_text = String::new();
    let mut byte_index = 0;
    while byte_index < format_bytes.len() {
        let format_byte = format_bytes[byte_index];
        if format_byte != b'%' {
            // Keep multi-byte characters whole.
            let char_end = (byte_index + 1..=format_bytes.len())
                .find(|char_end| access_format.is_char_boundary(*char_end))
                .unwrap_or(format_bytes.len());
            if access_record.is_some() {
                line_text.push_str(&access_format[byte_index..char_end]);
            }
            byte_index = char_end;
            continue;
        }
        byte_index += 1;
        // `%{modifier}x`.
        let mut modifier_text = String::new();
        if format_bytes.get(byte_index) == Some(&b'{') {
            let modifier_start = byte_index + 1;
            let Some(close_offset) = access_format[modifier_start..].find('}') else {
                return Err("missing closing embrace in the access.format".to_string());
            };
            modifier_text = access_format[modifier_start..modifier_start + close_offset]
                .chars()
                .take(128)
                .collect();
            byte_index = modifier_start + close_offset + 1;
            if byte_index >= format_bytes.len() {
                return Err("missing closing embrace in the access.format".to_string());
            }
        }
        let Some(&token_byte) = format_bytes.get(byte_index) else {
            break;
        };
        byte_index += 1;
        let token_char = token_byte as char;
        let has_modifier = !modifier_text.is_empty();
        let lower_modifier = modifier_text.to_ascii_lowercase();
        let token_text: Option<String> = match token_char {
            '%' => Some("%".to_string()),
            'C' => {
                if has_modifier && !matches!(lower_modifier.as_str(), "total" | "user" | "system") {
                    return Err(format!(
                        "only 'total', 'user' or 'system' are allowed as a modifier for %{token_char} ('{modifier_text}')"
                    ));
                }
                access_record.map(|access_record| format!("{:.2}", access_record.cpu_percent))
            }
            'd' => match lower_modifier.as_str() {
                "" | "seconds" => access_record.map(|access_record| {
                    format!("{:.3}", access_record.request_duration.as_secs_f64())
                }),
                "milliseconds" | "milli" | "miliseconds" | "mili" => {
                    access_record.map(|access_record| {
                        format!(
                            "{:.3}",
                            access_record.request_duration.as_secs_f64() * 1000.0
                        )
                    })
                }
                "microseconds" | "micro" => access_record
                    .map(|access_record| access_record.request_duration.as_micros().to_string()),
                _ => {
                    return Err(format!(
                        "only 'seconds', 'milli', 'milliseconds', 'micro' or 'microseconds' are allowed as a modifier for %{token_char} ('{modifier_text}')"
                    ));
                }
            },
            'e' => {
                if !has_modifier {
                    return Err(format!(
                        "the name of the environment variable must be set between embraces for %{token_char}"
                    ));
                }
                access_record.map(|access_record| {
                    (access_record.find_parameter)(&modifier_text)
                        .unwrap_or_else(|| "-".to_string())
                })
            }
            'f' => access_record.map(|access_record| or_dash(access_record.script_filename)),
            'l' => access_record.map(|access_record| access_record.content_length.to_string()),
            'm' => access_record.map(|access_record| or_dash(access_record.request_method)),
            'M' => {
                let divisor = match lower_modifier.as_str() {
                    "" | "bytes" => 1,
                    "kilobytes" | "kilo" => 1024,
                    "megabytes" | "mega" => 1024 * 1024,
                    _ => {
                        return Err(format!(
                            "only 'bytes', 'kilo', 'kilobytes', 'mega' or 'megabytes' are allowed as a modifier for %{token_char} ('{modifier_text}')"
                        ));
                    }
                };
                access_record
                    .map(|access_record| (access_record.request_memory / divisor).to_string())
            }
            'n' => access_record.map(|access_record| or_dash(access_record.pool_name)),
            'o' => {
                if !has_modifier {
                    return Err(format!(
                        "the name of the header must be set between embraces for %{token_char}"
                    ));
                }
                access_record.map(|access_record| {
                    find_header_output(access_record.header_items, &modifier_text)
                })
            }
            'p' => access_record.map(|_| std::process::id().to_string()),
            'P' => access_record.map(|_| {
                // SAFETY: getppid() has no preconditions.
                unsafe { libc::getppid() }.to_string()
            }),
            'q' => access_record.map(|access_record| access_record.query_string.to_string()),
            'Q' => access_record.map(|access_record| {
                if access_record.query_string.is_empty() {
                    String::new()
                } else {
                    "?".to_string()
                }
            }),
            'r' => access_record.map(|access_record| access_record.request_uri.to_string()),
            'R' => access_record
                .map(|access_record| access_record.client_address.unwrap_or("-").to_string()),
            's' => access_record.map(|access_record| access_record.status_code.to_string()),
            't' | 'T' => access_record.map(|access_record| {
                let epoch_seconds = if token_char == 't' {
                    access_record.accepted_epoch
                } else {
                    access_record.now_epoch
                };
                format_local_time(
                    epoch_seconds,
                    if has_modifier {
                        &modifier_text
                    } else {
                        "%d/%b/%Y:%H:%M:%S %z"
                    },
                )
            }),
            'u' => access_record.map(|access_record| access_record.auth_user.to_string()),
            _ => {
                return Err(format!(
                    "Invalid token in the access.format (%{token_char})"
                ));
            }
        };
        if has_modifier && !matches!(token_char, 'C' | 'd' | 'e' | 'M' | 'o' | 't' | 'T') {
            return Err(format!("embrace is not allowed for modifier %{token_char}"));
        }
        if let Some(token_text) = token_text {
            line_text.push_str(&token_text);
        }
    }
    Ok(line_text)
}

fn or_dash(value_text: &str) -> String {
    if value_text.is_empty() {
        "-".to_string()
    } else {
        value_text.to_string()
    }
}

/// `%{Name}o`: the first header `Name: value` with a value (php-fpm
/// compares the name as it was written, case and all), else `-`.
fn find_header_output(header_items: &[Vec<u8>], header_name: &str) -> String {
    let name_bytes = header_name.as_bytes();
    for header_line in header_items {
        if header_line.len() <= name_bytes.len() + 2
            || !header_line.starts_with(name_bytes)
            || header_line[name_bytes.len()] != b':'
            || header_line[name_bytes.len() + 1] != b' '
        {
            continue;
        }
        let value_text = String::from_utf8_lossy(&header_line[name_bytes.len() + 2..]);
        return or_dash(&value_text);
    }
    "-".to_string()
}

/// The two formats of `nphp serve`'s access log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpLogFormat {
    /// `%h %l %u %t "%r" %>s %b`.
    Common,
    /// The common format and `"%{Referer}i" "%{User-Agent}i"`.
    Combined,
}

/// What an HTTP server's access log knows of a request.
pub struct HttpAccessRecord<'record> {
    pub client_address: &'record str,
    pub auth_user: &'record str,
    pub request_line: &'record str,
    pub status_code: i64,
    /// The bytes of the body sent.
    pub body_size: u64,
    pub referer: Option<&'record [u8]>,
    pub user_agent: Option<&'record [u8]>,
}

/// `127.0.0.1 - - [05/Dec/2026:15:19:15 +0700] "GET / HTTP/1.1" 200 512
/// "-" "curl/8.5.0"`.
pub fn format_http_access_line(
    log_format: HttpLogFormat,
    http_record: &HttpAccessRecord,
) -> String {
    let quote_value = |raw_bytes: &[u8]| -> String {
        let mut quoted_text = String::with_capacity(raw_bytes.len());
        for raw_byte in raw_bytes {
            match raw_byte {
                b'"' => quoted_text.push_str("\\\""),
                b'\\' => quoted_text.push_str("\\\\"),
                0x20..=0x7e => quoted_text.push(*raw_byte as char),
                other_byte => quoted_text.push_str(&format!("\\x{other_byte:02X}")),
            }
        }
        quoted_text
    };
    let mut line_text = format!(
        "{} - {} [{}] \"{}\" {} {}",
        http_record.client_address,
        if http_record.auth_user.is_empty() {
            "-"
        } else {
            http_record.auth_user
        },
        format_local_time(
            crate::server_scoreboard::read_epoch_seconds(),
            "%d/%b/%Y:%H:%M:%S %z"
        ),
        quote_value(http_record.request_line.as_bytes()),
        http_record.status_code,
        if http_record.body_size == 0 {
            "-".to_string()
        } else {
            http_record.body_size.to_string()
        },
    );
    if log_format == HttpLogFormat::Combined {
        line_text.push_str(&format!(
            " \"{}\" \"{}\"",
            http_record
                .referer
                .map_or_else(|| "-".to_string(), quote_value),
            http_record
                .user_agent
                .map_or_else(|| "-".to_string(), quote_value),
        ));
    }
    line_text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_access_format_errors() {
        assert!(check_access_format(DEFAULT_ACCESS_FORMAT).is_ok());
        assert_eq!(
            check_access_format("%x").unwrap_err(),
            "Invalid token in the access.format (%x)"
        );
        assert_eq!(
            check_access_format("%{abc}d").unwrap_err(),
            "only 'seconds', 'milli', 'milliseconds', 'micro' or 'microseconds' are allowed as a modifier for %d ('abc')"
        );
        assert_eq!(
            check_access_format("%e").unwrap_err(),
            "the name of the environment variable must be set between embraces for %e"
        );
        assert_eq!(
            check_access_format("%{x}s").unwrap_err(),
            "embrace is not allowed for modifier %s"
        );
        assert_eq!(
            check_access_format("%{abc").unwrap_err(),
            "missing closing embrace in the access.format"
        );
    }

    #[test]
    fn check_access_line_is_php_fpm_s() {
        let header_items = vec![b"X-Test: hello".to_vec()];
        let find_parameter = |parameter_name: &str| {
            (parameter_name == "HTTP_USER_AGENT").then(|| "probe/1.0".to_string())
        };
        let access_record = AccessRecord {
            client_address: Some("127.0.0.1"),
            auth_user: "",
            request_method: "GET",
            request_uri: "/st.php",
            query_string: "a=1",
            script_filename: "/srv/st.php",
            status_code: 200,
            content_length: 0,
            accepted_epoch: 0,
            now_epoch: 0,
            request_duration: Duration::from_micros(1_500_471),
            request_memory: 2_097_152,
            cpu_percent: 0.0,
            pool_name: "www",
            find_parameter: &find_parameter,
            header_items: &header_items,
        };
        assert_eq!(
            format_access_line(
                "%R - %u \"%m %r%Q%q\" %s %f %{mili}d %{kilo}M %C%% %{HTTP_USER_AGENT}e %{X-Test}o %{X-None}o %l %n",
                Some(&access_record)
            )
            .unwrap(),
            "127.0.0.1 -  \"GET /st.php?a=1\" 200 /srv/st.php 1500.471 2048 0.00% probe/1.0 hello - 0 www"
        );
    }

    #[test]
    fn check_combined_line() {
        let line_text = format_http_access_line(
            HttpLogFormat::Combined,
            &HttpAccessRecord {
                client_address: "127.0.0.1",
                auth_user: "",
                request_line: "GET /a\"b HTTP/1.1",
                status_code: 200,
                body_size: 0,
                referer: None,
                user_agent: Some(b"curl/8"),
            },
        );
        assert!(line_text.starts_with("127.0.0.1 - - ["));
        assert!(line_text.ends_with("] \"GET /a\\\"b HTTP/1.1\" 200 - \"-\" \"curl/8\""));
    }
}
