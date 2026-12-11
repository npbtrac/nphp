//! The web server inside a compiled program (epic 12, story 7):
//! `./program --http [host:]port` or `./program --fastcgi [host:]port`,
//! written as x86-64 machine code like the rest of the program, and
//! answering as interpreter mode's server does (the texts and rules of
//! [`crate::request_protocol`]).
//!
//! Processes, not threads, keep every request apart:
//! - the first process listens, then starts [`WORKER_COUNT`] workers and
//!   starts a new one when one ends;
//! - a worker accepts a connection and forks a child for it, then accepts
//!   the next one; it keeps at most [`MAX_OPEN_CONNECTIONS`] /
//!   [`WORKER_COUNT`] children, and waits for one to end when it has that
//!   many, so a flood waits in the listen queue;
//! - the child must get its request whole within [`READ_TIMEOUT_SECONDS`]
//!   (an `alarm` ends it otherwise), so a slow or silent client holds only
//!   its own process, never a worker;
//! - the child reads the request and runs the script; for FastCGI, which
//!   may send several requests on one connection, each request runs in a
//!   child of its own. A request's process starts from a clean copy of the
//!   program's memory (no variable has a value), seeds `rand()` again, and
//!   ends when the request does, also when the script stops with an
//!   error.
//!
//! Every process asks Linux to end it when its parent ends
//! (`PR_SET_PDEATHSIG`), so stopping the first process stops them all.

use super::*;
use crate::request_protocol::*;

/// Fields of the program's memory the server uses, by offset (see
/// `native_compiler.rs` for the rest).
pub(super) const SERVE_PROTOCOL_FIELD: u32 = 128;
pub(super) const OUTPUT_MODE_FIELD: u32 = 136;
const CONNECTION_FD_FIELD: u32 = 144;
const HEADERS_SENT_FIELD: u32 = 152;
const REQUEST_ID_FIELD: u32 = 160;
const KEEP_CONNECTION_FIELD: u32 = 168;
const LISTEN_FD_FIELD: u32 = 176;
const PARAMS_LENGTH_FIELD: u32 = 184;
const HEAD_LENGTH_FIELD: u32 = 192;
const REQUEST_BEGUN_FIELD: u32 = 200;
const PARAMS_DONE_FIELD: u32 = 208;
const RECORD_TYPE_FIELD: u32 = 216;
const RECORD_ID_FIELD: u32 = 224;
const CONTENT_LENGTH_FIELD: u32 = 232;
const PADDING_LENGTH_FIELD: u32 = 240;
const WORKER_LEFT_FIELD: u32 = 248;
const CHILD_PID_FIELD: u32 = 256;
const FIRST_TEMPORARY_FIELD: u32 = 264;
const SECOND_TEMPORARY_FIELD: u32 = 272;
const THIRD_TEMPORARY_FIELD: u32 = 280;
/// 16 bytes: the `sockaddr_in` to listen on.
const ADDRESS_FIELD: u32 = 288;
/// 8 bytes: a FastCGI record's header, read or written.
const RECORD_HEADER_FIELD: u32 = 304;
const ADDRESS_ARGUMENT_FIELD: u32 = 312;
/// 8 bytes that stay zero: padding, and END_REQUEST's content.
const ZERO_FIELD: u32 = 320;
const SCRIPT_ADDRESS_FIELD: u32 = 328;
/// How many children a worker has that have not ended yet.
const OPEN_CHILD_FIELD: u32 = 336;
/// The compiler's: where the stack the script runs on ends (its top),
/// how low calls may take it, and the stack the script was run from.
pub(super) const STACK_TOP_FIELD: u32 = 344;
pub(super) const STACK_LIMIT_FIELD: u32 = 352;
pub(super) const SAVED_STACK_FIELD: u32 = 360;
const _: () = assert!(SAVED_STACK_FIELD + 8 <= crate::native_layout::EVAL_FIND_FIELD);
const _: () = assert!(EVAL_LINKS_FIELD + EVAL_LINKS_SIZE <= SCRATCH_FIELD);
/// 512 bytes, where content nphp doesn't keep is read.
const SCRATCH_FIELD: u32 = 512;
const SCRATCH_SIZE: u32 = 512;
/// The output buffer starts after the fields.
pub(super) const SERVER_FIELDS_END: u32 = 1024;
pub(super) const PARAMS_BUFFER_SIZE: u32 = MAX_PARAMS_SIZE as u32;
pub(super) const HEAD_BUFFER_SIZE: u32 = MAX_HEAD_SIZE as u32 + 1024;

/// What `SERVE_PROTOCOL_FIELD` and `OUTPUT_MODE_FIELD` hold.
pub(super) const PLAIN_OUTPUT: i32 = 0;
const HTTP_OUTPUT: i32 = 1;
const FASTCGI_OUTPUT: i32 = 2;

/// Linux's system calls and constants the server uses.
const READ_SYSCALL: i64 = 0;
const ALARM_SYSCALL: i64 = 37;
const WNOHANG_OPTION: i64 = 1;
const CLOSE_SYSCALL: i64 = 3;
const NANOSLEEP_SYSCALL: i64 = 35;
const SOCKET_SYSCALL: i64 = 41;
const ACCEPT_SYSCALL: i64 = 43;
const BIND_SYSCALL: i64 = 49;
const LISTEN_SYSCALL: i64 = 50;
const SETSOCKOPT_SYSCALL: i64 = 54;
const FORK_SYSCALL: i64 = 57;
const WAIT4_SYSCALL: i64 = 61;
const PRCTL_SYSCALL: i64 = 157;
const PR_SET_PDEATHSIG: i64 = 1;
const SIGKILL_SIGNAL: i64 = 9;
const SOL_SOCKET: i64 = 1;
const SO_REUSEADDR: i64 = 2;
const SO_RCVTIMEO: i64 = 20;
const SO_SNDTIMEO: i64 = 21;
const ECHILD_ERROR: i32 = -10;
/// r8 and r10, for the fourth and fifth arguments of a system call.
const R8_EXTENDED: u8 = 0;
const R10_EXTENDED: u8 = 2;

/// The exit code of wrong arguments, as nphp's.
const USAGE_EXIT_CODE: i64 = 2;

/// The most children one worker keeps.
const CHILDREN_PER_WORKER: i32 = (MAX_OPEN_CONNECTIONS / WORKER_COUNT) as i32;

/// The server's routines.
pub(super) struct ServerLabels {
    pub(super) server_main: CodeLabel,
    pub(super) output_bytes: CodeLabel,
    pub(super) start_error_output: CodeLabel,
    finish_request: CodeLabel,
    ensure_head: CodeLabel,
    send_record: CodeLabel,
    send_stdout: CodeLabel,
    end_request: CodeLabel,
    find_byte: CodeLabel,
    read_exact: CodeLabel,
    discard_bytes: CodeLabel,
    find_named_script: CodeLabel,
    find_param: CodeLabel,
    read_pair_length: CodeLabel,
    parse_address: CodeLabel,
    fork_worker: CodeLabel,
    worker_loop: CodeLabel,
    http_connection: CodeLabel,
    fastcgi_connection: CodeLabel,
    ask_parent_death: CodeLabel,
}

impl ServerLabels {
    pub(super) fn create_labels(code_assembler: &mut CodeAssembler) -> ServerLabels {
        let mut create_label = || code_assembler.create_label();
        ServerLabels {
            server_main: create_label(),
            output_bytes: create_label(),
            start_error_output: create_label(),
            finish_request: create_label(),
            ensure_head: create_label(),
            send_record: create_label(),
            send_stdout: create_label(),
            end_request: create_label(),
            find_byte: create_label(),
            read_exact: create_label(),
            discard_bytes: create_label(),
            find_named_script: create_label(),
            find_param: create_label(),
            read_pair_length: create_label(),
            parse_address: create_label(),
            fork_worker: create_label(),
            worker_loop: create_label(),
            http_connection: create_label(),
            fastcgi_connection: create_label(),
            ask_parent_death: create_label(),
        }
    }
}

/// A script the server can run: its name in a request (`/index.php`),
/// and its code.
pub(super) struct ServedScript {
    pub(super) request_path: String,
    pub(super) block_label: CodeLabel,
}

impl NativeCompiler<'_> {
    /// Writes every routine of the server.
    pub(super) fn emit_server_routines(&mut self, served_items: &[ServedScript]) {
        self.emit_output_bytes();
        self.emit_ensure_head();
        self.emit_send_record();
        self.emit_send_stdout();
        self.emit_end_request();
        self.emit_start_error_output();
        self.emit_finish_request();
        self.emit_find_byte();
        self.emit_read_exact();
        self.emit_discard_bytes();
        self.emit_find_named_script(served_items);
        self.emit_read_pair_length();
        self.emit_find_param();
        self.emit_parse_address();
        self.emit_ask_parent_death();
        self.emit_server_main();
        self.emit_fork_worker();
        self.emit_worker_loop();
        self.emit_http_connection();
        self.emit_fastcgi_connection();
    }

    pub(super) fn server_labels(&self) -> &ServerLabels {
        self.server_labels
            .as_ref()
            .expect("server labels are created first")
    }

    /// `mov eax, number; syscall` with the arguments already in place.
    fn emit_system_call(&mut self, call_number: i64) {
        self.code_assembler
            .emit_load_constant(RAX_REGISTER, call_number);
        self.code_assembler.emit_syscall();
    }

    /// write_all(fd = the field, the constant text).
    fn emit_write_text(&mut self, fd_field: Option<u32>, text_bytes: &[u8]) {
        let text_offset = self.add_constant(text_bytes);
        let write_label = self.find_label(self.runtime_labels.write_all);
        let assembler = &mut self.code_assembler;
        match fd_field {
            Some(fd_field) => assembler.emit_load_memory(RDI_REGISTER, fd_field),
            None => assembler.emit_load_constant(RDI_REGISTER, 2),
        }
        assembler.emit_load_address(RSI_REGISTER, text_offset);
        assembler.emit_load_constant(RDX_REGISTER, text_bytes.len() as i64);
        assembler.emit_call(write_label);
    }

    /// output_bytes(rsi = bytes, rdx = length): to stdout, or to the
    /// connection after the response's head (HTTP), or in STDOUT records
    /// after the CGI head (FastCGI).
    fn emit_output_bytes(&mut self) {
        let label_set = self.server_labels();
        let (routine_label, head_label, stdout_label) = (
            label_set.output_bytes,
            label_set.ensure_head,
            label_set.send_stdout,
        );
        let write_label = self.find_label(self.runtime_labels.write_all);
        let server_label = self.code_assembler.create_label();
        let fastcgi_label = self.code_assembler.create_label();
        let assembler = &mut self.code_assembler;
        assembler.place_label(routine_label);
        assembler.emit_compare_memory_constant(OUTPUT_MODE_FIELD, PLAIN_OUTPUT);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, server_label);
        assembler.emit_load_constant(RDI_REGISTER, 1);
        assembler.emit_jump(write_label);
        assembler.place_label(server_label);
        assembler.emit_push(RSI_REGISTER);
        assembler.emit_push(RDX_REGISTER);
        assembler.emit_call(head_label);
        assembler.emit_pop(RDX_REGISTER);
        assembler.emit_pop(RSI_REGISTER);
        assembler.emit_compare_memory_constant(OUTPUT_MODE_FIELD, FASTCGI_OUTPUT);
        assembler.emit_jump_if(EQUAL_CONDITION, fastcgi_label);
        assembler.emit_load_memory(RDI_REGISTER, CONNECTION_FD_FIELD);
        assembler.emit_jump(write_label);
        assembler.place_label(fastcgi_label);
        assembler.emit_jump(stdout_label);
    }

    /// ensure_head(): sends the 200 head once, before the first output.
    fn emit_ensure_head(&mut self) {
        let label_set = self.server_labels();
        let (routine_label, stdout_label) = (label_set.ensure_head, label_set.send_stdout);
        let http_offset = self.add_constant(HTTP_OK_HEAD.as_bytes());
        let cgi_offset = self.add_constant(CGI_OK_HEAD.as_bytes());
        let write_label = self.find_label(self.runtime_labels.write_all);
        let assembler = &mut self.code_assembler;
        let done_label = assembler.create_label();
        let fastcgi_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.emit_compare_byte_zero(HEADERS_SENT_FIELD);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, done_label);
        assembler.emit_store_byte(HEADERS_SENT_FIELD, 1);
        assembler.emit_compare_memory_constant(OUTPUT_MODE_FIELD, FASTCGI_OUTPUT);
        assembler.emit_jump_if(EQUAL_CONDITION, fastcgi_label);
        assembler.emit_load_memory(RDI_REGISTER, CONNECTION_FD_FIELD);
        assembler.emit_load_address(RSI_REGISTER, http_offset);
        assembler.emit_load_constant(RDX_REGISTER, HTTP_OK_HEAD.len() as i64);
        assembler.emit_jump(write_label);
        assembler.place_label(fastcgi_label);
        assembler.emit_load_address(RSI_REGISTER, cgi_offset);
        assembler.emit_load_constant(RDX_REGISTER, CGI_OK_HEAD.len() as i64);
        assembler.emit_jump(stdout_label);
        assembler.place_label(done_label);
        assembler.emit_return();
    }

    /// send_record(rsi = content, rdx = its length, at most 65535,
    /// rcx = the record's type): a FastCGI record of the current request,
    /// padded to a multiple of 8.
    fn emit_send_record(&mut self) {
        let routine_label = self.server_labels().send_record;
        let write_label = self.find_label(self.runtime_labels.write_all);
        let assembler = &mut self.code_assembler;
        assembler.place_label(routine_label);
        assembler.emit_store_byte(RECORD_HEADER_FIELD, 1);
        assembler.emit_store_low_byte(RECORD_HEADER_FIELD + 1, RCX_REGISTER);
        assembler.emit_load_memory(RAX_REGISTER, REQUEST_ID_FIELD);
        assembler.emit_store_low_byte(RECORD_HEADER_FIELD + 2, 4); // ah
        assembler.emit_store_low_byte(RECORD_HEADER_FIELD + 3, RAX_REGISTER); // al
        assembler.emit_store_low_byte(RECORD_HEADER_FIELD + 4, 6); // dh
        assembler.emit_store_low_byte(RECORD_HEADER_FIELD + 5, RDX_REGISTER); // dl
        assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RDX_REGISTER);
        assembler.emit_negate(RAX_REGISTER);
        assembler.emit_bytes(&[0x83, 0xE0, 0x07]); // and eax, 7
        assembler.emit_store_low_byte(RECORD_HEADER_FIELD + 6, RAX_REGISTER);
        assembler.emit_store_byte(RECORD_HEADER_FIELD + 7, 0);
        assembler.emit_push(RAX_REGISTER);
        assembler.emit_push(RSI_REGISTER);
        assembler.emit_push(RDX_REGISTER);
        assembler.emit_load_memory(RDI_REGISTER, CONNECTION_FD_FIELD);
        assembler.emit_load_effective(RSI_REGISTER, RECORD_HEADER_FIELD);
        assembler.emit_load_constant(RDX_REGISTER, 8);
        assembler.emit_call(write_label);
        assembler.emit_pop(RDX_REGISTER);
        assembler.emit_pop(RSI_REGISTER);
        assembler.emit_load_memory(RDI_REGISTER, CONNECTION_FD_FIELD);
        assembler.emit_call(write_label);
        assembler.emit_pop(RDX_REGISTER);
        assembler.emit_load_memory(RDI_REGISTER, CONNECTION_FD_FIELD);
        assembler.emit_load_effective(RSI_REGISTER, ZERO_FIELD);
        assembler.emit_jump(write_label);
    }

    /// send_stdout(rsi = bytes, rdx = length): STDOUT records of at most
    /// 32768 bytes; nothing for no bytes (an empty STDOUT record would end
    /// the response).
    fn emit_send_stdout(&mut self) {
        let label_set = self.server_labels();
        let (routine_label, record_label) = (label_set.send_stdout, label_set.send_record);
        let assembler = &mut self.code_assembler;
        let loop_label = assembler.create_label();
        let sized_label = assembler.create_label();
        let done_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.place_label(loop_label);
        assembler.emit_register_operation(TEST_OPCODE, RDX_REGISTER, RDX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, done_label);
        assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RDX_REGISTER);
        assembler.emit_compare_constant(RAX_REGISTER, 32768);
        assembler.emit_jump_if(BELOW_EQUAL_CONDITION, sized_label);
        assembler.emit_load_constant(RAX_REGISTER, 32768);
        assembler.place_label(sized_label);
        assembler.emit_push(RSI_REGISTER);
        assembler.emit_push(RDX_REGISTER);
        assembler.emit_push(RAX_REGISTER);
        assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RAX_REGISTER);
        assembler.emit_load_constant(RCX_REGISTER, i64::from(FCGI_STDOUT));
        assembler.emit_call(record_label);
        assembler.emit_pop(RAX_REGISTER);
        assembler.emit_pop(RDX_REGISTER);
        assembler.emit_pop(RSI_REGISTER);
        assembler.emit_register_operation(ADD_OPCODE, RSI_REGISTER, RAX_REGISTER);
        assembler.emit_register_operation(SUB_OPCODE, RDX_REGISTER, RAX_REGISTER);
        assembler.emit_jump(loop_label);
        assembler.place_label(done_label);
        assembler.emit_return();
    }

    /// end_request(): the empty STDOUT record, then END_REQUEST (status 0,
    /// request complete).
    fn emit_end_request(&mut self) {
        let label_set = self.server_labels();
        let (routine_label, record_label) = (label_set.end_request, label_set.send_record);
        let assembler = &mut self.code_assembler;
        assembler.place_label(routine_label);
        assembler.emit_load_effective(RSI_REGISTER, ZERO_FIELD);
        assembler.emit_load_constant(RDX_REGISTER, 0);
        assembler.emit_load_constant(RCX_REGISTER, i64::from(FCGI_STDOUT));
        assembler.emit_call(record_label);
        assembler.emit_load_effective(RSI_REGISTER, ZERO_FIELD);
        assembler.emit_load_constant(RDX_REGISTER, 8);
        assembler.emit_load_constant(RCX_REGISTER, i64::from(FCGI_END_REQUEST));
        assembler.emit_jump(record_label);
    }

    /// start_error_output(): when a script stops with an error. On stdout,
    /// what it printed is written. In a request, the 500 answer is sent if
    /// nothing was sent yet (what was printed is dropped), else what is
    /// left of the output; a FastCGI request is then ended.
    fn emit_start_error_output(&mut self) {
        let label_set = self.server_labels();
        let (routine_label, stdout_label, end_label) = (
            label_set.start_error_output,
            label_set.send_stdout,
            label_set.end_request,
        );
        let http_offset = self.add_constant(HTTP_FAILURE_TEXT.as_bytes());
        let cgi_offset = self.add_constant(CGI_FAILURE_TEXT.as_bytes());
        let flush_label = self.find_label(self.runtime_labels.flush_output);
        let write_label = self.find_label(self.runtime_labels.write_all);
        let assembler = &mut self.code_assembler;
        let server_label = assembler.create_label();
        let unsent_label = assembler.create_label();
        let ending_label = assembler.create_label();
        let fastcgi_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.emit_store_byte(IN_ERROR_FIELD, 1);
        assembler.emit_compare_memory_constant(OUTPUT_MODE_FIELD, PLAIN_OUTPUT);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, server_label);
        assembler.emit_jump(flush_label);
        assembler.place_label(server_label);
        assembler.emit_compare_byte_zero(HEADERS_SENT_FIELD);
        assembler.emit_jump_if(EQUAL_CONDITION, unsent_label);
        assembler.emit_call(flush_label);
        assembler.emit_jump(ending_label);
        assembler.place_label(unsent_label);
        assembler.emit_store_byte(HEADERS_SENT_FIELD, 1);
        assembler.emit_store_constant(BUFFER_LENGTH_FIELD, 0);
        assembler.emit_compare_memory_constant(OUTPUT_MODE_FIELD, FASTCGI_OUTPUT);
        assembler.emit_jump_if(EQUAL_CONDITION, fastcgi_label);
        assembler.emit_load_memory(RDI_REGISTER, CONNECTION_FD_FIELD);
        assembler.emit_load_address(RSI_REGISTER, http_offset);
        assembler.emit_load_constant(RDX_REGISTER, HTTP_FAILURE_TEXT.len() as i64);
        assembler.emit_jump(write_label);
        assembler.place_label(fastcgi_label);
        assembler.emit_load_address(RSI_REGISTER, cgi_offset);
        assembler.emit_load_constant(RDX_REGISTER, CGI_FAILURE_TEXT.len() as i64);
        assembler.emit_call(stdout_label);
        assembler.place_label(ending_label);
        assembler.emit_compare_memory_constant(OUTPUT_MODE_FIELD, FASTCGI_OUTPUT);
        assembler.emit_jump_if(EQUAL_CONDITION, end_label);
        assembler.emit_return();
    }

    /// finish_request(): the end of a request whose script ran to its end:
    /// the output (and the head, even for no output), the end of a
    /// FastCGI request, exit 0.
    fn emit_finish_request(&mut self) {
        let label_set = self.server_labels();
        let (routine_label, end_label) = (label_set.finish_request, label_set.end_request);
        let flush_label = self.find_label(self.runtime_labels.flush_output);
        let exit_label = self.find_label(self.runtime_labels.exit_success);
        let assembler = &mut self.code_assembler;
        let exit_now_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.emit_call(flush_label);
        assembler.emit_compare_memory_constant(OUTPUT_MODE_FIELD, FASTCGI_OUTPUT);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, exit_now_label);
        assembler.emit_call(end_label);
        assembler.place_label(exit_now_label);
        assembler.emit_jump(exit_label);
    }

    /// find_byte(rdi = bytes, rcx = length, dl = the byte): rax = its
    /// first index, or -1.
    fn emit_find_byte(&mut self) {
        let routine_label = self.server_labels().find_byte;
        let assembler = &mut self.code_assembler;
        let loop_label = assembler.create_label();
        let missing_label = assembler.create_label();
        let found_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.emit_bytes(&[0x31, 0xC0]); // xor eax, eax
        assembler.place_label(loop_label);
        assembler.emit_register_operation(CMP_OPCODE, RAX_REGISTER, RCX_REGISTER);
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, missing_label);
        assembler.emit_bytes(&[0x38, 0x14, 0x07]); // cmp [rdi + rax], dl
        assembler.emit_jump_if(EQUAL_CONDITION, found_label);
        assembler.emit_add_small(RAX_REGISTER, 1);
        assembler.emit_jump(loop_label);
        assembler.place_label(missing_label);
        assembler.emit_load_constant(RAX_REGISTER, -1);
        assembler.place_label(found_label);
        assembler.emit_return();
    }

    /// read_exact(rsi = where, rdx = how many) from the connection:
    /// rax = 0 when all were read, else 1 (the connection ended, failed or
    /// timed out).
    fn emit_read_exact(&mut self) {
        let routine_label = self.server_labels().read_exact;
        let assembler = &mut self.code_assembler;
        let loop_label = assembler.create_label();
        let done_label = assembler.create_label();
        let failed_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.place_label(loop_label);
        assembler.emit_register_operation(TEST_OPCODE, RDX_REGISTER, RDX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, done_label);
        assembler.emit_load_memory(RDI_REGISTER, CONNECTION_FD_FIELD);
        assembler.emit_load_constant(RAX_REGISTER, READ_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_compare_constant(RAX_REGISTER, EINTR_ERROR);
        assembler.emit_jump_if(EQUAL_CONDITION, loop_label);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(LESS_EQUAL_CONDITION, failed_label);
        assembler.emit_register_operation(ADD_OPCODE, RSI_REGISTER, RAX_REGISTER);
        assembler.emit_register_operation(SUB_OPCODE, RDX_REGISTER, RAX_REGISTER);
        assembler.emit_jump(loop_label);
        assembler.place_label(done_label);
        assembler.emit_load_constant(RAX_REGISTER, 0);
        assembler.emit_return();
        assembler.place_label(failed_label);
        assembler.emit_load_constant(RAX_REGISTER, 1);
        assembler.emit_return();
    }

    /// discard_bytes(rdx = how many): reads and drops them; the
    /// connection ending first ends the process.
    fn emit_discard_bytes(&mut self) {
        let label_set = self.server_labels();
        let (routine_label, read_label) = (label_set.discard_bytes, label_set.read_exact);
        let exit_label = self.find_label(self.runtime_labels.exit_success);
        let assembler = &mut self.code_assembler;
        let loop_label = assembler.create_label();
        let sized_label = assembler.create_label();
        let done_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.place_label(loop_label);
        assembler.emit_register_operation(TEST_OPCODE, RDX_REGISTER, RDX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, done_label);
        assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RDX_REGISTER);
        assembler.emit_compare_constant(RAX_REGISTER, SCRATCH_SIZE as i32);
        assembler.emit_jump_if(BELOW_EQUAL_CONDITION, sized_label);
        assembler.emit_load_constant(RAX_REGISTER, i64::from(SCRATCH_SIZE));
        assembler.place_label(sized_label);
        assembler.emit_register_operation(SUB_OPCODE, RDX_REGISTER, RAX_REGISTER);
        assembler.emit_push(RDX_REGISTER);
        assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RAX_REGISTER);
        assembler.emit_load_effective(RSI_REGISTER, SCRATCH_FIELD);
        assembler.emit_call(read_label);
        assembler.emit_pop(RDX_REGISTER);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, exit_label);
        assembler.emit_jump(loop_label);
        assembler.place_label(done_label);
        assembler.emit_return();
    }

    /// find_named_script(rsi = a request's path, rdx = its length): rax =
    /// the address of the script's code, or 0 when the path names none
    /// (`/` names `/index.php`).
    fn emit_find_named_script(&mut self, served_items: &[ServedScript]) {
        let routine_label = self.server_labels().find_named_script;
        let index_offset = self.add_constant(b"/index.php");
        let name_offsets: Vec<u32> = served_items
            .iter()
            .map(|served_script| self.add_constant(served_script.request_path.as_bytes()))
            .collect();
        let assembler = &mut self.code_assembler;
        let named_label = assembler.create_label();
        let missing_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.emit_compare_constant(RDX_REGISTER, 1);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, named_label);
        assembler.emit_bytes(&[0x80, 0x3E, b'/']); // cmp byte [rsi], '/'
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, missing_label);
        assembler.emit_load_address(RSI_REGISTER, index_offset);
        assembler.emit_load_constant(RDX_REGISTER, 10);
        assembler.place_label(named_label);
        for (served_script, &name_offset) in served_items.iter().zip(&name_offsets) {
            let next_label = assembler.create_label();
            let name_length = served_script.request_path.len() as i64;
            assembler.emit_compare_constant(RDX_REGISTER, name_length as i32);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, next_label);
            assembler.emit_push(RSI_REGISTER);
            assembler.emit_load_address(RDI_REGISTER, name_offset);
            assembler.emit_load_constant(RCX_REGISTER, name_length);
            assembler.emit_bytes(&[0xF3, 0xA6]); // repe cmpsb
            assembler.emit_pop(RSI_REGISTER);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, next_label);
            assembler.emit_load_label_address(RAX_REGISTER, served_script.block_label);
            assembler.emit_return();
            assembler.place_label(next_label);
        }
        assembler.place_label(missing_label);
        assembler.emit_load_constant(RAX_REGISTER, 0);
        assembler.emit_return();
    }

    /// read_pair_length(rsi = where, THIRD_TEMPORARY_FIELD = the end): a
    /// FastCGI pair's length (1 byte below 128, else 4 with the top bit
    /// set), rsi moved past it; rax = -1 when it runs past the end.
    fn emit_read_pair_length(&mut self) {
        let routine_label = self.server_labels().read_pair_length;
        let assembler = &mut self.code_assembler;
        let long_label = assembler.create_label();
        let failed_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.emit_compare_memory(RSI_REGISTER, THIRD_TEMPORARY_FIELD);
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, failed_label);
        assembler.emit_bytes(&[0x0F, 0xB6, 0x06]); // movzx eax, byte [rsi]
        assembler.emit_compare_constant(RAX_REGISTER, 0x80);
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, long_label);
        assembler.emit_add_small(RSI_REGISTER, 1);
        assembler.emit_return();
        assembler.place_label(long_label);
        assembler.emit_bytes(&[0x48, 0x8D, 0x4E, 0x04]); // lea rcx, [rsi + 4]
        assembler.emit_compare_memory(RCX_REGISTER, THIRD_TEMPORARY_FIELD);
        // Past the end when rcx > end.
        assembler.emit_jump_if(0x7, failed_label); // ja
        assembler.emit_bytes(&[0x8B, 0x06]); // mov eax, [rsi]
        assembler.emit_bytes(&[0x0F, 0xC8]); // bswap eax
        assembler.emit_bytes(&[0x25, 0xFF, 0xFF, 0xFF, 0x7F]); // and eax, 0x7FFFFFFF
        assembler.emit_add_small(RSI_REGISTER, 4);
        assembler.emit_return();
        assembler.place_label(failed_label);
        assembler.emit_load_constant(RAX_REGISTER, -1);
        assembler.emit_return();
    }

    /// find_param(rdi = a name, rcx = its length, more than 0): rsi = its
    /// value in the request's parameters, rdx = the value's length; rdx =
    /// 0 when the name is missing or the pairs are cut short (as an empty
    /// value: both give 404 or 405, as in interpreter mode).
    fn emit_find_param(&mut self) {
        let label_set = self.server_labels();
        let (routine_label, length_label) = (label_set.find_param, label_set.read_pair_length);
        let assembler = &mut self.code_assembler;
        let pair_label = assembler.create_label();
        let next_label = assembler.create_label();
        let missing_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.emit_store_memory(FIRST_TEMPORARY_FIELD, RDI_REGISTER);
        assembler.emit_store_memory(SECOND_TEMPORARY_FIELD, RCX_REGISTER);
        assembler.emit_load_effective(RSI_REGISTER, PARAMS_BUFFER_FIELD);
        assembler.emit_load_effective(RAX_REGISTER, PARAMS_BUFFER_FIELD);
        assembler.emit_add_memory(RAX_REGISTER, PARAMS_LENGTH_FIELD);
        assembler.emit_store_memory(THIRD_TEMPORARY_FIELD, RAX_REGISTER);
        assembler.place_label(pair_label);
        assembler.emit_compare_memory(RSI_REGISTER, THIRD_TEMPORARY_FIELD);
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, missing_label);
        assembler.emit_call(length_label);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(SIGN_CONDITION, missing_label);
        assembler.emit_push(RAX_REGISTER);
        assembler.emit_call(length_label);
        assembler.emit_pop(RCX_REGISTER);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(SIGN_CONDITION, missing_label);
        // rsi = the name, rcx = its length, rax = the value's length.
        assembler.emit_bytes(&[0x48, 0x8D, 0x14, 0x0E]); // lea rdx, [rsi + rcx]
        assembler.emit_register_operation(ADD_OPCODE, RDX_REGISTER, RAX_REGISTER);
        assembler.emit_compare_memory(RDX_REGISTER, THIRD_TEMPORARY_FIELD);
        assembler.emit_jump_if(0x7, missing_label); // ja
        assembler.emit_compare_memory(RCX_REGISTER, SECOND_TEMPORARY_FIELD);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, next_label);
        assembler.emit_push(RSI_REGISTER);
        assembler.emit_push(RAX_REGISTER);
        assembler.emit_push(RDX_REGISTER);
        assembler.emit_load_memory(RDI_REGISTER, FIRST_TEMPORARY_FIELD);
        assembler.emit_bytes(&[0xF3, 0xA6]); // repe cmpsb
        assembler.emit_pop(RDX_REGISTER);
        assembler.emit_pop(RAX_REGISTER);
        assembler.emit_pop(RSI_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, next_label);
        // Found: the value follows the name.
        assembler.emit_add_memory(RSI_REGISTER, SECOND_TEMPORARY_FIELD);
        assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RAX_REGISTER);
        assembler.emit_return();
        assembler.place_label(next_label);
        assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RDX_REGISTER);
        assembler.emit_jump(pair_label);
        assembler.place_label(missing_label);
        assembler.emit_load_constant(RDX_REGISTER, 0);
        assembler.emit_return();
    }

    /// parse_address(): `[host:]port` in ADDRESS_ARGUMENT_FIELD into the
    /// `sockaddr_in` at ADDRESS_FIELD, by the rules of
    /// [`parse_listen_address`]; rax = 0 when it is right, else 1.
    fn emit_parse_address(&mut self) {
        let label_set = self.server_labels();
        let (routine_label, find_label) = (label_set.parse_address, label_set.find_byte);
        let assembler = &mut self.code_assembler;
        let failed_label = assembler.create_label();
        let host_label = assembler.create_label();
        let port_label = assembler.create_label();
        let last_colon_label = assembler.create_label();
        let colon_found_label = assembler.create_label();
        let octet_loop_label = assembler.create_label();
        let octet_dot_label = assembler.create_label();
        let octet_digit_label = assembler.create_label();
        let octet_end_label = assembler.create_label();
        let port_loop_label = assembler.create_label();
        let port_done_label = assembler.create_label();
        assembler.place_label(routine_label);
        // The length: up to the NUL, at most 4096 bytes.
        assembler.emit_load_memory(RDI_REGISTER, ADDRESS_ARGUMENT_FIELD);
        assembler.emit_load_constant(RCX_REGISTER, 4096);
        assembler.emit_load_constant(RDX_REGISTER, 0);
        assembler.emit_call(find_label);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(SIGN_CONDITION, failed_label);
        assembler.emit_store_memory(FIRST_TEMPORARY_FIELD, RAX_REGISTER);
        // The last ':' (rcx counts down from the end).
        assembler.emit_register_operation(MOV_OPCODE, RCX_REGISTER, RAX_REGISTER);
        assembler.place_label(last_colon_label);
        assembler.emit_register_operation(TEST_OPCODE, RCX_REGISTER, RCX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, host_label);
        assembler.emit_bytes(&[0x48, 0xFF, 0xC9]); // dec rcx
        assembler.emit_bytes(&[0x80, 0x3C, 0x0F, b':']); // cmp byte [rdi + rcx], ':'
        assembler.emit_jump_if(EQUAL_CONDITION, colon_found_label);
        assembler.emit_jump(last_colon_label);
        // No ':': 127.0.0.1, and the whole text is the port.
        assembler.place_label(host_label);
        assembler.emit_store_byte(ADDRESS_FIELD + 4, 127);
        assembler.emit_store_byte(ADDRESS_FIELD + 5, 0);
        assembler.emit_store_byte(ADDRESS_FIELD + 6, 0);
        assembler.emit_store_byte(ADDRESS_FIELD + 7, 1);
        assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RDI_REGISTER);
        assembler.emit_load_memory(RCX_REGISTER, FIRST_TEMPORARY_FIELD);
        assembler.emit_jump(port_label);
        // The host before the ':': four octets of 1 to 3 digits, at most
        // 255, no leading zero, separated by dots. rsi walks the text, rcx
        // counts what is left, rax is the octet, rdx its digits, r..
        // SECOND_TEMPORARY_FIELD the octet's index.
        assembler.place_label(colon_found_label);
        assembler.emit_store_memory(THIRD_TEMPORARY_FIELD, RCX_REGISTER);
        assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RDI_REGISTER);
        assembler.emit_store_constant(SECOND_TEMPORARY_FIELD, 0);
        assembler.emit_load_constant(RAX_REGISTER, 0);
        assembler.emit_load_constant(RDX_REGISTER, 0);
        assembler.place_label(octet_loop_label);
        assembler.emit_register_operation(TEST_OPCODE, RCX_REGISTER, RCX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, octet_end_label);
        assembler.emit_bytes(&[0x0F, 0xB6, 0x3E]); // movzx edi, byte [rsi]
        assembler.emit_add_small(RSI_REGISTER, 1);
        assembler.emit_bytes(&[0x48, 0xFF, 0xC9]); // dec rcx
        assembler.emit_compare_constant(RDI_REGISTER, i32::from(b'.'));
        assembler.emit_jump_if(EQUAL_CONDITION, octet_dot_label);
        assembler.emit_add_small(RDI_REGISTER, -(b'0' as i8));
        assembler.emit_compare_constant(RDI_REGISTER, 9);
        assembler.emit_jump_if(0x7, failed_label); // ja: not a digit
        assembler.place_label(octet_digit_label);
        // A digit after a leading 0 is refused.
        assembler.emit_compare_constant(RDX_REGISTER, 0);
        let first_digit_label = assembler.create_label();
        assembler.emit_jump_if(EQUAL_CONDITION, first_digit_label);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, failed_label);
        assembler.place_label(first_digit_label);
        assembler.emit_add_small(RDX_REGISTER, 1);
        assembler.emit_compare_constant(RDX_REGISTER, 3);
        assembler.emit_jump_if(0x7, failed_label); // ja
        assembler.emit_bytes(&[0x48, 0x6B, 0xC0, 0x0A]); // imul rax, rax, 10
        assembler.emit_register_operation(ADD_OPCODE, RAX_REGISTER, RDI_REGISTER);
        assembler.emit_compare_constant(RAX_REGISTER, 255);
        assembler.emit_jump_if(0x7, failed_label); // ja
        assembler.emit_jump(octet_loop_label);
        // A dot ends an octet: it must have digits, and be one of the first
        // three.
        assembler.place_label(octet_dot_label);
        assembler.emit_register_operation(TEST_OPCODE, RDX_REGISTER, RDX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, failed_label);
        assembler.emit_load_memory(RDI_REGISTER, SECOND_TEMPORARY_FIELD);
        assembler.emit_compare_constant(RDI_REGISTER, 3);
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, failed_label);
        assembler.emit_bytes(&[0x88, 0x84, 0x3B]); // mov [rbx + rdi + disp32], al
        assembler.emit_bytes(&(ADDRESS_FIELD + 4).to_le_bytes());
        assembler.emit_add_small(RDI_REGISTER, 1);
        assembler.emit_store_memory(SECOND_TEMPORARY_FIELD, RDI_REGISTER);
        assembler.emit_load_constant(RAX_REGISTER, 0);
        assembler.emit_load_constant(RDX_REGISTER, 0);
        assembler.emit_jump(octet_loop_label);
        // The end of the host: the fourth octet.
        assembler.place_label(octet_end_label);
        assembler.emit_register_operation(TEST_OPCODE, RDX_REGISTER, RDX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, failed_label);
        assembler.emit_load_memory(RDI_REGISTER, SECOND_TEMPORARY_FIELD);
        assembler.emit_compare_constant(RDI_REGISTER, 3);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, failed_label);
        assembler.emit_bytes(&[0x88, 0x84, 0x3B]); // mov [rbx + rdi + disp32], al
        assembler.emit_bytes(&(ADDRESS_FIELD + 4).to_le_bytes());
        // The port: what follows the ':'.
        assembler.emit_load_memory(RSI_REGISTER, ADDRESS_ARGUMENT_FIELD);
        assembler.emit_add_memory(RSI_REGISTER, THIRD_TEMPORARY_FIELD);
        assembler.emit_add_small(RSI_REGISTER, 1);
        assembler.emit_load_memory(RCX_REGISTER, FIRST_TEMPORARY_FIELD);
        assembler.emit_bytes(&[0x48, 0x2B, 0x8B]); // sub rcx, [rbx + disp32]
        assembler.emit_bytes(&THIRD_TEMPORARY_FIELD.to_le_bytes());
        assembler.emit_add_small(RCX_REGISTER, -1);
        // The port: one digit or more, at most 65535.
        assembler.place_label(port_label);
        assembler.emit_register_operation(TEST_OPCODE, RCX_REGISTER, RCX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, failed_label);
        assembler.emit_load_constant(RAX_REGISTER, 0);
        assembler.place_label(port_loop_label);
        assembler.emit_register_operation(TEST_OPCODE, RCX_REGISTER, RCX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, port_done_label);
        assembler.emit_bytes(&[0x0F, 0xB6, 0x3E]); // movzx edi, byte [rsi]
        assembler.emit_add_small(RSI_REGISTER, 1);
        assembler.emit_bytes(&[0x48, 0xFF, 0xC9]); // dec rcx
        assembler.emit_add_small(RDI_REGISTER, -(b'0' as i8));
        assembler.emit_compare_constant(RDI_REGISTER, 9);
        assembler.emit_jump_if(0x7, failed_label); // ja
        assembler.emit_bytes(&[0x48, 0x6B, 0xC0, 0x0A]); // imul rax, rax, 10
        assembler.emit_register_operation(ADD_OPCODE, RAX_REGISTER, RDI_REGISTER);
        assembler.emit_compare_constant(RAX_REGISTER, 65535);
        assembler.emit_jump_if(0x7, failed_label); // ja
        assembler.emit_jump(port_loop_label);
        assembler.place_label(port_done_label);
        // sockaddr_in: AF_INET, the port in network order.
        assembler.emit_store_byte(ADDRESS_FIELD, 2);
        assembler.emit_store_byte(ADDRESS_FIELD + 1, 0);
        assembler.emit_store_low_byte(ADDRESS_FIELD + 2, 4); // ah
        assembler.emit_store_low_byte(ADDRESS_FIELD + 3, RAX_REGISTER); // al
        assembler.emit_load_constant(RAX_REGISTER, 0);
        assembler.emit_return();
        assembler.place_label(failed_label);
        assembler.emit_load_constant(RAX_REGISTER, 1);
        assembler.emit_return();
    }

    /// ask_parent_death(): asks Linux to kill this process when its
    /// parent ends.
    fn emit_ask_parent_death(&mut self) {
        let routine_label = self.server_labels().ask_parent_death;
        self.code_assembler.place_label(routine_label);
        self.code_assembler
            .emit_load_constant(RDI_REGISTER, PR_SET_PDEATHSIG);
        self.code_assembler
            .emit_load_constant(RSI_REGISTER, SIGKILL_SIGNAL);
        self.emit_system_call(PRCTL_SYSCALL);
        self.code_assembler.emit_return();
    }

    /// server_main (jumped to from the entry point when the program has
    /// arguments; rsp points at argc): checks them, listens, starts the
    /// workers and starts a new one when one ends.
    fn emit_server_main(&mut self) {
        let label_set = self.server_labels();
        let (routine_label, parse_label, fork_label) = (
            label_set.server_main,
            label_set.parse_address,
            label_set.fork_worker,
        );
        let http_option_offset = self.add_constant(b"--http\0");
        let fastcgi_option_offset = self.add_constant(b"--fastcgi\0");
        let reuse_offset = self.add_constant(&1u32.to_le_bytes());
        let pause_offset =
            self.add_constant(&[0, 0, 0, 0, 0, 0, 0, 0, 0x80, 0x96, 0x98, 0, 0, 0, 0, 0]); // 10 ms
        let usage_text =
            b"usage: program [--root folder] [--http [host:]port | --fastcgi [host:]port]\n";
        let usage_label = self.code_assembler.create_label();
        let fastcgi_label = self.code_assembler.create_label();
        let protocol_label = self.code_assembler.create_label();
        let address_label = self.code_assembler.create_label();
        let cannot_label = self.code_assembler.create_label();
        let wait_label = self.code_assembler.create_label();
        let fork_loop_label = self.code_assembler.create_label();
        let assembler = &mut self.code_assembler;
        assembler.place_label(routine_label);
        assembler.emit_bytes(&[0x48, 0x8B, 0x04, 0x24]); // mov rax, [rsp]: argc
        assembler.emit_compare_constant(RAX_REGISTER, 3);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, usage_label);
        assembler.emit_bytes(&[0x48, 0x8B, 0x44, 0x24, 0x18]); // mov rax, [rsp + 24]: argv[2]
        assembler.emit_store_memory(ADDRESS_ARGUMENT_FIELD, RAX_REGISTER);
        // argv[1]: --http or --fastcgi, compared with their NULs.
        assembler.emit_bytes(&[0x48, 0x8B, 0x74, 0x24, 0x10]); // mov rsi, [rsp + 16]
        assembler.emit_load_address(RDI_REGISTER, http_option_offset);
        assembler.emit_load_constant(RCX_REGISTER, 7);
        assembler.emit_bytes(&[0xF3, 0xA6]); // repe cmpsb
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, fastcgi_label);
        assembler.emit_store_constant(SERVE_PROTOCOL_FIELD, HTTP_OUTPUT);
        assembler.emit_jump(protocol_label);
        assembler.place_label(fastcgi_label);
        assembler.emit_bytes(&[0x48, 0x8B, 0x74, 0x24, 0x10]); // mov rsi, [rsp + 16]
        assembler.emit_load_address(RDI_REGISTER, fastcgi_option_offset);
        assembler.emit_load_constant(RCX_REGISTER, 10);
        assembler.emit_bytes(&[0xF3, 0xA6]); // repe cmpsb
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, usage_label);
        assembler.emit_store_constant(SERVE_PROTOCOL_FIELD, FASTCGI_OUTPUT);
        assembler.place_label(protocol_label);
        assembler.emit_call(parse_label);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, address_label);
        // socket, SO_REUSEADDR, bind, listen.
        assembler.emit_load_constant(RDI_REGISTER, 2);
        assembler.emit_load_constant(RSI_REGISTER, 1);
        assembler.emit_load_constant(RDX_REGISTER, 0);
        assembler.emit_load_constant(RAX_REGISTER, SOCKET_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(SIGN_CONDITION, cannot_label);
        assembler.emit_store_memory(LISTEN_FD_FIELD, RAX_REGISTER);
        assembler.emit_register_operation(MOV_OPCODE, RDI_REGISTER, RAX_REGISTER);
        assembler.emit_load_constant(RSI_REGISTER, SOL_SOCKET);
        assembler.emit_load_constant(RDX_REGISTER, SO_REUSEADDR);
        assembler.emit_load_extended_address(R10_EXTENDED, reuse_offset);
        assembler.emit_load_extended_constant(R8_EXTENDED, 4);
        assembler.emit_load_constant(RAX_REGISTER, SETSOCKOPT_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_load_memory(RDI_REGISTER, LISTEN_FD_FIELD);
        assembler.emit_load_effective(RSI_REGISTER, ADDRESS_FIELD);
        assembler.emit_load_constant(RDX_REGISTER, 16);
        assembler.emit_load_constant(RAX_REGISTER, BIND_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(SIGN_CONDITION, cannot_label);
        assembler.emit_load_memory(RDI_REGISTER, LISTEN_FD_FIELD);
        assembler.emit_load_constant(RSI_REGISTER, 128);
        assembler.emit_load_constant(RAX_REGISTER, LISTEN_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(SIGN_CONDITION, cannot_label);
        // "nphp: serving on <address> (HTTP)".
        self.emit_write_text(None, b"nphp: serving on ");
        self.emit_write_argument();
        let http_text_label = self.code_assembler.create_label();
        let said_label = self.code_assembler.create_label();
        self.code_assembler
            .emit_compare_memory_constant(SERVE_PROTOCOL_FIELD, HTTP_OUTPUT);
        self.code_assembler
            .emit_jump_if(EQUAL_CONDITION, http_text_label);
        self.emit_write_text(None, b" (FastCGI)\n");
        self.code_assembler.emit_jump(said_label);
        self.code_assembler.place_label(http_text_label);
        self.emit_write_text(None, b" (HTTP)\n");
        self.code_assembler.place_label(said_label);
        // The workers; then a new one for each that ends.
        let assembler = &mut self.code_assembler;
        assembler.emit_store_constant(WORKER_LEFT_FIELD, WORKER_COUNT as i32);
        assembler.place_label(fork_loop_label);
        assembler.emit_call(fork_label);
        assembler.emit_load_memory(RAX_REGISTER, WORKER_LEFT_FIELD);
        assembler.emit_add_small(RAX_REGISTER, -1);
        assembler.emit_store_memory(WORKER_LEFT_FIELD, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, fork_loop_label);
        assembler.place_label(wait_label);
        assembler.emit_load_constant(RDI_REGISTER, -1);
        assembler.emit_load_constant(RSI_REGISTER, 0);
        assembler.emit_load_constant(RDX_REGISTER, 0);
        assembler.emit_load_extended_constant(R10_EXTENDED, 0);
        assembler.emit_load_constant(RAX_REGISTER, WAIT4_SYSCALL);
        assembler.emit_syscall();
        let restart_label = assembler.create_label();
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(0xF, restart_label); // jg: a worker ended
        // No worker left (they could not start): wait 10 ms, try again.
        assembler.emit_compare_constant(RAX_REGISTER, ECHILD_ERROR);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, wait_label);
        assembler.emit_load_address(RDI_REGISTER, pause_offset);
        assembler.emit_load_constant(RSI_REGISTER, 0);
        assembler.emit_load_constant(RAX_REGISTER, NANOSLEEP_SYSCALL);
        assembler.emit_syscall();
        assembler.place_label(restart_label);
        assembler.emit_call(fork_label);
        assembler.emit_jump(wait_label);
        // Wrong arguments.
        assembler.place_label(usage_label);
        self.emit_write_text(None, usage_text);
        self.code_assembler
            .emit_load_constant(RDI_REGISTER, USAGE_EXIT_CODE);
        self.emit_system_call(EXIT_GROUP_SYSCALL);
        self.code_assembler.place_label(address_label);
        self.emit_write_text(None, b"nphp: ");
        self.emit_write_argument();
        self.emit_write_text(None, b" is not [host:]port, with an IPv4 host\n");
        self.code_assembler
            .emit_load_constant(RDI_REGISTER, USAGE_EXIT_CODE);
        self.emit_system_call(EXIT_GROUP_SYSCALL);
        self.code_assembler.place_label(cannot_label);
        self.emit_write_text(None, b"nphp: cannot serve on ");
        self.emit_write_argument();
        self.emit_write_text(None, b"\n");
        self.code_assembler.emit_load_constant(RDI_REGISTER, 1);
        self.emit_system_call(EXIT_GROUP_SYSCALL);
    }

    /// Writes the address argument (up to its NUL) to stderr.
    fn emit_write_argument(&mut self) {
        let find_label = self.server_labels().find_byte;
        let write_label = self.find_label(self.runtime_labels.write_all);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_memory(RDI_REGISTER, ADDRESS_ARGUMENT_FIELD);
        assembler.emit_load_constant(RCX_REGISTER, 4096);
        assembler.emit_load_constant(RDX_REGISTER, 0);
        assembler.emit_call(find_label);
        let length_label = assembler.create_label();
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_SIGN_CONDITION, length_label);
        assembler.emit_load_constant(RAX_REGISTER, 4096);
        assembler.place_label(length_label);
        assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RAX_REGISTER);
        assembler.emit_load_memory(RSI_REGISTER, ADDRESS_ARGUMENT_FIELD);
        assembler.emit_load_constant(RDI_REGISTER, 2);
        assembler.emit_call(write_label);
    }

    /// fork_worker(): a worker process, which never returns here.
    fn emit_fork_worker(&mut self) {
        let label_set = self.server_labels();
        let (routine_label, worker_label, death_label) = (
            label_set.fork_worker,
            label_set.worker_loop,
            label_set.ask_parent_death,
        );
        let assembler = &mut self.code_assembler;
        let parent_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.emit_load_constant(RAX_REGISTER, FORK_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, parent_label);
        assembler.emit_call(death_label);
        assembler.emit_jump(worker_label);
        assembler.place_label(parent_label);
        assembler.emit_return();
    }

    /// worker_loop: accepts a connection, forks its child, waits for it.
    fn emit_worker_loop(&mut self) {
        let label_set = self.server_labels();
        let (routine_label, death_label, http_label, fastcgi_label) = (
            label_set.worker_loop,
            label_set.ask_parent_death,
            label_set.http_connection,
            label_set.fastcgi_connection,
        );
        let pause_offset =
            self.add_constant(&[0, 0, 0, 0, 0, 0, 0, 0, 0x80, 0x96, 0x98, 0, 0, 0, 0, 0]); // 10 ms
        let timeout_offset = self.add_constant(&[
            READ_TIMEOUT_SECONDS as u8,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ]);
        let assembler = &mut self.code_assembler;
        let child_label = assembler.create_label();
        let close_label = assembler.create_label();
        let reap_label = assembler.create_label();
        let full_label = assembler.create_label();
        let accept_label = assembler.create_label();
        let pause_label = assembler.create_label();
        assembler.place_label(routine_label);
        // The children that ended, without waiting.
        assembler.place_label(reap_label);
        assembler.emit_load_constant(RDI_REGISTER, -1);
        assembler.emit_load_constant(RSI_REGISTER, 0);
        assembler.emit_load_constant(RDX_REGISTER, WNOHANG_OPTION);
        assembler.emit_load_extended_constant(R10_EXTENDED, 0);
        assembler.emit_load_constant(RAX_REGISTER, WAIT4_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        let reaped_label = assembler.create_label();
        assembler.emit_jump_if(0xE, full_label); // jle: none ended
        assembler.place_label(reaped_label);
        assembler.emit_load_memory(RAX_REGISTER, OPEN_CHILD_FIELD);
        assembler.emit_add_small(RAX_REGISTER, -1);
        assembler.emit_store_memory(OPEN_CHILD_FIELD, RAX_REGISTER);
        assembler.emit_jump(reap_label);
        // With as many children as a worker keeps, wait for one to end.
        assembler.place_label(full_label);
        assembler.emit_compare_memory_constant(OPEN_CHILD_FIELD, CHILDREN_PER_WORKER);
        assembler.emit_jump_if(LESS_CONDITION, accept_label);
        assembler.emit_load_constant(RDI_REGISTER, -1);
        assembler.emit_load_constant(RSI_REGISTER, 0);
        assembler.emit_load_constant(RDX_REGISTER, 0);
        assembler.emit_load_extended_constant(R10_EXTENDED, 0);
        assembler.emit_load_constant(RAX_REGISTER, WAIT4_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(0xF, reaped_label); // jg
        assembler.emit_compare_constant(RAX_REGISTER, ECHILD_ERROR);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, full_label);
        // No child left: the count is wrong; start again from none.
        assembler.emit_store_constant(OPEN_CHILD_FIELD, 0);
        assembler.place_label(accept_label);
        assembler.emit_load_memory(RDI_REGISTER, LISTEN_FD_FIELD);
        assembler.emit_load_constant(RSI_REGISTER, 0);
        assembler.emit_load_constant(RDX_REGISTER, 0);
        assembler.emit_load_constant(RAX_REGISTER, ACCEPT_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(SIGN_CONDITION, pause_label);
        assembler.emit_store_memory(CONNECTION_FD_FIELD, RAX_REGISTER);
        assembler.emit_load_constant(RAX_REGISTER, FORK_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, child_label);
        assembler.emit_jump_if(SIGN_CONDITION, close_label);
        assembler.emit_load_memory(RAX_REGISTER, OPEN_CHILD_FIELD);
        assembler.emit_add_small(RAX_REGISTER, 1);
        assembler.emit_store_memory(OPEN_CHILD_FIELD, RAX_REGISTER);
        assembler.place_label(close_label);
        assembler.emit_load_memory(RDI_REGISTER, CONNECTION_FD_FIELD);
        assembler.emit_load_constant(RAX_REGISTER, CLOSE_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_jump(routine_label);
        assembler.place_label(pause_label);
        assembler.emit_load_address(RDI_REGISTER, pause_offset);
        assembler.emit_load_constant(RSI_REGISTER, 0);
        assembler.emit_load_constant(RAX_REGISTER, NANOSLEEP_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_jump(routine_label);
        // The connection's child: timeouts, then HTTP or FastCGI.
        assembler.place_label(child_label);
        assembler.emit_call(death_label);
        for socket_option in [SO_RCVTIMEO, SO_SNDTIMEO] {
            assembler.emit_load_memory(RDI_REGISTER, CONNECTION_FD_FIELD);
            assembler.emit_load_constant(RSI_REGISTER, SOL_SOCKET);
            assembler.emit_load_constant(RDX_REGISTER, socket_option);
            assembler.emit_load_extended_address(R10_EXTENDED, timeout_offset);
            assembler.emit_load_extended_constant(R8_EXTENDED, 16);
            assembler.emit_load_constant(RAX_REGISTER, SETSOCKOPT_SYSCALL);
            assembler.emit_syscall();
        }
        // The request must arrive within READ_TIMEOUT_SECONDS.
        assembler.emit_load_constant(RDI_REGISTER, READ_TIMEOUT_SECONDS as i64);
        assembler.emit_load_constant(RAX_REGISTER, ALARM_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_compare_memory_constant(SERVE_PROTOCOL_FIELD, HTTP_OUTPUT);
        assembler.emit_jump_if(EQUAL_CONDITION, http_label);
        assembler.emit_jump(fastcgi_label);
    }

    /// http_connection: one HTTP request, answered, then exit.
    fn emit_http_connection(&mut self) {
        let label_set = self.server_labels();
        let (routine_label, find_label, script_label, finish_label) = (
            label_set.http_connection,
            label_set.find_byte,
            label_set.find_named_script,
            label_set.finish_request,
        );
        let seed_label = self.find_label(self.runtime_labels.seed_random);
        let version_offset = self.add_constant(b"HTTP/1.");
        let get_offset = self.add_constant(b"GET");
        let blank_label = self.code_assembler.create_label();
        let read_label = self.code_assembler.create_label();
        let bad_label = self.code_assembler.create_label();
        let not_allowed_label = self.code_assembler.create_label();
        let not_found_label = self.code_assembler.create_label();
        let quiet_label = self.code_assembler.create_label();
        let search_label = self.code_assembler.create_label();
        let line_label = self.code_assembler.create_label();
        let line_end_label = self.code_assembler.create_label();
        let path_label = self.code_assembler.create_label();
        let run_label = self.find_label(self.runtime_labels.run_script);
        let assembler = &mut self.code_assembler;
        assembler.place_label(routine_label);
        assembler.emit_call(seed_label);
        assembler.emit_store_constant(HEAD_LENGTH_FIELD, 0);
        // Read up to 1024 bytes at a time until the blank line.
        assembler.place_label(read_label);
        assembler.emit_load_memory(RDI_REGISTER, CONNECTION_FD_FIELD);
        assembler.emit_load_effective(RSI_REGISTER, HEAD_BUFFER_FIELD);
        assembler.emit_add_memory(RSI_REGISTER, HEAD_LENGTH_FIELD);
        assembler.emit_load_constant(RDX_REGISTER, 1024);
        assembler.emit_load_constant(RAX_REGISTER, READ_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_compare_constant(RAX_REGISTER, EINTR_ERROR);
        assembler.emit_jump_if(EQUAL_CONDITION, read_label);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        // The connection ended first: 400. It failed or timed out: nothing.
        assembler.emit_jump_if(EQUAL_CONDITION, bad_label);
        assembler.emit_jump_if(SIGN_CONDITION, quiet_label);
        assembler.emit_add_into_memory(HEAD_LENGTH_FIELD, RAX_REGISTER);
        // Is "\r\n\r\n" in the head yet?
        assembler.emit_load_effective(RSI_REGISTER, HEAD_BUFFER_FIELD);
        assembler.emit_load_memory(RCX_REGISTER, HEAD_LENGTH_FIELD);
        assembler.emit_add_small(RCX_REGISTER, -3);
        assembler.emit_load_constant(RAX_REGISTER, 0);
        let too_long_label = assembler.create_label();
        assembler.place_label(search_label);
        assembler.emit_register_operation(CMP_OPCODE, RAX_REGISTER, RCX_REGISTER);
        assembler.emit_jump_if(0xD, too_long_label); // jge
        assembler.emit_bytes(&[0x81, 0x3C, 0x06, 0x0D, 0x0A, 0x0D, 0x0A]); // cmp dword [rsi + rax], "\r\n\r\n"
        assembler.emit_jump_if(EQUAL_CONDITION, blank_label);
        assembler.emit_add_small(RAX_REGISTER, 1);
        assembler.emit_jump(search_label);
        assembler.place_label(too_long_label);
        assembler.emit_compare_memory_constant(HEAD_LENGTH_FIELD, MAX_HEAD_SIZE as i32);
        assembler.emit_jump_if(0x7, bad_label); // ja
        assembler.emit_jump(read_label);
        // The request line ends at the first "\r\n".
        assembler.place_label(blank_label);
        assembler.emit_load_constant(RAX_REGISTER, 0);
        assembler.place_label(line_label);
        assembler.emit_bytes(&[0x66, 0x81, 0x3C, 0x06, 0x0D, 0x0A]); // cmp word [rsi + rax], "\r\n"
        assembler.emit_jump_if(EQUAL_CONDITION, line_end_label);
        assembler.emit_add_small(RAX_REGISTER, 1);
        assembler.emit_jump(line_label);
        // method SP target SP version, with exactly two spaces.
        // FIRST_TEMPORARY = the line's length, SECOND = the first space,
        // THIRD = the second.
        assembler.place_label(line_end_label);
        assembler.emit_store_memory(FIRST_TEMPORARY_FIELD, RAX_REGISTER);
        assembler.emit_load_effective(RDI_REGISTER, HEAD_BUFFER_FIELD);
        assembler.emit_register_operation(MOV_OPCODE, RCX_REGISTER, RAX_REGISTER);
        assembler.emit_load_constant(RDX_REGISTER, i64::from(b' '));
        assembler.emit_call(find_label);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(SIGN_CONDITION, bad_label);
        assembler.emit_store_memory(SECOND_TEMPORARY_FIELD, RAX_REGISTER);
        // The second space, after the first.
        assembler.emit_load_effective(RDI_REGISTER, HEAD_BUFFER_FIELD + 1);
        assembler.emit_add_memory(RDI_REGISTER, SECOND_TEMPORARY_FIELD);
        assembler.emit_load_memory(RCX_REGISTER, FIRST_TEMPORARY_FIELD);
        assembler.emit_bytes(&[0x48, 0x2B, 0x8B]); // sub rcx, [rbx + disp32]
        assembler.emit_bytes(&SECOND_TEMPORARY_FIELD.to_le_bytes());
        assembler.emit_add_small(RCX_REGISTER, -1);
        assembler.emit_load_constant(RDX_REGISTER, i64::from(b' '));
        assembler.emit_call(find_label);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(SIGN_CONDITION, bad_label);
        assembler.emit_add_memory(RAX_REGISTER, SECOND_TEMPORARY_FIELD);
        assembler.emit_add_small(RAX_REGISTER, 1);
        assembler.emit_store_memory(THIRD_TEMPORARY_FIELD, RAX_REGISTER);
        // No third space.
        assembler.emit_load_effective(RDI_REGISTER, HEAD_BUFFER_FIELD + 1);
        assembler.emit_add_memory(RDI_REGISTER, THIRD_TEMPORARY_FIELD);
        assembler.emit_load_memory(RCX_REGISTER, FIRST_TEMPORARY_FIELD);
        assembler.emit_bytes(&[0x48, 0x2B, 0x8B]); // sub rcx, [rbx + disp32]
        assembler.emit_bytes(&THIRD_TEMPORARY_FIELD.to_le_bytes());
        assembler.emit_add_small(RCX_REGISTER, -1);
        assembler.emit_push(RCX_REGISTER);
        assembler.emit_push(RDI_REGISTER);
        assembler.emit_load_constant(RDX_REGISTER, i64::from(b' '));
        assembler.emit_call(find_label);
        assembler.emit_pop(RSI_REGISTER);
        assembler.emit_pop(RCX_REGISTER);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_SIGN_CONDITION, bad_label);
        // The version starts with "HTTP/1.".
        assembler.emit_compare_constant(RCX_REGISTER, 7);
        assembler.emit_jump_if(LESS_CONDITION, bad_label);
        assembler.emit_load_address(RDI_REGISTER, version_offset);
        assembler.emit_load_constant(RCX_REGISTER, 7);
        assembler.emit_bytes(&[0xF3, 0xA6]); // repe cmpsb
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, bad_label);
        // The target starts with "/".
        assembler.emit_load_memory(RAX_REGISTER, SECOND_TEMPORARY_FIELD);
        assembler.emit_bytes(&[0x80, 0xBC, 0x03]); // cmp byte [rbx + rax + disp32], '/'
        assembler.emit_bytes(&(HEAD_BUFFER_FIELD + 1).to_le_bytes());
        assembler.emit_bytes(b"/");
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, bad_label);
        // The method is GET.
        assembler.emit_compare_memory_constant(SECOND_TEMPORARY_FIELD, 3);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, not_allowed_label);
        assembler.emit_load_effective(RSI_REGISTER, HEAD_BUFFER_FIELD);
        assembler.emit_load_address(RDI_REGISTER, get_offset);
        assembler.emit_load_constant(RCX_REGISTER, 3);
        assembler.emit_bytes(&[0xF3, 0xA6]); // repe cmpsb
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, not_allowed_label);
        // The path: the target up to "?".
        assembler.emit_load_effective(RDI_REGISTER, HEAD_BUFFER_FIELD + 1);
        assembler.emit_add_memory(RDI_REGISTER, SECOND_TEMPORARY_FIELD);
        assembler.emit_load_memory(RCX_REGISTER, THIRD_TEMPORARY_FIELD);
        assembler.emit_bytes(&[0x48, 0x2B, 0x8B]); // sub rcx, [rbx + disp32]
        assembler.emit_bytes(&SECOND_TEMPORARY_FIELD.to_le_bytes());
        assembler.emit_add_small(RCX_REGISTER, -1);
        assembler.emit_push(RDI_REGISTER);
        assembler.emit_push(RCX_REGISTER);
        assembler.emit_load_constant(RDX_REGISTER, i64::from(b'?'));
        assembler.emit_call(find_label);
        assembler.emit_pop(RDX_REGISTER);
        assembler.emit_pop(RSI_REGISTER);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(SIGN_CONDITION, path_label);
        assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RAX_REGISTER);
        assembler.place_label(path_label);
        assembler.emit_call(script_label);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, not_found_label);
        // The request is here: the script may take its time (rax, the
        // script's address, is kept across the system call).
        assembler.emit_push(RAX_REGISTER);
        assembler.emit_load_constant(RDI_REGISTER, 0);
        assembler.emit_load_constant(RAX_REGISTER, ALARM_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_pop(RAX_REGISTER);
        assembler.emit_store_constant(OUTPUT_MODE_FIELD, HTTP_OUTPUT);
        assembler.emit_call(run_label);
        assembler.emit_jump(finish_label);
        assembler.place_label(bad_label);
        self.emit_write_text(Some(CONNECTION_FD_FIELD), HTTP_BAD_REQUEST_TEXT.as_bytes());
        self.code_assembler.emit_jump(quiet_label);
        self.code_assembler.place_label(not_allowed_label);
        self.emit_write_text(Some(CONNECTION_FD_FIELD), HTTP_NOT_ALLOWED_TEXT.as_bytes());
        self.code_assembler.emit_jump(quiet_label);
        self.code_assembler.place_label(not_found_label);
        self.emit_write_text(Some(CONNECTION_FD_FIELD), HTTP_NOT_FOUND_TEXT.as_bytes());
        self.code_assembler.place_label(quiet_label);
        let exit_label = self.find_label(self.runtime_labels.exit_success);
        self.code_assembler.emit_jump(exit_label);
    }

    /// fastcgi_connection: FastCGI requests, each run in a child of its
    /// own, until the web server closes the connection or, without
    /// FCGI_KEEP_CONN, after the first answer.
    fn emit_fastcgi_connection(&mut self) {
        let label_set = self.server_labels();
        let (
            routine_label,
            read_label,
            discard_label,
            param_label,
            script_label,
            stdout_label,
            end_label,
            death_label,
            finish_label,
        ) = (
            label_set.fastcgi_connection,
            label_set.read_exact,
            label_set.discard_bytes,
            label_set.find_param,
            label_set.find_named_script,
            label_set.send_stdout,
            label_set.end_request,
            label_set.ask_parent_death,
            label_set.finish_request,
        );
        let seed_label = self.find_label(self.runtime_labels.seed_random);
        let exit_label = self.find_label(self.runtime_labels.exit_success);
        let method_name_offset = self.add_constant(b"REQUEST_METHOD");
        let script_name_offset = self.add_constant(b"SCRIPT_NAME");
        let get_offset = self.add_constant(b"GET");
        let not_allowed_offset = self.add_constant(CGI_NOT_ALLOWED_TEXT.as_bytes());
        let not_found_offset = self.add_constant(CGI_NOT_FOUND_TEXT.as_bytes());
        let failure_offset = self.add_constant(CGI_FAILURE_TEXT.as_bytes());
        let script_run_label = self.find_label(self.runtime_labels.run_script);
        let assembler = &mut self.code_assembler;
        let request_label = assembler.create_label();
        let record_label = assembler.create_label();
        let not_begin_label = assembler.create_label();
        let not_params_label = assembler.create_label();
        let not_stdin_label = assembler.create_label();
        let params_more_label = assembler.create_label();
        let begin_short_label = assembler.create_label();
        let run_label = assembler.create_label();
        let static_label = assembler.create_label();
        let after_label = assembler.create_label();
        let wait_label = assembler.create_label();
        let child_label = assembler.create_label();
        let method_wrong_label = assembler.create_label();
        let not_found_label = assembler.create_label();
        let fork_failed_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.place_label(request_label);
        // Each request on the connection must arrive within
        // READ_TIMEOUT_SECONDS, the wait for it included.
        assembler.emit_load_constant(RDI_REGISTER, READ_TIMEOUT_SECONDS as i64);
        assembler.emit_load_constant(RAX_REGISTER, ALARM_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_store_constant(REQUEST_BEGUN_FIELD, 0);
        assembler.emit_store_constant(PARAMS_DONE_FIELD, 0);
        assembler.emit_store_constant(PARAMS_LENGTH_FIELD, 0);
        // A record's header.
        assembler.place_label(record_label);
        assembler.emit_load_effective(RSI_REGISTER, RECORD_HEADER_FIELD);
        assembler.emit_load_constant(RDX_REGISTER, 8);
        assembler.emit_call(read_label);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, exit_label);
        assembler.emit_load_byte(RAX_REGISTER, RECORD_HEADER_FIELD);
        assembler.emit_compare_constant(RAX_REGISTER, 1);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, exit_label);
        assembler.emit_load_byte(RAX_REGISTER, RECORD_HEADER_FIELD + 1);
        assembler.emit_store_memory(RECORD_TYPE_FIELD, RAX_REGISTER);
        for (high_offset, target_field) in [(2, RECORD_ID_FIELD), (4, CONTENT_LENGTH_FIELD)] {
            assembler.emit_load_byte(RAX_REGISTER, RECORD_HEADER_FIELD + high_offset);
            assembler.emit_bytes(&[0xC1, 0xE0, 0x08]); // shl eax, 8
            assembler.emit_load_byte(RCX_REGISTER, RECORD_HEADER_FIELD + high_offset + 1);
            assembler.emit_bytes(&[0x09, 0xC8]); // or eax, ecx
            assembler.emit_store_memory(target_field, RAX_REGISTER);
        }
        assembler.emit_load_byte(RAX_REGISTER, RECORD_HEADER_FIELD + 6);
        assembler.emit_store_memory(PADDING_LENGTH_FIELD, RAX_REGISTER);
        // BEGIN_REQUEST, before a request began, with 3 bytes or more.
        assembler.emit_compare_memory_constant(RECORD_TYPE_FIELD, i32::from(FCGI_BEGIN_REQUEST));
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, not_begin_label);
        assembler.emit_compare_memory_constant(REQUEST_BEGUN_FIELD, 0);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, not_begin_label);
        assembler.emit_compare_memory_constant(CONTENT_LENGTH_FIELD, 3);
        assembler.emit_jump_if(LESS_CONDITION, not_begin_label);
        // Read at most 8 bytes of it; drop the rest and the padding.
        assembler.emit_load_memory(RDX_REGISTER, CONTENT_LENGTH_FIELD);
        assembler.emit_compare_constant(RDX_REGISTER, 8);
        assembler.emit_jump_if(LESS_EQUAL_CONDITION, begin_short_label);
        assembler.emit_load_constant(RDX_REGISTER, 8);
        assembler.place_label(begin_short_label);
        assembler.emit_push(RDX_REGISTER);
        assembler.emit_load_effective(RSI_REGISTER, SCRATCH_FIELD);
        assembler.emit_call(read_label);
        assembler.emit_pop(RCX_REGISTER);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, exit_label);
        assembler.emit_load_memory(RDX_REGISTER, CONTENT_LENGTH_FIELD);
        assembler.emit_register_operation(SUB_OPCODE, RDX_REGISTER, RCX_REGISTER);
        assembler.emit_add_memory(RDX_REGISTER, PADDING_LENGTH_FIELD);
        assembler.emit_call(discard_label);
        // The role must be the responder; FCGI_KEEP_CONN is kept.
        assembler.emit_load_byte(RAX_REGISTER, SCRATCH_FIELD);
        assembler.emit_compare_constant(RAX_REGISTER, 0);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, exit_label);
        assembler.emit_load_byte(RAX_REGISTER, SCRATCH_FIELD + 1);
        assembler.emit_compare_constant(RAX_REGISTER, i32::from(FCGI_RESPONDER));
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, exit_label);
        assembler.emit_load_byte(RAX_REGISTER, SCRATCH_FIELD + 2);
        assembler.emit_bytes(&[0x83, 0xE0, FCGI_KEEP_CONN]); // and eax, FCGI_KEEP_CONN
        assembler.emit_store_memory(KEEP_CONNECTION_FIELD, RAX_REGISTER);
        assembler.emit_store_constant(REQUEST_BEGUN_FIELD, 1);
        assembler.emit_load_memory(RAX_REGISTER, RECORD_ID_FIELD);
        assembler.emit_store_memory(REQUEST_ID_FIELD, RAX_REGISTER);
        assembler.emit_jump(record_label);
        // PARAMS of this request, until the empty one.
        assembler.place_label(not_begin_label);
        assembler.emit_compare_memory_constant(RECORD_TYPE_FIELD, i32::from(FCGI_PARAMS));
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, not_params_label);
        assembler.emit_compare_memory_constant(REQUEST_BEGUN_FIELD, 0);
        assembler.emit_jump_if(EQUAL_CONDITION, not_params_label);
        assembler.emit_compare_memory_constant(PARAMS_DONE_FIELD, 0);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, not_params_label);
        assembler.emit_load_memory(RAX_REGISTER, RECORD_ID_FIELD);
        assembler.emit_compare_memory(RAX_REGISTER, REQUEST_ID_FIELD);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, not_params_label);
        assembler.emit_compare_memory_constant(CONTENT_LENGTH_FIELD, 0);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, params_more_label);
        assembler.emit_store_constant(PARAMS_DONE_FIELD, 1);
        assembler.emit_load_memory(RDX_REGISTER, PADDING_LENGTH_FIELD);
        assembler.emit_call(discard_label);
        assembler.emit_jump(record_label);
        assembler.place_label(params_more_label);
        assembler.emit_load_memory(RAX_REGISTER, PARAMS_LENGTH_FIELD);
        assembler.emit_add_memory(RAX_REGISTER, CONTENT_LENGTH_FIELD);
        assembler.emit_compare_constant(RAX_REGISTER, MAX_PARAMS_SIZE as i32);
        assembler.emit_jump_if(0x7, exit_label); // ja: too many
        assembler.emit_load_effective(RSI_REGISTER, PARAMS_BUFFER_FIELD);
        assembler.emit_add_memory(RSI_REGISTER, PARAMS_LENGTH_FIELD);
        assembler.emit_load_memory(RDX_REGISTER, CONTENT_LENGTH_FIELD);
        assembler.emit_call(read_label);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, exit_label);
        assembler.emit_load_memory(RAX_REGISTER, CONTENT_LENGTH_FIELD);
        assembler.emit_add_into_memory(PARAMS_LENGTH_FIELD, RAX_REGISTER);
        assembler.emit_load_memory(RDX_REGISTER, PADDING_LENGTH_FIELD);
        assembler.emit_call(discard_label);
        assembler.emit_jump(record_label);
        // The empty STDIN of this request: run it.
        assembler.place_label(not_params_label);
        assembler.emit_compare_memory_constant(RECORD_TYPE_FIELD, i32::from(FCGI_STDIN));
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, not_stdin_label);
        assembler.emit_compare_memory_constant(REQUEST_BEGUN_FIELD, 0);
        assembler.emit_jump_if(EQUAL_CONDITION, not_stdin_label);
        assembler.emit_load_memory(RAX_REGISTER, RECORD_ID_FIELD);
        assembler.emit_compare_memory(RAX_REGISTER, REQUEST_ID_FIELD);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, not_stdin_label);
        assembler.emit_compare_memory_constant(CONTENT_LENGTH_FIELD, 0);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, not_stdin_label);
        assembler.emit_load_memory(RDX_REGISTER, PADDING_LENGTH_FIELD);
        assembler.emit_call(discard_label);
        assembler.emit_jump(run_label);
        // Anything else is skipped.
        assembler.place_label(not_stdin_label);
        assembler.emit_load_memory(RDX_REGISTER, CONTENT_LENGTH_FIELD);
        assembler.emit_add_memory(RDX_REGISTER, PADDING_LENGTH_FIELD);
        assembler.emit_call(discard_label);
        assembler.emit_jump(record_label);
        // The request: GET of a script nphp compiled.
        assembler.place_label(run_label);
        assembler.emit_load_constant(RDI_REGISTER, 0);
        assembler.emit_load_constant(RAX_REGISTER, ALARM_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_load_address(RDI_REGISTER, method_name_offset);
        assembler.emit_load_constant(RCX_REGISTER, 14);
        assembler.emit_call(param_label);
        assembler.emit_compare_constant(RDX_REGISTER, 3);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, method_wrong_label);
        assembler.emit_load_address(RDI_REGISTER, get_offset);
        assembler.emit_load_constant(RCX_REGISTER, 3);
        assembler.emit_bytes(&[0xF3, 0xA6]); // repe cmpsb
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, method_wrong_label);
        assembler.emit_load_address(RDI_REGISTER, script_name_offset);
        assembler.emit_load_constant(RCX_REGISTER, 11);
        assembler.emit_call(param_label);
        assembler.emit_call(script_label);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, not_found_label);
        assembler.emit_store_memory(SCRIPT_ADDRESS_FIELD, RAX_REGISTER);
        assembler.emit_load_constant(RAX_REGISTER, FORK_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, child_label);
        assembler.emit_jump_if(SIGN_CONDITION, fork_failed_label);
        assembler.emit_store_memory(CHILD_PID_FIELD, RAX_REGISTER);
        assembler.place_label(wait_label);
        assembler.emit_load_memory(RDI_REGISTER, CHILD_PID_FIELD);
        assembler.emit_load_constant(RSI_REGISTER, 0);
        assembler.emit_load_constant(RDX_REGISTER, 0);
        assembler.emit_load_extended_constant(R10_EXTENDED, 0);
        assembler.emit_load_constant(RAX_REGISTER, WAIT4_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_compare_constant(RAX_REGISTER, EINTR_ERROR);
        assembler.emit_jump_if(EQUAL_CONDITION, wait_label);
        assembler.emit_jump(after_label);
        // The request's child.
        assembler.place_label(child_label);
        assembler.emit_call(death_label);
        assembler.emit_call(seed_label);
        assembler.emit_store_constant(OUTPUT_MODE_FIELD, FASTCGI_OUTPUT);
        assembler.emit_load_memory(RAX_REGISTER, SCRIPT_ADDRESS_FIELD);
        assembler.emit_call(script_run_label);
        assembler.emit_jump(finish_label);
        // The answers with no script.
        assembler.place_label(method_wrong_label);
        assembler.emit_load_address(RSI_REGISTER, not_allowed_offset);
        assembler.emit_load_constant(RDX_REGISTER, CGI_NOT_ALLOWED_TEXT.len() as i64);
        assembler.emit_jump(static_label);
        assembler.place_label(not_found_label);
        assembler.emit_load_address(RSI_REGISTER, not_found_offset);
        assembler.emit_load_constant(RDX_REGISTER, CGI_NOT_FOUND_TEXT.len() as i64);
        assembler.emit_jump(static_label);
        assembler.place_label(fork_failed_label);
        assembler.emit_load_address(RSI_REGISTER, failure_offset);
        assembler.emit_load_constant(RDX_REGISTER, CGI_FAILURE_TEXT.len() as i64);
        assembler.place_label(static_label);
        assembler.emit_call(stdout_label);
        assembler.emit_call(end_label);
        // The next request on this connection, or the end.
        assembler.place_label(after_label);
        assembler.emit_compare_memory_constant(KEEP_CONNECTION_FIELD, 0);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, request_label);
        assembler.emit_jump(exit_label);
    }
}
