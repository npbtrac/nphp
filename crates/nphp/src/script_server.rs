//! Interpreter mode's web server, `nphp serve <folder> --http|--fastcgi
//! [host:]port` (epic 12, story 7). Every request reads the script again,
//! so a change to a file shows on the next request.
//!
//! Each connection gets a thread with a small stack, which reads its
//! requests and writes their answers, up to [`MAX_OPEN_CONNECTIONS`]
//! connections; a request must arrive whole within
//! [`READ_TIMEOUT_SECONDS`]. The scripts run on [`WORKER_COUNT`] worker
//! threads with large stacks. So a slow or silent client holds only its
//! own connection's thread, never a worker.

use std::io::{Read, Write};
use std::net::{SocketAddrV4, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::random_source::RandomSource;
use crate::request_protocol::*;
use crate::script_allocator::with_thread_blocks;
use crate::script_interpreter::{RunStop, run_script_program};
use crate::script_reader::{FileReading, read_script_program};
use crate::small_blocks::is_small_size;

/// The stack of each worker thread: enough for the deepest nesting the
/// reader lets through and error handlers nested to their limit, as for
/// `nphp <file.php>` (more in a debug build, whose frames are larger).
const WORKER_STACK_SIZE: usize = if cfg!(debug_assertions) {
    1024 * 1024 * 1024
} else {
    256 * 1024 * 1024
};
/// The stack of a connection's thread, which only reads and writes.
const CONNECTION_STACK_SIZE: usize = 256 * 1024;

/// A request for a worker: the script's path in the request, and where
/// the answer goes.
struct ScriptJob {
    request_path: Vec<u8>,
    answer_sender: Sender<ScriptAnswer>,
}

/// Counts a connection as open while it lives.
struct OpenConnection {
    open_count: Arc<AtomicUsize>,
}

impl Drop for OpenConnection {
    fn drop(&mut self) {
        self.open_count.fetch_sub(1, Ordering::SeqCst);
    }
}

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
    let (job_sender, job_receiver) = channel::<ScriptJob>();
    let job_receiver = Arc::new(Mutex::new(job_receiver));
    for _ in 0..WORKER_COUNT {
        let worker_receiver = Arc::clone(&job_receiver);
        let worker_folder = folder_path.to_path_buf();
        std::thread::Builder::new()
            .stack_size(WORKER_STACK_SIZE)
            .spawn(move || {
                crate::extension_place::note_script_stack(WORKER_STACK_SIZE);
                run_worker(&worker_receiver, &worker_folder)
            })?;
    }
    let open_count = Arc::new(AtomicUsize::new(0));
    loop {
        let Ok((tcp_stream, _)) = tcp_listener.accept() else {
            // Too many open files, a connection reset before it was taken:
            // wait a little and go on.
            std::thread::sleep(Duration::from_millis(10));
            continue;
        };
        if open_count.fetch_add(1, Ordering::SeqCst) >= MAX_OPEN_CONNECTIONS {
            open_count.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let open_connection = OpenConnection {
            open_count: Arc::clone(&open_count),
        };
        let connection_sender = job_sender.clone();
        // A thread that can't start drops its connection (and its count).
        let _ = std::thread::Builder::new()
            .stack_size(CONNECTION_STACK_SIZE)
            .spawn(move || {
                let _open_connection = open_connection;
                answer_connection(tcp_stream, serve_protocol, &connection_sender);
            });
    }
}

/// A worker: runs the scripts of requests, one after another.
fn run_worker(job_receiver: &Mutex<Receiver<ScriptJob>>, folder_path: &Path) {
    loop {
        let Ok(script_job) = job_receiver
            .lock()
            .map_err(|_| ())
            .and_then(|locked_receiver| locked_receiver.recv().map_err(|_| ()))
        else {
            return;
        };
        // Everything the script makes goes back to the worker's own lists
        // of memory; the request and the answer are the connection's too,
        // so they are never of those lists.
        let mut script_answer =
            with_thread_blocks(|| run_request_script(folder_path, &script_job.request_path));
        if let ScriptAnswer::Output(output_bytes) = &mut script_answer
            && is_small_size(output_bytes.capacity(), align_of::<u8>())
        {
            let sent_bytes = output_bytes.clone();
            let own_bytes = std::mem::replace(output_bytes, sent_bytes);
            with_thread_blocks(|| drop(own_bytes));
        }
        let _ = script_job.answer_sender.send(script_answer);
    }
}

/// Answers one connection; a failed connection (a client that went away,
/// a timeout) only ends that connection.
fn answer_connection(
    tcp_stream: TcpStream,
    serve_protocol: ServeProtocol,
    job_sender: &Sender<ScriptJob>,
) {
    let timeout_duration = Some(Duration::from_secs(READ_TIMEOUT_SECONDS));
    if tcp_stream.set_write_timeout(timeout_duration).is_err() {
        return;
    }
    let _ = match serve_protocol {
        ServeProtocol::PlainHttp => answer_http_connection(tcp_stream, job_sender),
        ServeProtocol::FastCgi => answer_fastcgi_connection(tcp_stream, job_sender),
    };
}

/// Has a worker run the script of `request_path`.
fn ask_worker(job_sender: &Sender<ScriptJob>, request_path: Vec<u8>) -> ScriptAnswer {
    let (answer_sender, answer_receiver) = channel();
    let script_job = ScriptJob {
        request_path,
        answer_sender,
    };
    if job_sender.send(script_job).is_err() {
        return ScriptAnswer::Failure;
    }
    answer_receiver.recv().unwrap_or(ScriptAnswer::Failure)
}

/// Reads into `read_buffer` before `read_deadline`: a client must send a
/// whole request within [`READ_TIMEOUT_SECONDS`], however it spreads it.
fn read_before(
    tcp_stream: &mut TcpStream,
    read_buffer: &mut [u8],
    read_deadline: Instant,
) -> std::io::Result<usize> {
    let time_left = read_deadline.saturating_duration_since(Instant::now());
    if time_left.is_zero() {
        return Err(std::io::ErrorKind::TimedOut.into());
    }
    tcp_stream.set_read_timeout(Some(time_left))?;
    tcp_stream.read(read_buffer)
}

/// [`read_before`] until `read_buffer` is full; `UnexpectedEof` when the
/// connection ends first.
fn read_exact_before(
    tcp_stream: &mut TcpStream,
    mut read_buffer: &mut [u8],
    read_deadline: Instant,
) -> std::io::Result<()> {
    while !read_buffer.is_empty() {
        match read_before(tcp_stream, read_buffer, read_deadline) {
            Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            Ok(read_count) => read_buffer = &mut read_buffer[read_count..],
            Err(io_error) if io_error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(io_error) => return Err(io_error),
        }
    }
    Ok(())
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
    let script_program =
        match read_script_program(&script_path, &file_name, FileReading::CheckedAtIncludes) {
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
        // As php-fpm: PHP's error is part of the page, with status 200.
        Err(RunStop::ScriptExited(_)) => ScriptAnswer::Output(output_bytes),
        Err(RunStop::OutputFailure(_) | RunStop::PhpFatal(_)) => ScriptAnswer::Failure,
    }
}

/// One HTTP request, then the connection is closed.
fn answer_http_connection(
    mut tcp_stream: TcpStream,
    job_sender: &Sender<ScriptJob>,
) -> std::io::Result<()> {
    let Some(head_bytes) = read_http_head(&mut tcp_stream)? else {
        return tcp_stream.write_all(HTTP_BAD_REQUEST_TEXT.as_bytes());
    };
    let response_bytes = match parse_request_line(&head_bytes) {
        HttpAsk::BadRequest => HTTP_BAD_REQUEST_TEXT.as_bytes().to_vec(),
        HttpAsk::OtherMethod => HTTP_NOT_ALLOWED_TEXT.as_bytes().to_vec(),
        HttpAsk::GetPath(request_path) => match ask_worker(job_sender, request_path) {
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
    let read_deadline = Instant::now() + Duration::from_secs(READ_TIMEOUT_SECONDS);
    let mut head_bytes = Vec::with_capacity(1024);
    let mut read_buffer = [0u8; 1024];
    loop {
        let read_count = read_before(tcp_stream, &mut read_buffer, read_deadline)?;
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
fn answer_fastcgi_connection(
    mut tcp_stream: TcpStream,
    job_sender: &Sender<ScriptJob>,
) -> std::io::Result<()> {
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
            match ask_worker(job_sender, script_name) {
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
    // The request, from its first byte (or the wait for it on a kept
    // connection), must arrive within READ_TIMEOUT_SECONDS.
    let read_deadline = Instant::now() + Duration::from_secs(READ_TIMEOUT_SECONDS);
    let mut request_begin: Option<(u16, bool)> = None;
    let mut params_bytes = Vec::new();
    let mut is_params_done = false;
    loop {
        let mut header_bytes = [0u8; 8];
        if let Err(io_error) = read_exact_before(tcp_stream, &mut header_bytes, read_deadline) {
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
        read_exact_before(tcp_stream, &mut content_bytes, read_deadline)?;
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
            // read by any script yet.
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
