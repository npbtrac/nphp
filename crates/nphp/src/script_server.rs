//! Interpreter mode's web server, `nphp serve <folder> --http|--fastcgi
//! [host:]port` (epic 12, story 7). [`WORKER_COUNT`] threads take turns
//! accepting connections, so that many requests are answered at the same
//! time and a flood of connections waits instead of starting a thread
//! each. Every request reads the script again, so a change to a file
//! shows on the next request.

use std::io::{Read, Write};
use std::net::{SocketAddrV4, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::random_source::RandomSource;
use crate::request_protocol::*;
use crate::script_interpreter::{RunStop, run_script_program};
use crate::script_reader::read_script_program;

/// The stack of each worker thread: enough for the deepest nesting the
/// reader lets through, as for `nphp <file.php>`.
const WORKER_STACK_SIZE: usize = 256 * 1024 * 1024;

/// Serves the scripts of `folder_path` until the process is stopped; gives
/// an error only when it can't start.
pub fn serve_folder(
    folder_path: &Path,
    listen_address: SocketAddrV4,
    serve_protocol: ServeProtocol,
) -> std::io::Result<()> {
    let tcp_listener = TcpListener::bind(listen_address)?;
    eprintln!(
        "nphp: serving {} on {} ({})",
        folder_path.display(),
        tcp_listener.local_addr()?,
        match serve_protocol {
            ServeProtocol::PlainHttp => "HTTP",
            ServeProtocol::FastCgi => "FastCGI",
        }
    );
    let mut worker_handles = Vec::with_capacity(WORKER_COUNT);
    for _ in 0..WORKER_COUNT {
        let worker_listener = tcp_listener.try_clone()?;
        let worker_folder = folder_path.to_path_buf();
        worker_handles.push(
            std::thread::Builder::new()
                .stack_size(WORKER_STACK_SIZE)
                .spawn(move || run_worker(&worker_listener, &worker_folder, serve_protocol))?,
        );
    }
    for worker_handle in worker_handles {
        let _ = worker_handle.join();
    }
    Ok(())
}

fn run_worker(tcp_listener: &TcpListener, folder_path: &Path, serve_protocol: ServeProtocol) {
    loop {
        let Ok((tcp_stream, _)) = tcp_listener.accept() else {
            // Too many open files, a connection reset before it was taken:
            // wait a little and go on.
            std::thread::sleep(Duration::from_millis(10));
            continue;
        };
        let timeout_duration = Some(Duration::from_secs(READ_TIMEOUT_SECONDS));
        if tcp_stream.set_read_timeout(timeout_duration).is_err()
            || tcp_stream.set_write_timeout(timeout_duration).is_err()
        {
            continue;
        }
        // A failed connection (a client that went away, a timeout) only
        // ends that connection.
        let _ = match serve_protocol {
            ServeProtocol::PlainHttp => answer_http_connection(tcp_stream, folder_path),
            ServeProtocol::FastCgi => answer_fastcgi_connection(tcp_stream, folder_path),
        };
    }
}

/// What running a request's script gave.
enum ScriptAnswer {
    Output(Vec<u8>),
    NotFound,
    Failure,
}

/// Runs the script `request_path` names in `folder_path`; a script error
/// is written to stderr, as in `nphp <file.php>`.
fn run_request_script(folder_path: &Path, request_path: &[u8]) -> ScriptAnswer {
    let Some(script_name) = find_script_name(request_path) else {
        return ScriptAnswer::NotFound;
    };
    let script_path: PathBuf = folder_path.join(&script_name);
    if !script_path.is_file() {
        return ScriptAnswer::NotFound;
    }
    let file_name = script_path.to_string_lossy().into_owned();
    let script_program = match read_script_program(&script_path, &file_name) {
        Ok(script_program) => script_program,
        Err(script_error) => {
            eprintln!("{script_error}");
            return ScriptAnswer::Failure;
        }
    };
    let mut output_bytes = Vec::new();
    let mut random_source = RandomSource::create_seeded();
    match run_script_program(&script_program, &mut random_source, &mut output_bytes) {
        Ok(()) => ScriptAnswer::Output(output_bytes),
        Err(RunStop::ScriptFailure(script_error)) => {
            eprintln!("{script_error}");
            ScriptAnswer::Failure
        }
        Err(RunStop::OutputFailure(_)) => ScriptAnswer::Failure,
    }
}

/// One HTTP request, then the connection is closed.
fn answer_http_connection(mut tcp_stream: TcpStream, folder_path: &Path) -> std::io::Result<()> {
    let Some(head_bytes) = read_http_head(&mut tcp_stream)? else {
        return tcp_stream.write_all(HTTP_BAD_REQUEST_TEXT.as_bytes());
    };
    let response_bytes = match parse_request_line(&head_bytes) {
        HttpAsk::BadRequest => HTTP_BAD_REQUEST_TEXT.as_bytes().to_vec(),
        HttpAsk::OtherMethod => HTTP_NOT_ALLOWED_TEXT.as_bytes().to_vec(),
        HttpAsk::GetPath(request_path) => match run_request_script(folder_path, &request_path) {
            ScriptAnswer::Output(output_bytes) => [HTTP_OK_HEAD.as_bytes(), &output_bytes].concat(),
            ScriptAnswer::NotFound => HTTP_NOT_FOUND_TEXT.as_bytes().to_vec(),
            ScriptAnswer::Failure => HTTP_FAILURE_TEXT.as_bytes().to_vec(),
        },
    };
    tcp_stream.write_all(&response_bytes)?;
    tcp_stream.flush()
}

/// The head of an HTTP request, up to its blank line; `None` when it is
/// longer than [`MAX_HEAD_SIZE`] or the connection ends first.
fn read_http_head(tcp_stream: &mut TcpStream) -> std::io::Result<Option<Vec<u8>>> {
    let mut head_bytes = Vec::with_capacity(1024);
    let mut read_buffer = [0u8; 1024];
    loop {
        let read_count = tcp_stream.read(&mut read_buffer)?;
        if read_count == 0 {
            return Ok(None);
        }
        head_bytes.extend_from_slice(&read_buffer[..read_count]);
        if let Some(blank_offset) = head_bytes
            .windows(4)
            .position(|byte_quad| byte_quad == b"\r\n\r\n")
        {
            head_bytes.truncate(blank_offset + 2);
            return Ok(Some(head_bytes));
        }
        if head_bytes.len() > MAX_HEAD_SIZE {
            return Ok(None);
        }
    }
}

/// FastCGI requests, one after another, until the web server closes the
/// connection or, without FCGI_KEEP_CONN, after the first answer.
fn answer_fastcgi_connection(mut tcp_stream: TcpStream, folder_path: &Path) -> std::io::Result<()> {
    loop {
        let Some((request_id, keep_connection, params_bytes)) =
            read_fastcgi_request(&mut tcp_stream)?
        else {
            return Ok(());
        };
        let script_name = find_fastcgi_param(&params_bytes, b"SCRIPT_NAME").unwrap_or_default();
        let request_method =
            find_fastcgi_param(&params_bytes, b"REQUEST_METHOD").unwrap_or_default();
        let response_bytes = if request_method != b"GET" {
            CGI_NOT_ALLOWED_TEXT.as_bytes().to_vec()
        } else {
            match run_request_script(folder_path, &script_name) {
                ScriptAnswer::Output(output_bytes) => {
                    [CGI_OK_HEAD.as_bytes(), &output_bytes].concat()
                }
                ScriptAnswer::NotFound => CGI_NOT_FOUND_TEXT.as_bytes().to_vec(),
                ScriptAnswer::Failure => CGI_FAILURE_TEXT.as_bytes().to_vec(),
            }
        };
        let mut record_bytes = Vec::with_capacity(response_bytes.len() + 64);
        for chunk_bytes in response_bytes.chunks(32768) {
            record_bytes.extend(create_fastcgi_record(FCGI_STDOUT, request_id, chunk_bytes));
        }
        record_bytes.extend(create_fastcgi_record(FCGI_STDOUT, request_id, b""));
        record_bytes.extend(create_fastcgi_record(FCGI_END_REQUEST, request_id, &[0; 8]));
        tcp_stream.write_all(&record_bytes)?;
        tcp_stream.flush()?;
        if !keep_connection {
            return Ok(());
        }
    }
}

/// Reads one FastCGI request: BEGIN_REQUEST, its PARAMS up to the empty
/// one, and its STDIN up to the empty one (which nphp doesn't use). Gives
/// the request's id, whether to keep the connection, and its parameters;
/// `None` when the connection ends or the request is not one nphp takes.
fn read_fastcgi_request(
    tcp_stream: &mut TcpStream,
) -> std::io::Result<Option<(u16, bool, Vec<u8>)>> {
    let mut request_begin: Option<(u16, bool)> = None;
    let mut params_bytes = Vec::new();
    let mut is_params_done = false;
    loop {
        let mut header_bytes = [0u8; 8];
        if let Err(io_error) = tcp_stream.read_exact(&mut header_bytes) {
            return if io_error.kind() == std::io::ErrorKind::UnexpectedEof {
                Ok(None)
            } else {
                Err(io_error)
            };
        }
        let record_type = header_bytes[1];
        let request_id = u16::from_be_bytes([header_bytes[2], header_bytes[3]]);
        let content_length = usize::from(u16::from_be_bytes([header_bytes[4], header_bytes[5]]));
        let padding_length = usize::from(header_bytes[6]);
        if header_bytes[0] != 1 {
            return Ok(None);
        }
        let mut content_bytes = vec![0u8; content_length + padding_length];
        tcp_stream.read_exact(&mut content_bytes)?;
        content_bytes.truncate(content_length);
        match (record_type, request_begin) {
            (FCGI_BEGIN_REQUEST, None) if content_length >= 3 => {
                let request_role = u16::from_be_bytes([content_bytes[0], content_bytes[1]]);
                if request_role != FCGI_RESPONDER {
                    return Ok(None);
                }
                request_begin = Some((request_id, content_bytes[2] & FCGI_KEEP_CONN != 0));
            }
            (FCGI_PARAMS, Some((begin_id, _))) if request_id == begin_id && !is_params_done => {
                if content_bytes.is_empty() {
                    is_params_done = true;
                } else if params_bytes.len() + content_bytes.len() > MAX_PARAMS_SIZE {
                    return Ok(None);
                } else {
                    params_bytes.extend_from_slice(&content_bytes);
                }
            }
            // The empty STDIN ends the request; its body, if any, is not
            // read by the two scripts.
            (FCGI_STDIN, Some((begin_id, keep_connection)))
                if request_id == begin_id && content_bytes.is_empty() =>
            {
                return Ok(Some((begin_id, keep_connection, params_bytes)));
            }
            // Management records and records of other requests are not
            // nphp's: they are skipped.
            _ => {}
        }
    }
}
