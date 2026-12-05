//! A request's response on its way to the client, whatever carries it:
//! FastCGI records (`nphp fpm`, `nphp-cgi -b`), a CGI program's standard
//! output (`nphp-cgi`) or an HTTP connection (`nphp serve`, `nphp -S`).
//!
//! The [`ResponseChannel`] does what php-src's SAPI layer does for every
//! server: it sends the headers before the first output that leaves the
//! output buffers (or at `flush()`, or at the end), keeps output until
//! [`ResponseChannel::create_channel`]'s buffer size is reached, ends the
//! response early for `fastcgi_finish_request()`, and notices a client
//! that went away (`connection_aborted()`, `ignore_user_abort()`). A
//! front end only provides a [`ResponseSink`]: how a head and body bytes
//! are written to its client.

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::rc::{Rc, Weak};

use nphp_ext_api::sapi_request::{SapiConnection, SapiConnectionHandle, SapiResponse};

/// The status and headers of a response, as they were when the headers
/// were sent (php-src's `sapi_send_headers()`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResponseHead {
    pub response_code: i64,
    /// `header("HTTP/1.1 404 Not Found")`'s line, when set.
    pub status_line: Option<Vec<u8>>,
    /// `Name: value`, in the order the script set them.
    pub header_items: Vec<Vec<u8>>,
}

/// How a front end writes a response to its client.
pub trait ResponseSink {
    /// Sends output: the head first when `response_head` is given (once,
    /// with the first output, or at the end when there was none), then
    /// `body_bytes`. `is_last` when the response ends with it. False when
    /// the client has gone away.
    fn send_output(
        &mut self,
        response_head: Option<&ResponseHead>,
        body_bytes: &[u8],
        is_last: bool,
    ) -> bool;

    /// Text for the web server's error log, outside the response (FastCGI's
    /// `FCGI_STDERR`). The default writes it to standard error.
    fn send_error_text(&mut self, error_text: &[u8]) -> bool {
        let _ = std::io::stderr().write_all(error_text);
        true
    }

    /// php-src's `sapi_module.log_message`: an error logged with
    /// `log_errors` and no `error_log`.
    fn send_log_message(&mut self, message_text: &str);

    /// After `fastcgi_finish_request()` ended the response: lets the
    /// client go (the rest of the script's output goes nowhere).
    fn release_client(&mut self) {}

    /// Whether the connection can carry another request once this
    /// response has ended (HTTP keep-alive, FastCGI's `FCGI_KEEP_CONN`).
    fn is_reusable(&self) -> bool {
        false
    }
}

/// php-src's FastCGI output buffer: output goes to the client when this
/// much is waiting (and at `flush()` and the end).
pub const OUTPUT_BUFFER_SIZE: usize = 8 * 1024;

/// The response of one request, going to the client as it is written.
pub struct ResponseChannel {
    response_sink: RefCell<Box<dyn ResponseSink>>,
    /// Output waiting to be sent.
    waiting_bytes: RefCell<Vec<u8>>,
    /// The head, taken when the headers were sent and not written yet.
    pending_head: RefCell<Option<ResponseHead>>,
    /// The response was ended (`fastcgi_finish_request()`, or the end).
    is_ended: Cell<bool>,
    is_aborted: Cell<bool>,
    is_ignoring_abort: Cell<bool>,
    /// A `HEAD` request: the headers go, the body doesn't (php-src's
    /// `headers_only`).
    is_headers_only: Cell<bool>,
    /// Output is sent when this much is waiting.
    buffer_size: usize,
    sapi_response: Weak<RefCell<SapiResponse>>,
}

impl ResponseChannel {
    /// A channel to `response_sink`, and the response state the engine
    /// fills (`header()`, `http_response_code()`). The state holds the
    /// channel (for `fastcgi_finish_request()` and the others); the
    /// channel only refers back to it, so both go when the request's
    /// state does.
    pub fn create_channel(
        response_sink: Box<dyn ResponseSink>,
        buffer_size: usize,
    ) -> (Rc<ResponseChannel>, Rc<RefCell<SapiResponse>>) {
        let sapi_response = Rc::new(RefCell::new(SapiResponse::default()));
        let response_channel = Rc::new(ResponseChannel {
            response_sink: RefCell::new(response_sink),
            waiting_bytes: RefCell::new(Vec::new()),
            pending_head: RefCell::new(None),
            is_ended: Cell::new(false),
            is_aborted: Cell::new(false),
            is_ignoring_abort: Cell::new(false),
            is_headers_only: Cell::new(false),
            buffer_size,
            sapi_response: Rc::downgrade(&sapi_response),
        });
        sapi_response.borrow_mut().sapi_connection =
            SapiConnectionHandle(Some(response_channel.clone() as Rc<dyn SapiConnection>));
        (response_channel, sapi_response)
    }

    /// The request's response state.
    pub fn find_response_state(&self) -> Rc<RefCell<SapiResponse>> {
        self.sapi_response.upgrade().unwrap_or_default()
    }

    /// Sets the status code (before the headers are sent).
    pub fn set_response_code(&self, response_code: i64) {
        self.find_response_state().borrow_mut().response_code = Some(response_code);
    }

    /// php-src's `headers_only` (a `HEAD` request): the script's output
    /// sends the headers, and goes nowhere.
    pub fn set_headers_only(&self, is_headers_only: bool) {
        self.is_headers_only.set(is_headers_only);
    }

    pub fn is_ended(&self) -> bool {
        self.is_ended.get()
    }

    pub fn is_aborted(&self) -> bool {
        self.is_aborted.get()
    }

    /// Whether the connection can carry another request.
    pub fn is_reusable(&self) -> bool {
        !self.is_aborted.get() && self.response_sink.borrow().is_reusable()
    }

    /// php-src's `sapi_send_headers()`: from now on the headers can't
    /// change; they go out with the next output.
    pub fn start_headers(&self) {
        let response_state = self.find_response_state();
        let mut sapi_response = response_state.borrow_mut();
        if sapi_response.are_headers_sent {
            return;
        }
        sapi_response.are_headers_sent = true;
        *self.pending_head.borrow_mut() = Some(ResponseHead {
            response_code: sapi_response.response_code.unwrap_or(200),
            status_line: sapi_response.status_line.clone(),
            header_items: sapi_response.header_items.clone(),
        });
    }

    /// Sends what is waiting (and the head, when it hasn't gone yet).
    pub fn send_waiting_output(&self, is_last: bool) -> bool {
        if self.is_aborted.get() {
            return false;
        }
        let pending_head = self.pending_head.borrow_mut().take();
        let waiting_bytes = std::mem::take(&mut *self.waiting_bytes.borrow_mut());
        if pending_head.is_none() && waiting_bytes.is_empty() && !is_last {
            return true;
        }
        let is_sent = self.response_sink.borrow_mut().send_output(
            pending_head.as_ref(),
            &waiting_bytes,
            is_last,
        );
        if !is_sent {
            self.is_aborted.set(true);
        }
        is_sent
    }

    /// php-src's `fcgi_end()`: the headers and the rest of the output, and
    /// the end of the response. False when it had already ended.
    pub fn end_response(&self) -> bool {
        if self.is_ended.replace(true) {
            return false;
        }
        self.start_headers();
        self.send_waiting_output(true);
        true
    }

    /// A message for the web server's error log; the output waiting goes
    /// first, so the two keep their order.
    pub fn write_error_text(&self, error_text: &[u8]) {
        if self.is_ended.get() || error_text.is_empty() || self.is_aborted.get() {
            return;
        }
        let waiting_bytes = std::mem::take(&mut *self.waiting_bytes.borrow_mut());
        let pending_head = self.pending_head.borrow_mut().take();
        let mut response_sink = self.response_sink.borrow_mut();
        let mut is_sent = true;
        if pending_head.is_some() || !waiting_bytes.is_empty() {
            is_sent = response_sink.send_output(pending_head.as_ref(), &waiting_bytes, false);
        }
        is_sent = is_sent && response_sink.send_error_text(error_text);
        if !is_sent {
            self.is_aborted.set(true);
        }
    }

    /// A writer for the script's output.
    pub fn create_writer(self: &Rc<Self>) -> ResponseWriter {
        ResponseWriter {
            response_channel: self.clone(),
        }
    }
}

impl SapiConnection for ResponseChannel {
    fn finish_response(&self) -> bool {
        if !self.end_response() {
            return false;
        }
        self.response_sink.borrow_mut().release_client();
        true
    }

    fn is_connection_aborted(&self) -> bool {
        self.is_aborted.get()
    }

    fn set_ignore_user_abort(&self, is_ignored: bool) {
        self.is_ignoring_abort.set(is_ignored);
    }

    /// `flush()`: the headers and what is waiting go now.
    fn flush_response(&self) {
        if self.is_ended.get() {
            return;
        }
        self.start_headers();
        self.send_waiting_output(false);
    }

    fn write_log_message(&self, message_text: &str) {
        if self.is_ended.get() {
            return;
        }
        // The output waiting goes first (php-src writes both to the same
        // stream).
        let waiting_bytes = std::mem::take(&mut *self.waiting_bytes.borrow_mut());
        let pending_head = self.pending_head.borrow_mut().take();
        let mut response_sink = self.response_sink.borrow_mut();
        if (pending_head.is_some() || !waiting_bytes.is_empty())
            && !self.is_aborted.get()
            && !response_sink.send_output(pending_head.as_ref(), &waiting_bytes, false)
        {
            self.is_aborted.set(true);
        }
        response_sink.send_log_message(message_text);
    }
}

/// What the script writes: the response body.
pub struct ResponseWriter {
    response_channel: Rc<ResponseChannel>,
}

impl Write for ResponseWriter {
    fn write(&mut self, write_bytes: &[u8]) -> std::io::Result<usize> {
        let response_channel = &self.response_channel;
        if response_channel.is_ended.get() || write_bytes.is_empty() {
            return Ok(write_bytes.len());
        }
        if response_channel.is_aborted.get() {
            return self.report_abort(write_bytes.len());
        }
        response_channel.start_headers();
        if response_channel.is_headers_only.get() {
            return Ok(write_bytes.len());
        }
        response_channel
            .waiting_bytes
            .borrow_mut()
            .extend_from_slice(write_bytes);
        if response_channel.waiting_bytes.borrow().len() >= response_channel.buffer_size
            && !response_channel.send_waiting_output(false)
        {
            return self.report_abort(write_bytes.len());
        }
        Ok(write_bytes.len())
    }

    /// The engine flushes its output when a script ends (and before a
    /// message on standard error): the response ends later, with
    /// [`ResponseChannel::end_response`], so this sends nothing. PHP's
    /// `flush()` is [`SapiConnection::flush_response`].
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl ResponseWriter {
    /// php-src's `php_handle_aborted_connection()`: the client is gone;
    /// unless `ignore_user_abort` is on, the script stops.
    fn report_abort(&self, written_size: usize) -> std::io::Result<usize> {
        if self.response_channel.is_ignoring_abort.get() {
            return Ok(written_size);
        }
        Err(std::io::ErrorKind::BrokenPipe.into())
    }
}
