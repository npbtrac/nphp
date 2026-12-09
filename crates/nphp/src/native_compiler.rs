//! Compiler mode: turns a script's instructions
//! ([`crate::script_bytecode`]) into a Linux x86-64 program, written as a
//! static ELF file by nphp itself: no assembler, no linker, no libc. The
//! program runs with no nphp and no PHP installed, and behaves as
//! interpreter mode does: the same output, the same `rand()` (wyrand and
//! Lemire's method, seeded by `getrandom`), the same error messages and
//! exit codes.
//!
//! The program's file holds its headers, the runtime written in Rust
//! (`runtime/native_runtime.rs`, which `build.rs` builds), the code
//! written here, and the constant data; [`native_layout`] says where.
//!
//! The program's memory, all at `DATA_ADDRESS` and pointed to by rbx:
//! a few fixed fields, the web server's fields, the strings' heap state,
//! the 64 KiB output buffer, the server's buffers for a request, then the
//! slots: a 16-byte cell for each variable and temporary value, with its
//! type in the byte at [`CELL_TAG_OFFSET`] (no value yet: 0).
//!
//! With `--http` or `--fastcgi` the program is a web server instead
//! ([`native_server`]).

#[path = "native_server.rs"]
mod native_server;

use crate::native_layout::{
    CELL_SIZE, CELL_TAG_OFFSET, CODE_ADDRESS, DATA_ADDRESS, HEAP_STATE_FIELD, HEAP_STATE_SIZE,
    INTEGER_TAG, RUNTIME_ADDRESS, TEXT_TAG, UNSET_TAG,
};
use crate::request_protocol::find_script_name;
use crate::script_bytecode::{
    BytecodeProgram, CodeInstruction, InstructionPlace, ValueOperand, compile_bytecode,
};
use crate::script_error::{ErrorKind, ScriptError};
use crate::script_program::ScriptProgram;
use crate::x86_assembler::*;
use native_server::{
    HEAD_BUFFER_SIZE, PARAMS_BUFFER_SIZE, SERVER_FIELDS_END, ServedScript, ServerLabels,
};

/// The runtime every program carries, and its routines' addresses.
const RUNTIME_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/native_runtime.bin"));
mod native_runtime_symbols {
    #![allow(dead_code)]
    include!(concat!(env!("OUT_DIR"), "/native_runtime_symbols.rs"));
}
use native_runtime_symbols::NPHP_RELEASE_CELL_ADDRESS;

/// The most memory a program may have, so every address fits in 31 bits.
const MAX_DATA_SIZE: u64 = 0x3000_0000;
/// The largest file of code and constant data, below `DATA_ADDRESS`.
const MAX_CODE_SIZE: u64 = DATA_ADDRESS - CODE_ADDRESS;

const ELF_HEADER_SIZE: u32 = 64;
const PROGRAM_HEADER_SIZE: u32 = 56;
const PROGRAM_HEADER_COUNT: u32 = 3;
/// Where the runtime starts in the file; the code follows it, from
/// [`find_code_file_offset`].
const RUNTIME_FILE_OFFSET: u64 = RUNTIME_ADDRESS - CODE_ADDRESS;

/// The fixed fields of the program's memory, by offset.
const RANDOM_STATE_FIELD: u32 = 0;
const BUFFER_LENGTH_FIELD: u32 = 8;
const RANDOM_MINIMUM_FIELD: u32 = 16;
const RANDOM_LIMIT_FIELD: u32 = 24;
const RANDOM_THRESHOLD_FIELD: u32 = 32;
const RANDOM_HIGH_FIELD: u32 = 40;
const SAVED_SECOND_FIELD: u32 = 48;
const SAVED_THIRD_FIELD: u32 = 56;
const SAVED_FOURTH_FIELD: u32 = 64;
/// Set while an error is reported: writing the output may fail then.
const IN_ERROR_FIELD: u32 = 72;
/// 24 bytes, where a number is written in decimal, ending at
/// `NUMBER_FIELD + NUMBER_FIELD_SIZE`.
const NUMBER_FIELD: u32 = 80;
const NUMBER_FIELD_SIZE: u32 = 24;
const _: () = assert!(HEAP_STATE_FIELD >= SERVER_FIELDS_END);
const OUTPUT_BUFFER_FIELD: u32 = HEAP_STATE_FIELD + HEAP_STATE_SIZE;
const OUTPUT_BUFFER_SIZE: u32 = 64 * 1024;
/// Where the server reads an HTTP request's head.
const HEAD_BUFFER_FIELD: u32 = OUTPUT_BUFFER_FIELD + OUTPUT_BUFFER_SIZE;
/// Where the server keeps a FastCGI request's parameters.
const PARAMS_BUFFER_FIELD: u32 = HEAD_BUFFER_FIELD + HEAD_BUFFER_SIZE;
const SLOTS_FIELD: u32 = PARAMS_BUFFER_FIELD + PARAMS_BUFFER_SIZE;

/// Linux's system call numbers and error numbers.
const WRITE_SYSCALL: i64 = 1;
const SIGACTION_SYSCALL: i64 = 13;
const EXIT_GROUP_SYSCALL: i64 = 231;
const GETRANDOM_SYSCALL: i64 = 318;
const EINTR_ERROR: i32 = -4;
const EPIPE_ERROR: i32 = -32;
const SIGPIPE_SIGNAL: i64 = 13;

/// The exit code of a script that stops with an error, as interpreter
/// mode's.
const FAILURE_EXIT_CODE: i64 = 255;

/// Compiles `script_program` into the bytes of a Linux x86-64 program.
pub fn compile_native_program(script_program: &ScriptProgram) -> Result<Vec<u8>, ScriptError> {
    let bytecode_program = compile_bytecode(script_program);
    let variable_count = bytecode_program.variable_count;
    let data_size =
        u64::from(SLOTS_FIELD) + u64::from(CELL_SIZE) * u64::from(bytecode_program.slot_count);
    if data_size > MAX_DATA_SIZE {
        return Err(create_size_error(script_program));
    }
    let mut native_compiler = NativeCompiler {
        code_assembler: CodeAssembler::default(),
        constant_bytes: Vec::new(),
        script_program,
        variable_count,
        runtime_labels: RuntimeLabels::default(),
        server_labels: None,
        error_stub_items: Vec::new(),
    };
    native_compiler.create_runtime_labels();
    native_compiler.emit_entry_point();
    native_compiler.emit_runtime_routines();
    let block_labels: Vec<CodeLabel> = (0..bytecode_program.block_items.len())
        .map(|_| native_compiler.code_assembler.create_label())
        .collect();
    let served_items = find_served_scripts(script_program, &block_labels);
    native_compiler.emit_server_routines(&served_items);
    for (block_index, code_block) in bytecode_program.block_items.iter().enumerate() {
        native_compiler.emit_block(
            &bytecode_program,
            block_index,
            &code_block.instruction_items,
            &code_block.place_items,
            &block_labels,
        );
    }
    native_compiler.emit_error_stubs();
    let NativeCompiler {
        code_assembler,
        constant_bytes,
        ..
    } = native_compiler;
    let code_size = code_assembler.code_bytes.len() as u64;
    let code_file_offset = find_code_file_offset();
    let file_size = code_file_offset + code_size + constant_bytes.len() as u64;
    if file_size > MAX_CODE_SIZE {
        return Err(create_size_error(script_program));
    }
    let code_address = CODE_ADDRESS + code_file_offset;
    let constant_address = (code_address + code_size) as u32;
    let code_bytes = code_assembler.finish_code(code_address, constant_address);
    Ok(write_elf_file(&code_bytes, &constant_bytes, data_size))
}

/// Where the code written here starts in the file: after the runtime,
/// on 16 bytes.
fn find_code_file_offset() -> u64 {
    (RUNTIME_FILE_OFFSET + RUNTIME_BYTES.len() as u64).next_multiple_of(16)
}

/// The scripts the server runs: the compiled files in the first file's
/// folder whose names a request can give (`/name.php`, by the rules of
/// [`find_script_name`]), as interpreter mode's server finds them there.
fn find_served_scripts(
    script_program: &ScriptProgram,
    block_labels: &[CodeLabel],
) -> Vec<ServedScript> {
    let folder_prefix = |file_name: &str| match file_name.rfind('/') {
        Some(slash_offset) => file_name[..=slash_offset].to_string(),
        None => String::new(),
    };
    let main_folder = folder_prefix(&script_program.file_items[0].file_name);
    let mut served_items: Vec<ServedScript> = Vec::new();
    for (script_file, &block_label) in script_program.file_items.iter().zip(block_labels) {
        let Some(base_name) = script_file.file_name.strip_prefix(main_folder.as_str()) else {
            continue;
        };
        let request_path = format!("/{base_name}");
        let is_servable = find_script_name(request_path.as_bytes()).as_deref() == Some(base_name);
        let is_new = served_items
            .iter()
            .all(|served_script| served_script.request_path != request_path);
        if is_servable && is_new {
            served_items.push(ServedScript {
                request_path,
                block_label,
            });
        }
    }
    served_items
}

fn create_size_error(script_program: &ScriptProgram) -> ScriptError {
    ScriptError::create_error(
        ErrorKind::NotSupported,
        "a program this large (its code or memory would be over 768 MiB)",
        &script_program.file_items[0].file_name,
        0,
    )
}

/// The runtime's routines, written once into every program.
#[derive(Default)]
struct RuntimeLabels {
    entry_point: Option<CodeLabel>,
    first_block: Option<CodeLabel>,
    write_all: Option<CodeLabel>,
    flush_output: Option<CodeLabel>,
    write_output: Option<CodeLabel>,
    format_number: Option<CodeLabel>,
    echo_number: Option<CodeLabel>,
    produce_bits: Option<CodeLabel>,
    pick_number: Option<CodeLabel>,
    report_message: Option<CodeLabel>,
    report_sum: Option<CodeLabel>,
    exit_success: Option<CodeLabel>,
    exit_failure: Option<CodeLabel>,
    seed_random: Option<CodeLabel>,
}

/// An error found while the program runs: where its code goes, and what
/// it does.
struct ErrorStub {
    stub_label: CodeLabel,
    stub_kind: StubKind,
}

enum StubKind {
    /// Reports the message at this offset of the constant data.
    StaticMessage {
        message_offset: u32,
        message_length: u32,
    },
    /// An addition that overflowed: rax holds the wrapped sum, rcx the
    /// right side; the message's end is at this offset.
    SumOverflow {
        suffix_offset: u32,
        suffix_length: u32,
    },
}

struct NativeCompiler<'program> {
    code_assembler: CodeAssembler,
    /// Texts and messages, after the code in the file.
    constant_bytes: Vec<u8>,
    script_program: &'program ScriptProgram,
    variable_count: u32,
    runtime_labels: RuntimeLabels,
    server_labels: Option<ServerLabels>,
    error_stub_items: Vec<ErrorStub>,
}

impl NativeCompiler<'_> {
    fn create_runtime_labels(&mut self) {
        let code_assembler = &mut self.code_assembler;
        let runtime_labels = &mut self.runtime_labels;
        for label_field in [
            &mut runtime_labels.entry_point,
            &mut runtime_labels.write_all,
            &mut runtime_labels.flush_output,
            &mut runtime_labels.write_output,
            &mut runtime_labels.format_number,
            &mut runtime_labels.echo_number,
            &mut runtime_labels.produce_bits,
            &mut runtime_labels.pick_number,
            &mut runtime_labels.report_message,
            &mut runtime_labels.report_sum,
            &mut runtime_labels.exit_success,
            &mut runtime_labels.exit_failure,
            &mut runtime_labels.seed_random,
        ] {
            *label_field = Some(code_assembler.create_label());
        }
        self.server_labels = Some(ServerLabels::create_labels(code_assembler));
    }

    fn find_label(&self, label_field: Option<CodeLabel>) -> CodeLabel {
        label_field.expect("runtime labels are created first")
    }

    /// Adds bytes to the constant data; gives their offset.
    fn add_constant(&mut self, constant_bytes: &[u8]) -> u32 {
        let constant_offset = self.constant_bytes.len() as u32;
        self.constant_bytes.extend_from_slice(constant_bytes);
        constant_offset
    }

    /// The program starts here: rbx = its memory, SIGPIPE ignored (a
    /// closed pipe ends the program quietly, as in interpreter mode). With
    /// arguments it is a web server; with none, `rand()` is seeded, the
    /// script run, its output written, exit 0.
    fn emit_entry_point(&mut self) {
        let entry_label = self.find_label(self.runtime_labels.entry_point);
        let seed_label = self.find_label(self.runtime_labels.seed_random);
        let server_label = self.server_labels().server_main;
        // The script's first block is labeled later; call through a jump.
        let script_label = self.code_assembler.create_label();
        self.runtime_labels.first_block = Some(script_label);
        // rt_sigaction(SIGPIPE, {SIG_IGN}, NULL, 8).
        let action_offset = self.add_constant(&[
            1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0,
        ]);
        let flush_label = self.find_label(self.runtime_labels.flush_output);
        let exit_label = self.find_label(self.runtime_labels.exit_success);
        let assembler = &mut self.code_assembler;
        assembler.place_label(entry_label);
        assembler.emit_load_constant(RBX_REGISTER, DATA_ADDRESS as i64);
        assembler.emit_load_constant(RAX_REGISTER, SIGACTION_SYSCALL);
        assembler.emit_load_constant(RDI_REGISTER, SIGPIPE_SIGNAL);
        assembler.emit_load_address(RSI_REGISTER, action_offset);
        assembler.emit_load_constant(RDX_REGISTER, 0);
        assembler.emit_bytes(&[0x41, 0xBA, 8, 0, 0, 0]); // mov r10d, 8
        assembler.emit_syscall();
        // argc, at the top of the stack.
        assembler.emit_bytes(&[0x48, 0x83, 0x3C, 0x24, 0x01]); // cmp qword [rsp], 1
        assembler.emit_jump_if(0xF, server_label); // jg
        assembler.emit_call(seed_label);
        assembler.emit_call(script_label);
        assembler.emit_call(flush_label);
        assembler.emit_jump(exit_label);
    }

    /// seed_random(): getrandom(&state, 8, 0); if it fails, the clock
    /// (rdtsc).
    fn emit_seed_random(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.seed_random);
        let assembler = &mut self.code_assembler;
        let seeded_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.emit_load_constant(RAX_REGISTER, GETRANDOM_SYSCALL);
        assembler.emit_load_effective(RDI_REGISTER, RANDOM_STATE_FIELD);
        assembler.emit_load_constant(RSI_REGISTER, 8);
        assembler.emit_load_constant(RDX_REGISTER, 0);
        assembler.emit_syscall();
        assembler.emit_compare_constant(RAX_REGISTER, 8);
        assembler.emit_jump_if(EQUAL_CONDITION, seeded_label);
        assembler.emit_bytes(&[0x0F, 0x31]); // rdtsc
        assembler.emit_bytes(&[0x48, 0xC1, 0xE2, 0x20]); // shl rdx, 32
        assembler.emit_bytes(&[0x48, 0x09, 0xD0]); // or rax, rdx
        assembler.emit_store_memory(RANDOM_STATE_FIELD, RAX_REGISTER);
        assembler.place_label(seeded_label);
        assembler.emit_return();
    }

    fn emit_runtime_routines(&mut self) {
        self.emit_exit_routines();
        self.emit_seed_random();
        self.emit_write_all();
        self.emit_flush_output();
        self.emit_write_output();
        self.emit_format_number();
        self.emit_echo_number();
        self.emit_produce_bits();
        self.emit_pick_number();
        self.emit_report_message();
        self.emit_report_sum();
    }

    fn emit_exit_routines(&mut self) {
        let success_label = self.find_label(self.runtime_labels.exit_success);
        let failure_label = self.find_label(self.runtime_labels.exit_failure);
        let assembler = &mut self.code_assembler;
        for (exit_label, exit_code) in [(success_label, 0), (failure_label, FAILURE_EXIT_CODE)] {
            assembler.place_label(exit_label);
            assembler.emit_load_constant(RAX_REGISTER, EXIT_GROUP_SYSCALL);
            assembler.emit_load_constant(RDI_REGISTER, exit_code);
            assembler.emit_syscall();
        }
    }

    /// write_all(rdi = fd, rsi = bytes, rdx = length): writes them all.
    /// A closed pipe on the output ends the program with 0, as interpreter
    /// mode does; another failure says so and exits with 255. While an
    /// error is reported, a failure just gives up.
    fn emit_write_all(&mut self) {
        let message_text = b"nphp: cannot write the output\n";
        let message_offset = self.add_constant(message_text);
        let routine_label = self.find_label(self.runtime_labels.write_all);
        let success_label = self.find_label(self.runtime_labels.exit_success);
        let failure_label = self.find_label(self.runtime_labels.exit_failure);
        let assembler = &mut self.code_assembler;
        let loop_label = assembler.create_label();
        let done_label = assembler.create_label();
        let failed_label = assembler.create_label();
        let other_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.place_label(loop_label);
        assembler.emit_register_operation(TEST_OPCODE, RDX_REGISTER, RDX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, done_label);
        assembler.emit_load_constant(RAX_REGISTER, WRITE_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_compare_constant(RAX_REGISTER, EINTR_ERROR);
        assembler.emit_jump_if(EQUAL_CONDITION, loop_label);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(SIGN_CONDITION, failed_label);
        assembler.emit_register_operation(ADD_OPCODE, RSI_REGISTER, RAX_REGISTER);
        assembler.emit_register_operation(SUB_OPCODE, RDX_REGISTER, RAX_REGISTER);
        assembler.emit_jump(loop_label);
        assembler.place_label(done_label);
        assembler.emit_return();
        assembler.place_label(failed_label);
        assembler.emit_compare_byte_zero(IN_ERROR_FIELD);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, done_label);
        assembler.emit_compare_constant(RDI_REGISTER, 1);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, failure_label);
        assembler.emit_compare_constant(RAX_REGISTER, EPIPE_ERROR);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
        assembler.emit_jump(success_label);
        assembler.place_label(other_label);
        assembler.emit_load_constant(RAX_REGISTER, WRITE_SYSCALL);
        assembler.emit_load_constant(RDI_REGISTER, 2);
        assembler.emit_load_address(RSI_REGISTER, message_offset);
        assembler.emit_load_constant(RDX_REGISTER, message_text.len() as i64);
        assembler.emit_syscall();
        assembler.emit_jump(failure_label);
    }

    /// flush_output(): writes the buffer (to stdout, or to the request's
    /// connection) and empties it.
    fn emit_flush_output(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.flush_output);
        let output_label = self.server_labels().output_bytes;
        let assembler = &mut self.code_assembler;
        assembler.place_label(routine_label);
        assembler.emit_load_effective(RSI_REGISTER, OUTPUT_BUFFER_FIELD);
        assembler.emit_load_memory(RDX_REGISTER, BUFFER_LENGTH_FIELD);
        assembler.emit_call(output_label);
        assembler.emit_store_constant(BUFFER_LENGTH_FIELD, 0);
        assembler.emit_return();
    }

    /// write_output(rsi = bytes, rdx = length): adds them to the buffer,
    /// writing the buffer first when they don't fit, and writing them
    /// directly when they are larger than the buffer.
    fn emit_write_output(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.write_output);
        let flush_label = self.find_label(self.runtime_labels.flush_output);
        let output_label = self.server_labels().output_bytes;
        let assembler = &mut self.code_assembler;
        let copy_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.emit_load_memory(RAX_REGISTER, BUFFER_LENGTH_FIELD);
        assembler.emit_register_operation(ADD_OPCODE, RAX_REGISTER, RDX_REGISTER);
        assembler.emit_compare_constant(RAX_REGISTER, OUTPUT_BUFFER_SIZE as i32);
        assembler.emit_jump_if(BELOW_EQUAL_CONDITION, copy_label);
        assembler.emit_push(RSI_REGISTER);
        assembler.emit_push(RDX_REGISTER);
        assembler.emit_call(flush_label);
        assembler.emit_pop(RDX_REGISTER);
        assembler.emit_pop(RSI_REGISTER);
        assembler.emit_compare_constant(RDX_REGISTER, OUTPUT_BUFFER_SIZE as i32);
        assembler.emit_jump_if(BELOW_EQUAL_CONDITION, copy_label);
        assembler.emit_jump(output_label);
        assembler.place_label(copy_label);
        assembler.emit_load_effective(RDI_REGISTER, OUTPUT_BUFFER_FIELD);
        assembler.emit_add_memory(RDI_REGISTER, BUFFER_LENGTH_FIELD);
        assembler.emit_register_operation(MOV_OPCODE, RCX_REGISTER, RDX_REGISTER);
        assembler.emit_bytes(&[0xF3, 0xA4]); // rep movsb
        assembler.emit_add_into_memory(BUFFER_LENGTH_FIELD, RDX_REGISTER);
        assembler.emit_return();
    }

    /// format_number(rdi = value): writes it in decimal; gives rsi = the
    /// text, rdx = its length.
    fn emit_format_number(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.format_number);
        let number_end = NUMBER_FIELD + NUMBER_FIELD_SIZE;
        let assembler = &mut self.code_assembler;
        let positive_label = assembler.create_label();
        let digit_label = assembler.create_label();
        let end_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RDI_REGISTER);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_SIGN_CONDITION, positive_label);
        assembler.emit_negate(RAX_REGISTER);
        assembler.place_label(positive_label);
        assembler.emit_load_effective(RSI_REGISTER, number_end);
        assembler.emit_load_constant(RCX_REGISTER, 10);
        assembler.place_label(digit_label);
        assembler.emit_bytes(&[0x31, 0xD2]); // xor edx, edx
        assembler.emit_divide(RCX_REGISTER);
        assembler.emit_bytes(&[0x80, 0xC2, b'0']); // add dl, '0'
        assembler.emit_bytes(&[0x48, 0xFF, 0xCE]); // dec rsi
        assembler.emit_bytes(&[0x88, 0x16]); // mov [rsi], dl
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, digit_label);
        assembler.emit_register_operation(TEST_OPCODE, RDI_REGISTER, RDI_REGISTER);
        assembler.emit_jump_if(NOT_SIGN_CONDITION, end_label);
        assembler.emit_bytes(&[0x48, 0xFF, 0xCE]); // dec rsi
        assembler.emit_bytes(&[0xC6, 0x06, b'-']); // mov byte [rsi], '-'
        assembler.place_label(end_label);
        assembler.emit_load_effective(RDX_REGISTER, number_end);
        assembler.emit_register_operation(SUB_OPCODE, RDX_REGISTER, RSI_REGISTER);
        assembler.emit_return();
    }

    /// echo_number(rdi = value).
    fn emit_echo_number(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.echo_number);
        let format_label = self.find_label(self.runtime_labels.format_number);
        let write_label = self.find_label(self.runtime_labels.write_output);
        let assembler = &mut self.code_assembler;
        assembler.place_label(routine_label);
        assembler.emit_call(format_label);
        assembler.emit_jump(write_label);
    }

    /// produce_bits(): 64 random bits in rax (wyrand, as interpreter
    /// mode's); uses rcx and rdx.
    fn emit_produce_bits(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.produce_bits);
        let assembler = &mut self.code_assembler;
        assembler.place_label(routine_label);
        assembler.emit_load_constant(RAX_REGISTER, 0xA076_1D64_78BD_642F_u64 as i64);
        assembler.emit_add_memory(RAX_REGISTER, RANDOM_STATE_FIELD);
        assembler.emit_store_memory(RANDOM_STATE_FIELD, RAX_REGISTER);
        assembler.emit_load_constant(RCX_REGISTER, 0xE703_7ED1_A0B4_28DB_u64 as i64);
        assembler.emit_register_operation(XOR_OPCODE, RCX_REGISTER, RAX_REGISTER);
        assembler.emit_multiply(RCX_REGISTER);
        assembler.emit_register_operation(XOR_OPCODE, RAX_REGISTER, RDX_REGISTER);
        assembler.emit_return();
    }

    /// pick_number(rdi = min, rsi = max): rax = rand(min, max), as
    /// interpreter mode's (Lemire's method).
    fn emit_pick_number(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.pick_number);
        let bits_label = self.find_label(self.runtime_labels.produce_bits);
        let assembler = &mut self.code_assembler;
        let ordered_label = assembler.create_label();
        let range_label = assembler.create_label();
        let check_label = assembler.create_label();
        let done_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.emit_register_operation(CMP_OPCODE, RDI_REGISTER, RSI_REGISTER);
        assembler.emit_jump_if(LESS_EQUAL_CONDITION, ordered_label);
        assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RDI_REGISTER);
        assembler.emit_register_operation(MOV_OPCODE, RDI_REGISTER, RSI_REGISTER);
        assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RAX_REGISTER);
        assembler.place_label(ordered_label);
        assembler.emit_store_memory(RANDOM_MINIMUM_FIELD, RDI_REGISTER);
        assembler.emit_register_operation(SUB_OPCODE, RSI_REGISTER, RDI_REGISTER);
        assembler.emit_compare_constant(RSI_REGISTER, -1);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, range_label);
        // Every 64-bit number: the bits as they are.
        assembler.emit_jump(bits_label);
        assembler.place_label(range_label);
        assembler.emit_add_small(RSI_REGISTER, 1);
        assembler.emit_store_memory(RANDOM_LIMIT_FIELD, RSI_REGISTER);
        assembler.emit_call(bits_label);
        assembler.emit_load_memory(RCX_REGISTER, RANDOM_LIMIT_FIELD);
        assembler.emit_multiply(RCX_REGISTER);
        assembler.emit_register_operation(CMP_OPCODE, RAX_REGISTER, RCX_REGISTER);
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, done_label);
        // The threshold, (-limit) % limit; below it, pick again.
        assembler.emit_store_memory(RANDOM_HIGH_FIELD, RDX_REGISTER);
        assembler.emit_store_memory(SAVED_SECOND_FIELD, RAX_REGISTER);
        assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RCX_REGISTER);
        assembler.emit_negate(RAX_REGISTER);
        assembler.emit_bytes(&[0x31, 0xD2]); // xor edx, edx
        assembler.emit_divide(RCX_REGISTER);
        assembler.emit_store_memory(RANDOM_THRESHOLD_FIELD, RDX_REGISTER);
        assembler.emit_load_memory(RAX_REGISTER, SAVED_SECOND_FIELD);
        assembler.emit_load_memory(RDX_REGISTER, RANDOM_HIGH_FIELD);
        assembler.place_label(check_label);
        assembler.emit_compare_memory(RAX_REGISTER, RANDOM_THRESHOLD_FIELD);
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, done_label);
        assembler.emit_call(bits_label);
        assembler.emit_load_memory(RCX_REGISTER, RANDOM_LIMIT_FIELD);
        assembler.emit_multiply(RCX_REGISTER);
        assembler.emit_jump(check_label);
        assembler.place_label(done_label);
        assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RDX_REGISTER);
        assembler.emit_add_memory(RAX_REGISTER, RANDOM_MINIMUM_FIELD);
        assembler.emit_return();
    }

    /// Starts an error report: marks it, writes what the script printed
    /// (or, in a request, the 500 answer).
    fn emit_error_start(&mut self) {
        let error_label = self.server_labels().start_error_output;
        self.code_assembler.emit_call(error_label);
    }

    /// report_message(rsi = message, rdx = length): the output, the
    /// message on stderr, exit 255.
    fn emit_report_message(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.report_message);
        let write_label = self.find_label(self.runtime_labels.write_all);
        let failure_label = self.find_label(self.runtime_labels.exit_failure);
        self.code_assembler.place_label(routine_label);
        self.code_assembler
            .emit_store_memory(SAVED_SECOND_FIELD, RSI_REGISTER);
        self.code_assembler
            .emit_store_memory(SAVED_THIRD_FIELD, RDX_REGISTER);
        self.emit_error_start();
        let assembler = &mut self.code_assembler;
        assembler.emit_load_constant(RDI_REGISTER, 2);
        assembler.emit_load_memory(RSI_REGISTER, SAVED_SECOND_FIELD);
        assembler.emit_load_memory(RDX_REGISTER, SAVED_THIRD_FIELD);
        assembler.emit_call(write_label);
        assembler.emit_jump(failure_label);
    }

    /// report_sum(rdi = left, rsi = right, rdx = the message's end,
    /// rcx = its length): "the sum left + right" and the end.
    fn emit_report_sum(&mut self) {
        let start_text = b"nphp: error: the sum ";
        let start_offset = self.add_constant(start_text);
        let plus_offset = self.add_constant(b" + ");
        let routine_label = self.find_label(self.runtime_labels.report_sum);
        let write_label = self.find_label(self.runtime_labels.write_all);
        let format_label = self.find_label(self.runtime_labels.format_number);
        let failure_label = self.find_label(self.runtime_labels.exit_failure);
        let assembler = &mut self.code_assembler;
        assembler.place_label(routine_label);
        assembler.emit_store_memory(RANDOM_MINIMUM_FIELD, RDI_REGISTER);
        assembler.emit_store_memory(SAVED_SECOND_FIELD, RSI_REGISTER);
        assembler.emit_store_memory(SAVED_THIRD_FIELD, RDX_REGISTER);
        assembler.emit_store_memory(SAVED_FOURTH_FIELD, RCX_REGISTER);
        self.emit_error_start();
        let assembler = &mut self.code_assembler;
        let write_piece = |assembler: &mut CodeAssembler, text_offset: u32, text_length: usize| {
            assembler.emit_load_constant(RDI_REGISTER, 2);
            assembler.emit_load_address(RSI_REGISTER, text_offset);
            assembler.emit_load_constant(RDX_REGISTER, text_length as i64);
            assembler.emit_call(write_label);
        };
        let write_number = |assembler: &mut CodeAssembler, number_field: u32| {
            assembler.emit_load_memory(RDI_REGISTER, number_field);
            assembler.emit_call(format_label);
            assembler.emit_load_constant(RDI_REGISTER, 2);
            assembler.emit_call(write_label);
        };
        write_piece(assembler, start_offset, start_text.len());
        write_number(assembler, RANDOM_MINIMUM_FIELD);
        write_piece(assembler, plus_offset, 3);
        write_number(assembler, SAVED_SECOND_FIELD);
        assembler.emit_load_constant(RDI_REGISTER, 2);
        assembler.emit_load_memory(RSI_REGISTER, SAVED_THIRD_FIELD);
        assembler.emit_load_memory(RDX_REGISTER, SAVED_FOURTH_FIELD);
        assembler.emit_call(write_label);
        assembler.emit_jump(failure_label);
    }

    /// One file's code: a routine that `include` calls.
    fn emit_block(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        instruction_items: &[CodeInstruction],
        place_items: &[InstructionPlace],
        block_labels: &[CodeLabel],
    ) {
        if block_index == 0 {
            let script_label = self.find_label(self.runtime_labels.first_block);
            self.code_assembler.place_label(script_label);
        }
        self.code_assembler.place_label(block_labels[block_index]);
        let instruction_labels: Vec<CodeLabel> = (0..=instruction_items.len())
            .map(|_| self.code_assembler.create_label())
            .collect();
        for (instruction_index, (&code_instruction, &instruction_place)) in
            instruction_items.iter().zip(place_items).enumerate()
        {
            self.code_assembler
                .place_label(instruction_labels[instruction_index]);
            self.emit_instruction(
                bytecode_program,
                block_index,
                code_instruction,
                instruction_place,
                &instruction_labels,
                block_labels,
            );
        }
        self.code_assembler
            .place_label(instruction_labels[instruction_items.len()]);
        self.code_assembler.emit_return();
    }

    fn emit_instruction(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        code_instruction: CodeInstruction,
        instruction_place: InstructionPlace,
        instruction_labels: &[CodeLabel],
        block_labels: &[CodeLabel],
    ) {
        let operand_lines = instruction_place.operand_lines;
        match code_instruction {
            CodeInstruction::PrintText { text_index } => {
                let text_bytes = &bytecode_program.text_items[text_index as usize];
                let text_offset = self.add_constant(text_bytes);
                let write_label = self.find_label(self.runtime_labels.write_output);
                let assembler = &mut self.code_assembler;
                assembler.emit_load_address(RSI_REGISTER, text_offset);
                assembler.emit_load_constant(RDX_REGISTER, text_bytes.len() as i64);
                assembler.emit_call(write_label);
            }
            CodeInstruction::EchoValue { echo_operand } => {
                self.emit_load_operand(RDI_REGISTER, echo_operand, block_index, operand_lines[0]);
                let echo_label = self.find_label(self.runtime_labels.echo_number);
                self.code_assembler.emit_call(echo_label);
            }
            CodeInstruction::CopyValue {
                target_slot,
                source_operand,
            } => {
                self.emit_load_operand(RAX_REGISTER, source_operand, block_index, operand_lines[0]);
                self.emit_store_slot(target_slot, RAX_REGISTER);
            }
            CodeInstruction::AddValues {
                target_slot,
                left_operand,
                right_operand,
            } => {
                self.emit_load_operand(RAX_REGISTER, left_operand, block_index, operand_lines[0]);
                self.emit_load_operand(RCX_REGISTER, right_operand, block_index, operand_lines[1]);
                self.code_assembler
                    .emit_register_operation(ADD_OPCODE, RAX_REGISTER, RCX_REGISTER);
                let message_text =
                    self.create_message(block_index, "the sum", instruction_place.instruction_line);
                let suffix_text = message_text
                    .strip_prefix("nphp: error: the sum")
                    .expect("the message starts so")
                    .to_string();
                let suffix_text = format!(" is too large for a 64-bit whole number{suffix_text}");
                let suffix_offset = self.add_constant(suffix_text.as_bytes());
                let stub_label = self.add_error_stub(StubKind::SumOverflow {
                    suffix_offset,
                    suffix_length: suffix_text.len() as u32,
                });
                self.code_assembler
                    .emit_jump_if(OVERFLOW_CONDITION, stub_label);
                self.emit_store_slot(target_slot, RAX_REGISTER);
            }
            CodeInstruction::IncrementSlot { variable_slot } => {
                self.emit_increment(
                    block_index,
                    variable_slot,
                    instruction_place.instruction_line,
                );
            }
            CodeInstruction::IncrementInto {
                target_slot,
                variable_slot,
            } => {
                self.emit_increment(
                    block_index,
                    variable_slot,
                    instruction_place.instruction_line,
                );
                // rax still holds the value before the increment.
                self.emit_store_slot(target_slot, RAX_REGISTER);
            }
            CodeInstruction::RandomInto {
                target_slot,
                minimum_operand,
                maximum_operand,
            } => {
                self.emit_load_operand(
                    RDI_REGISTER,
                    minimum_operand,
                    block_index,
                    operand_lines[0],
                );
                self.emit_load_operand(
                    RSI_REGISTER,
                    maximum_operand,
                    block_index,
                    operand_lines[1],
                );
                let pick_label = self.find_label(self.runtime_labels.pick_number);
                self.code_assembler.emit_call(pick_label);
                self.emit_store_slot(target_slot, RAX_REGISTER);
            }
            CodeInstruction::IncludeFile { file_index } => {
                self.code_assembler
                    .emit_call(block_labels[file_index as usize]);
            }
            CodeInstruction::JumpTo { target_index } => {
                self.code_assembler
                    .emit_jump(instruction_labels[target_index as usize]);
            }
            CodeInstruction::JumpIfLess {
                left_operand,
                right_operand,
                target_index,
            } => {
                self.emit_load_operand(RAX_REGISTER, left_operand, block_index, operand_lines[0]);
                match right_operand {
                    ValueOperand::ConstantValue(constant_value)
                        if i32::try_from(constant_value).is_ok() =>
                    {
                        self.code_assembler
                            .emit_compare_constant(RAX_REGISTER, constant_value as i32);
                    }
                    _ => {
                        self.emit_load_operand(
                            RCX_REGISTER,
                            right_operand,
                            block_index,
                            operand_lines[1],
                        );
                        self.code_assembler.emit_register_operation(
                            CMP_OPCODE,
                            RAX_REGISTER,
                            RCX_REGISTER,
                        );
                    }
                }
                self.code_assembler
                    .emit_jump_if(LESS_CONDITION, instruction_labels[target_index as usize]);
            }
        }
    }

    /// `$name++`: rax = the value before, the variable one more.
    fn emit_increment(&mut self, block_index: usize, variable_slot: u32, line_number: u32) {
        self.emit_variable_check(variable_slot, block_index, line_number);
        let variable_name = &self.script_program.variable_names[variable_slot as usize];
        let message_text = self.create_message(
            block_index,
            &format!("${variable_name}++ is too large for a 64-bit whole number"),
            line_number,
        );
        let stub_label = self.add_static_stub(&message_text);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_memory(RAX_REGISTER, find_cell_field(variable_slot));
        assembler.emit_register_operation(MOV_OPCODE, RCX_REGISTER, RAX_REGISTER);
        assembler.emit_add_small(RCX_REGISTER, 1);
        assembler.emit_jump_if(OVERFLOW_CONDITION, stub_label);
        // The variable holds a whole number already: its type stays.
        assembler.emit_store_memory(find_cell_field(variable_slot), RCX_REGISTER);
    }

    /// Loads an operand; a variable with no value stops the program with
    /// interpreter mode's message.
    fn emit_load_operand(
        &mut self,
        register_code: RegisterCode,
        value_operand: ValueOperand,
        block_index: usize,
        line_number: u32,
    ) {
        match value_operand {
            ValueOperand::ConstantValue(constant_value) => {
                self.code_assembler
                    .emit_load_constant(register_code, constant_value);
            }
            ValueOperand::SlotValue(slot_index) => {
                if slot_index < self.variable_count {
                    self.emit_variable_check(slot_index, block_index, line_number);
                }
                self.code_assembler
                    .emit_load_memory(register_code, find_cell_field(slot_index));
            }
        }
    }

    fn emit_variable_check(&mut self, variable_slot: u32, block_index: usize, line_number: u32) {
        let variable_name = &self.script_program.variable_names[variable_slot as usize];
        let message_text = self.create_message(
            block_index,
            &format!("the variable ${variable_name} is read before it has a value"),
            line_number,
        );
        let stub_label = self.add_static_stub(&message_text);
        const _: () = assert!(UNSET_TAG == 0);
        self.code_assembler
            .emit_compare_byte_zero(find_tag_field(variable_slot));
        self.code_assembler
            .emit_jump_if(EQUAL_CONDITION, stub_label);
    }

    /// Stores the whole number in `register_code` (not rcx) in a slot. A
    /// variable may hold a string, which it lets go of first.
    fn emit_store_slot(&mut self, slot_index: u32, register_code: RegisterCode) {
        if slot_index < self.variable_count {
            let release_label = self.code_assembler.create_label();
            let store_label = self.code_assembler.create_label();
            let assembler = &mut self.code_assembler;
            assembler.emit_compare_byte(find_tag_field(slot_index), TEXT_TAG);
            assembler.emit_jump_if(EQUAL_CONDITION, release_label);
            assembler.place_label(store_label);
            assembler.emit_store_memory(find_cell_field(slot_index), register_code);
            assembler.emit_store_byte(find_tag_field(slot_index), INTEGER_TAG);
            // Out of the way of the code that runs: let go of the string,
            // keeping the value to store.
            let after_label = assembler.create_label();
            assembler.emit_jump(after_label);
            assembler.place_label(release_label);
            assembler.emit_push(register_code);
            assembler.emit_push(register_code);
            assembler.emit_load_effective(RDI_REGISTER, find_cell_field(slot_index));
            assembler.emit_call_address(NPHP_RELEASE_CELL_ADDRESS);
            assembler.emit_pop(register_code);
            assembler.emit_pop(register_code);
            assembler.emit_jump(store_label);
            assembler.place_label(after_label);
        } else {
            // A temporary value only ever holds whole numbers.
            let assembler = &mut self.code_assembler;
            assembler.emit_store_memory(find_cell_field(slot_index), register_code);
            assembler.emit_store_byte(find_tag_field(slot_index), INTEGER_TAG);
        }
    }

    /// Interpreter mode's message for a run-time error, with its newline.
    fn create_message(&self, block_index: usize, error_message: &str, line_number: u32) -> String {
        let script_error = ScriptError::create_error(
            ErrorKind::RunFailure,
            error_message,
            &self.script_program.file_items[block_index].file_name,
            line_number,
        );
        format!("{script_error}\n")
    }

    fn add_static_stub(&mut self, message_text: &str) -> CodeLabel {
        let message_offset = self.add_constant(message_text.as_bytes());
        self.add_error_stub(StubKind::StaticMessage {
            message_offset,
            message_length: message_text.len() as u32,
        })
    }

    fn add_error_stub(&mut self, stub_kind: StubKind) -> CodeLabel {
        let stub_label = self.code_assembler.create_label();
        self.error_stub_items.push(ErrorStub {
            stub_label,
            stub_kind,
        });
        stub_label
    }

    /// The code of every error, after all the files' code, out of the way
    /// of the code that runs.
    fn emit_error_stubs(&mut self) {
        let message_label = self.find_label(self.runtime_labels.report_message);
        let sum_label = self.find_label(self.runtime_labels.report_sum);
        for error_stub in std::mem::take(&mut self.error_stub_items) {
            let assembler = &mut self.code_assembler;
            assembler.place_label(error_stub.stub_label);
            match error_stub.stub_kind {
                StubKind::StaticMessage {
                    message_offset,
                    message_length,
                } => {
                    assembler.emit_load_address(RSI_REGISTER, message_offset);
                    assembler.emit_load_constant(RDX_REGISTER, i64::from(message_length));
                    assembler.emit_jump(message_label);
                }
                StubKind::SumOverflow {
                    suffix_offset,
                    suffix_length,
                } => {
                    // left = the wrapped sum - right.
                    assembler.emit_register_operation(SUB_OPCODE, RAX_REGISTER, RCX_REGISTER);
                    assembler.emit_register_operation(MOV_OPCODE, RDI_REGISTER, RAX_REGISTER);
                    assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RCX_REGISTER);
                    assembler.emit_load_address(RDX_REGISTER, suffix_offset);
                    assembler.emit_load_constant(RCX_REGISTER, i64::from(suffix_length));
                    assembler.emit_jump(sum_label);
                }
            }
        }
    }
}

/// Where a slot's 16-byte cell is in the program's memory.
fn find_cell_field(slot_index: u32) -> u32 {
    SLOTS_FIELD + CELL_SIZE * slot_index
}

/// Where a slot's type byte is.
fn find_tag_field(slot_index: u32) -> u32 {
    find_cell_field(slot_index) + CELL_TAG_OFFSET
}

/// The ELF file: its header, three program headers (the runtime, code
/// and constant data, read and run; the memory, read and write, all
/// zeros; a stack that can't run code), the runtime, the code, the
/// constant data.
fn write_elf_file(code_bytes: &[u8], constant_bytes: &[u8], data_size: u64) -> Vec<u8> {
    let code_file_offset = find_code_file_offset();
    let file_size = code_file_offset + code_bytes.len() as u64 + constant_bytes.len() as u64;
    let mut file_bytes = Vec::with_capacity(file_size as usize);
    // e_ident: magic, 64-bit, little-endian, version 1, System V.
    file_bytes.extend_from_slice(&[0x7F, b'E', b'L', b'F', 2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    file_bytes.extend_from_slice(&2u16.to_le_bytes()); // e_type: an executable
    file_bytes.extend_from_slice(&0x3Eu16.to_le_bytes()); // e_machine: x86-64
    file_bytes.extend_from_slice(&1u32.to_le_bytes()); // e_version
    // The code starts with the entry point.
    let entry_address = CODE_ADDRESS + code_file_offset;
    file_bytes.extend_from_slice(&entry_address.to_le_bytes()); // e_entry
    file_bytes.extend_from_slice(&u64::from(ELF_HEADER_SIZE).to_le_bytes()); // e_phoff
    file_bytes.extend_from_slice(&0u64.to_le_bytes()); // e_shoff
    file_bytes.extend_from_slice(&0u32.to_le_bytes()); // e_flags
    file_bytes.extend_from_slice(&(ELF_HEADER_SIZE as u16).to_le_bytes()); // e_ehsize
    file_bytes.extend_from_slice(&(PROGRAM_HEADER_SIZE as u16).to_le_bytes()); // e_phentsize
    file_bytes.extend_from_slice(&(PROGRAM_HEADER_COUNT as u16).to_le_bytes()); // e_phnum
    file_bytes.extend_from_slice(&[0; 6]); // e_shentsize, e_shnum, e_shstrndx
    let mut write_program_header = |segment_type: u32,
                                    segment_flags: u32,
                                    segment_address: u64,
                                    file_length: u64,
                                    memory_length: u64| {
        file_bytes.extend_from_slice(&segment_type.to_le_bytes());
        file_bytes.extend_from_slice(&segment_flags.to_le_bytes());
        file_bytes.extend_from_slice(&0u64.to_le_bytes()); // p_offset
        file_bytes.extend_from_slice(&segment_address.to_le_bytes()); // p_vaddr
        file_bytes.extend_from_slice(&segment_address.to_le_bytes()); // p_paddr
        file_bytes.extend_from_slice(&file_length.to_le_bytes());
        file_bytes.extend_from_slice(&memory_length.to_le_bytes());
        file_bytes.extend_from_slice(&0x1000u64.to_le_bytes()); // p_align
    };
    const LOAD_SEGMENT: u32 = 1;
    const STACK_SEGMENT: u32 = 0x6474_E551;
    write_program_header(LOAD_SEGMENT, 0b101, CODE_ADDRESS, file_size, file_size);
    write_program_header(LOAD_SEGMENT, 0b110, DATA_ADDRESS, 0, data_size);
    write_program_header(STACK_SEGMENT, 0b110, 0, 0, 0);
    debug_assert_eq!(
        file_bytes.len() as u32,
        ELF_HEADER_SIZE + PROGRAM_HEADER_SIZE * PROGRAM_HEADER_COUNT
    );
    file_bytes.resize(RUNTIME_FILE_OFFSET as usize, 0);
    file_bytes.extend_from_slice(RUNTIME_BYTES);
    file_bytes.resize(code_file_offset as usize, 0);
    file_bytes.extend_from_slice(code_bytes);
    file_bytes.extend_from_slice(constant_bytes);
    file_bytes
}
