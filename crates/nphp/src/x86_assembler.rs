//! A small x86-64 encoder for compiler mode: the few instructions nphp's
//! programs need, with labels for jumps and calls, and fixups for the
//! addresses of constant data (texts and messages).
//!
//! Only the registers rax to rdi are used, so no instruction needs the
//! REX.R or REX.B bits. Memory is always `[rbx + disp32]`: rbx holds the
//! base of the program's data for its whole run.

/// A register's number in the instruction encoding.
pub type RegisterCode = u8;

pub const RAX_REGISTER: RegisterCode = 0;
pub const RCX_REGISTER: RegisterCode = 1;
pub const RDX_REGISTER: RegisterCode = 2;
pub const RBX_REGISTER: RegisterCode = 3;
pub const RSP_REGISTER: RegisterCode = 4;
pub const RBP_REGISTER: RegisterCode = 5;
pub const RSI_REGISTER: RegisterCode = 6;
pub const RDI_REGISTER: RegisterCode = 7;

/// Condition codes for `jcc`.
pub const OVERFLOW_CONDITION: u8 = 0x0;
pub const BELOW_EQUAL_CONDITION: u8 = 0x6;
pub const ABOVE_CONDITION: u8 = 0x7;
pub const ABOVE_EQUAL_CONDITION: u8 = 0x3;
pub const BELOW_CONDITION: u8 = 0x2;
pub const EQUAL_CONDITION: u8 = 0x4;
pub const NOT_EQUAL_CONDITION: u8 = 0x5;
pub const SIGN_CONDITION: u8 = 0x8;
pub const NOT_SIGN_CONDITION: u8 = 0x9;
pub const LESS_CONDITION: u8 = 0xC;
pub const LESS_EQUAL_CONDITION: u8 = 0xE;
pub const GREATER_EQUAL_CONDITION: u8 = 0xD;
pub const GREATER_CONDITION: u8 = 0xF;

/// Opcodes of `op r/m64, r64` instructions.
/// A memory offset with this bit set is from rbp, the frame of the
/// function that runs, rather than from rbx, the program's memory.
pub const FRAME_OFFSET_FLAG: u32 = 0x8000_0000;

pub const ADD_OPCODE: u8 = 0x01;
pub const OR_OPCODE: u8 = 0x09;
pub const AND_OPCODE: u8 = 0x21;
pub const SUB_OPCODE: u8 = 0x29;
pub const XOR_OPCODE: u8 = 0x31;
pub const CMP_OPCODE: u8 = 0x39;
pub const MOV_OPCODE: u8 = 0x89;
pub const TEST_OPCODE: u8 = 0x85;
pub const FLOAT_ADD_OPCODE: u8 = 0x58;
pub const FLOAT_MULTIPLY_OPCODE: u8 = 0x59;
pub const FLOAT_SUBTRACT_OPCODE: u8 = 0x5C;
pub const FLOAT_DIVIDE_OPCODE: u8 = 0x5E;
/// `jmp rel32`.
const JUMP_OPCODE: u8 = 0xE9;

/// A place in the code that a jump or call can go to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeLabel(usize);

/// Machine code being written.
#[derive(Debug, Default)]
pub struct CodeAssembler {
    pub code_bytes: Vec<u8>,
    label_offsets: Vec<Option<usize>>,
    /// (where a rel32 is, the label it points to).
    jump_fixups: Vec<(usize, CodeLabel)>,
    /// (where an imm32 address is, the offset in the constant data).
    address_fixups: Vec<(usize, u32)>,
    /// (where a rel32 is, the absolute address it points to): calls to
    /// the runtime.
    runtime_fixups: Vec<(usize, u64)>,
    /// Where the script's own slots start, once
    /// [`CodeAssembler::set_slot_windows`] says so: the first
    /// [`WINDOW_REGISTERS`]`.len()` times [`SLOT_WINDOW_SIZE`] bytes from
    /// there are reached from a register of their own, with one byte of
    /// offset.
    window_field: Option<u32>,
    /// Code that seldom runs, put after all the rest
    /// ([`CodeAssembler::begin_cold_code`]).
    cold_bytes: Vec<u8>,
    /// Whether `code_bytes` is the cold code for now.
    is_cold: bool,
    /// Where the code goes on after each [`CodeAssembler::begin_cold_code`]
    /// inside cold code that waits for its end: code that is cold already
    /// stays where it is.
    nested_cold_labels: Vec<CodeLabel>,
    /// Where the last instruction that works on a register starts and
    /// ends, in `code_bytes`: the processor runs it and the conditional
    /// jump after it as one.
    joined_range: (usize, usize),
    /// The last `jmp` written in the code and in the cold code, if
    /// nothing came after it there: where it ends, and its label.
    last_jump_items: [Option<(usize, CodeLabel)>; 2],
}

/// The processor keeps the code it has decoded by lines of this many
/// bytes. Many of Intel's decode a conditional jump that crosses two of
/// them, or ends where one does, again each time it runs, which made the
/// same loop 15 % slower when what came before it grew.
const CODE_LINE_SIZE: usize = 32;
const CONDITIONAL_JUMP_SIZE: usize = 6;
/// Instructions that do nothing, by their size less one.
const FILLING_ITEMS: [&[u8]; 9] = [
    &[0x90],
    &[0x66, 0x90],
    &[0x0F, 0x1F, 0x00],
    &[0x0F, 0x1F, 0x40, 0x00],
    &[0x0F, 0x1F, 0x44, 0x00, 0x00],
    &[0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    &[0x0F, 0x1F, 0x80, 0x00, 0x00, 0x00, 0x00],
    &[0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00],
    &[0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00],
];

/// The bytes of the script's slots that one register reaches with an
/// 8-bit offset: 16 cells.
pub const SLOT_WINDOW_SIZE: u32 = 256;

/// The registers that point into the script's own slots, each to the
/// middle of [`SLOT_WINDOW_SIZE`] bytes, in the order of the slots: r13,
/// r14, r15, then r12, whose instructions are a byte longer. A function's
/// code and the runtime keep them as they find them.
const WINDOW_REGISTERS: [RegisterCode; 4] = [13, 14, 15, 12];

/// Marks a position in the cold code, until [`CodeAssembler::finish_code`]
/// knows where the cold code starts.
const COLD_POSITION_FLAG: usize = 1 << (usize::BITS - 1);

impl CodeAssembler {
    pub fn create_label(&mut self) -> CodeLabel {
        self.label_offsets.push(None);
        CodeLabel(self.label_offsets.len() - 1)
    }

    pub fn place_label(&mut self, code_label: CodeLabel) {
        // A jump to the next instruction does nothing: it goes. A label
        // placed where it starts lands where it went.
        let stream_index = usize::from(self.is_cold);
        if self.last_jump_items[stream_index] == Some((self.code_bytes.len(), code_label))
            && let Some(fixup_index) = self
                .jump_fixups
                .iter()
                .rposition(|&fixup_item| fixup_item == (self.find_position() - 4, code_label))
        {
            self.jump_fixups.remove(fixup_index);
            self.code_bytes.truncate(self.code_bytes.len() - 5);
        }
        self.last_jump_items[stream_index] = None;
        self.label_offsets[code_label.0] = Some(self.find_position());
        // A jump to here skips the instruction before: it can't move.
        self.joined_range = (0, 0);
    }

    /// From here, code goes after all the rest, out of the way of the
    /// code that runs, until [`CodeAssembler::end_cold_code`]. Cold code
    /// must end with a jump: nothing follows it.
    pub fn begin_cold_code(&mut self) {
        if self.is_cold {
            // Written where it is: the code before it goes past it.
            let after_label = self.create_label();
            self.emit_jump(after_label);
            self.nested_cold_labels.push(after_label);
            return;
        }
        std::mem::swap(&mut self.code_bytes, &mut self.cold_bytes);
        self.is_cold = true;
        self.joined_range = (0, 0);
    }

    pub fn end_cold_code(&mut self) {
        assert!(self.is_cold, "cold code was begun");
        if let Some(after_label) = self.nested_cold_labels.pop() {
            self.place_label(after_label);
            return;
        }
        std::mem::swap(&mut self.code_bytes, &mut self.cold_bytes);
        self.is_cold = false;
        self.joined_range = (0, 0);
    }

    /// The size of all the code, cold code included.
    pub fn find_code_size(&self) -> usize {
        self.code_bytes.len() + self.cold_bytes.len()
    }

    pub fn emit_bytes(&mut self, byte_items: &[u8]) {
        self.code_bytes.extend_from_slice(byte_items);
    }

    /// From here on, the slots that start at `first_field` are reached
    /// from the window registers, which [`Self::emit_load_windows`] sets.
    pub fn set_slot_windows(&mut self, first_field: u32) {
        self.window_field = Some(first_field);
    }

    /// `mov r13, address` and so on: each window register to the middle
    /// of its slots, for a program's memory at `data_address`.
    pub fn emit_load_windows(&mut self, data_address: u64) {
        let Some(window_field) = self.window_field else {
            return;
        };
        for (window_index, window_register) in WINDOW_REGISTERS.into_iter().enumerate() {
            let window_address = data_address
                + u64::from(window_field)
                + u64::from(SLOT_WINDOW_SIZE) * window_index as u64
                + u64::from(SLOT_WINDOW_SIZE / 2);
            // mov r32, imm32 clears the upper half.
            self.emit_bytes(&[0x41, 0xB8 + (window_register & 7)]);
            self.emit_bytes(&(window_address as u32).to_le_bytes());
        }
    }

    /// `push` of each window register (`pop` in the other order when
    /// `is_taking`): for code the runtime calls, which keeps them for it.
    pub fn emit_keep_windows(&mut self, is_taking: bool) {
        if self.window_field.is_none() {
            return;
        }
        if is_taking {
            for window_register in WINDOW_REGISTERS.into_iter().rev() {
                self.emit_bytes(&[0x41, 0x58 + (window_register & 7)]);
            }
        } else {
            for window_register in WINDOW_REGISTERS {
                self.emit_bytes(&[0x41, 0x50 + (window_register & 7)]);
            }
        }
    }

    /// `mov reg, [rbx + disp]`.
    pub fn emit_load_memory(&mut self, register_code: RegisterCode, memory_offset: u32) {
        self.emit_memory_operation(0x8B, register_code, memory_offset);
    }

    /// `mov [rbx + disp], reg`.
    pub fn emit_store_memory(&mut self, memory_offset: u32, register_code: RegisterCode) {
        self.emit_memory_operation(0x89, register_code, memory_offset);
    }

    /// `lea reg, [rbx + disp]`.
    pub fn emit_load_effective(&mut self, register_code: RegisterCode, memory_offset: u32) {
        self.emit_memory_operation(0x8D, register_code, memory_offset);
    }

    /// `add reg, [rbx + disp]`.
    pub fn emit_add_memory(&mut self, register_code: RegisterCode, memory_offset: u32) {
        self.emit_memory_operation(0x03, register_code, memory_offset);
    }

    /// `<operation> reg, [rbx + disp]`, by the opcode of that form.
    pub fn emit_operate_memory(
        &mut self,
        operation_opcode: u8,
        register_code: RegisterCode,
        memory_offset: u32,
    ) {
        self.emit_memory_operation(operation_opcode, register_code, memory_offset);
    }

    /// `add [rbx + disp], reg`.
    pub fn emit_add_into_memory(&mut self, memory_offset: u32, register_code: RegisterCode) {
        self.emit_memory_operation(0x01, register_code, memory_offset);
    }

    /// `cmp reg, [rbx + disp]`.
    pub fn emit_compare_memory(&mut self, register_code: RegisterCode, memory_offset: u32) {
        self.emit_memory_operation(0x3B, register_code, memory_offset);
    }

    /// `mov byte [rbx + disp], value`.
    pub fn emit_store_byte(&mut self, memory_offset: u32, byte_value: u8) {
        self.emit_field_operation((&[], 0), &[0xC6], 0, memory_offset);
        self.emit_bytes(&[byte_value]);
    }

    /// `mov qword [rbx + disp], value`: a cell's type, written as the
    /// whole word that holds it, its other bytes 0. A copy of the cell
    /// reads the word whole, and the processor gives a read the value of
    /// a write that is not yet in memory only when the write covers it:
    /// after a 1-byte write, that read waits about 15 cycles.
    pub fn emit_store_tag(&mut self, memory_offset: u32, value_tag: u8) {
        self.emit_store_constant(memory_offset, i32::from(value_tag));
    }

    /// `mov qword [rbx + disp], simm32`.
    pub fn emit_store_constant(&mut self, memory_offset: u32, constant_value: i32) {
        self.emit_field_operation((&[], 0x48), &[0xC7], 0, memory_offset);
        self.emit_bytes(&constant_value.to_le_bytes());
    }

    /// `op reg, [rsp + disp]` with a 64-bit operand (`mov` 0x8B, 0x89,
    /// `lea` 0x8D): a cell of the frame a call is being given.
    pub fn emit_stack_operation(
        &mut self,
        operation_opcode: u8,
        register_code: RegisterCode,
        stack_offset: u32,
    ) {
        self.emit_bytes(&[0x48, operation_opcode, 0x84 | (register_code << 3), 0x24]);
        self.emit_bytes(&stack_offset.to_le_bytes());
    }

    /// `mov byte [rsp + disp], value`: the type of a new frame's cell,
    /// read only as a byte until a value is written whole.
    pub fn emit_store_stack_byte(&mut self, stack_offset: u32, byte_value: u8) {
        self.emit_bytes(&[0xC6, 0x84, 0x24]);
        self.emit_bytes(&stack_offset.to_le_bytes());
        self.emit_bytes(&[byte_value]);
    }

    /// `mov qword [rsp + disp], value`: a cell's type, written as the
    /// whole word that holds it (see [`Self::emit_store_tag`]).
    pub fn emit_store_stack_tag(&mut self, stack_offset: u32, value_tag: u8) {
        self.emit_bytes(&[0x48, 0xC7, 0x84, 0x24]);
        self.emit_bytes(&stack_offset.to_le_bytes());
        self.emit_bytes(&u32::from(value_tag).to_le_bytes());
    }

    /// `sub rsp, imm32` (`add` when `is_adding`).
    pub fn emit_move_stack(&mut self, byte_count: u32, is_adding: bool) {
        self.emit_bytes(&[0x48, 0x81, if is_adding { 0xC4 } else { 0xEC }]);
        self.emit_bytes(&byte_count.to_le_bytes());
    }

    /// `inc qword [rbx + disp]` (`dec` when `is_down`).
    pub fn emit_step_memory(&mut self, memory_offset: u32, is_down: bool) {
        self.emit_field_operation((&[], 0x48), &[0xFF], u8::from(is_down), memory_offset);
    }

    /// `cmp byte [rbx + disp], 0`.
    pub fn emit_compare_byte_zero(&mut self, memory_offset: u32) {
        self.emit_compare_byte(memory_offset, 0);
    }

    /// `cmp byte [rbx + offset], value`.
    pub fn emit_compare_byte(&mut self, memory_offset: u32, byte_value: u8) {
        self.emit_field_operation((&[], 0), &[0x80], 7, memory_offset);
        self.emit_bytes(&[byte_value]);
    }

    /// `mov reg, value`, in the shortest form.
    pub fn emit_load_constant(&mut self, register_code: RegisterCode, constant_value: i64) {
        if let Ok(unsigned_value) = u32::try_from(constant_value) {
            // mov r32, imm32 clears the upper half.
            self.emit_bytes(&[0xB8 + register_code]);
            self.emit_bytes(&unsigned_value.to_le_bytes());
        } else if let Ok(short_value) = i32::try_from(constant_value) {
            self.emit_bytes(&[0x48, 0xC7, 0xC0 | register_code]);
            self.emit_bytes(&short_value.to_le_bytes());
        } else {
            self.emit_bytes(&[0x48, 0xB8 + register_code]);
            self.emit_bytes(&constant_value.to_le_bytes());
        }
    }

    /// `mov r32, address` of the constant data at `data_offset`, fixed
    /// once the code's size is known.
    pub fn emit_load_address(&mut self, register_code: RegisterCode, data_offset: u32) {
        self.emit_bytes(&[0xB8 + register_code]);
        self.address_fixups
            .push((self.find_position(), data_offset));
        self.emit_bytes(&[0; 4]);
    }

    /// `op target, source` for the `op r/m64, r64` opcodes above.
    pub fn emit_register_operation(
        &mut self,
        operation_opcode: u8,
        target_register: RegisterCode,
        source_register: RegisterCode,
    ) {
        let start_position = self.code_bytes.len();
        self.emit_bytes(&[
            0x48,
            operation_opcode,
            0xC0 | (source_register << 3) | target_register,
        ]);
        self.joined_range = (start_position, self.code_bytes.len());
    }

    /// `add reg, simm32`, or `sub reg, simm32` when `is_subtracting`.
    pub fn emit_add_constant(
        &mut self,
        register_code: RegisterCode,
        constant_value: i32,
        is_subtracting: bool,
    ) {
        let start_position = self.code_bytes.len();
        let operation_code = if is_subtracting { 0xE8 } else { 0xC0 };
        self.emit_bytes(&[0x48, 0x81, operation_code | register_code]);
        self.emit_bytes(&constant_value.to_le_bytes());
        self.joined_range = (start_position, self.code_bytes.len());
    }

    /// `add reg, imm8` (sign-extended).
    pub fn emit_add_small(&mut self, register_code: RegisterCode, small_value: i8) {
        self.emit_bytes(&[0x48, 0x83, 0xC0 | register_code, small_value as u8]);
    }

    /// `cmp reg, simm32`.
    pub fn emit_compare_constant(&mut self, register_code: RegisterCode, constant_value: i32) {
        let start_position = self.code_bytes.len();
        self.emit_bytes(&[0x48, 0x81, 0xF8 | register_code]);
        self.emit_bytes(&constant_value.to_le_bytes());
        self.joined_range = (start_position, self.code_bytes.len());
    }

    /// `mul reg`: rdx:rax = rax * reg, unsigned.
    pub fn emit_multiply(&mut self, register_code: RegisterCode) {
        self.emit_bytes(&[0x48, 0xF7, 0xE0 | register_code]);
    }

    /// `div reg`: rax = rdx:rax / reg, rdx = the remainder, unsigned.
    pub fn emit_divide(&mut self, register_code: RegisterCode) {
        self.emit_bytes(&[0x48, 0xF7, 0xF0 | register_code]);
    }

    /// `neg reg`.
    pub fn emit_negate(&mut self, register_code: RegisterCode) {
        self.emit_bytes(&[0x48, 0xF7, 0xD8 | register_code]);
    }

    pub fn emit_push(&mut self, register_code: RegisterCode) {
        self.emit_bytes(&[0x50 + register_code]);
    }

    pub fn emit_pop(&mut self, register_code: RegisterCode) {
        self.emit_bytes(&[0x58 + register_code]);
    }

    /// `lea reg, [rip + label]`: the address of code, to call it later.
    pub fn emit_load_label_address(&mut self, register_code: RegisterCode, code_label: CodeLabel) {
        self.emit_bytes(&[0x48, 0x8D, 0x05 | (register_code << 3)]);
        self.emit_label_offset(code_label);
    }

    /// `call reg`.
    pub fn emit_call_register(&mut self, register_code: RegisterCode) {
        self.emit_bytes(&[0xFF, 0xD0 | register_code]);
    }

    /// `mov reg32, [rbx + disp]`, which clears the upper half.
    pub fn emit_half_load(&mut self, register_code: RegisterCode, memory_offset: u32) {
        self.emit_field_operation((&[], 0), &[0x8B], register_code, memory_offset);
    }

    /// `op reg, [base + disp8]`, by the bytes before the operands; a
    /// constant the operation takes follows. `base` is not rsp.
    pub fn emit_base_operation(
        &mut self,
        operation_bytes: &[u8],
        register_code: RegisterCode,
        base_register: RegisterCode,
        base_offset: u8,
    ) {
        self.emit_bytes(operation_bytes);
        self.emit_bytes(&[0x40 | (register_code << 3) | base_register, base_offset]);
    }

    /// `movzx reg32, byte [rbx + disp]`.
    pub fn emit_load_byte(&mut self, register_code: RegisterCode, memory_offset: u32) {
        self.emit_field_operation((&[], 0), &[0x0F, 0xB6], register_code, memory_offset);
    }

    /// `mov byte [rbx + disp], reg8`, with the encoding's 8-bit register
    /// numbers (no REX): 0 al, 1 cl, 2 dl, 4 ah, 6 dh.
    pub fn emit_store_low_byte(&mut self, memory_offset: u32, byte_register: u8) {
        // With the byte a window register asks for, 4 to 7 are other
        // registers: those keep the long form.
        if byte_register >= 4 {
            let (base_register, displacement) = split_plain_offset(memory_offset);
            self.emit_bytes(&[0x88, 0x80 | (byte_register << 3) | base_register]);
            self.emit_bytes(&displacement.to_le_bytes());
            return;
        }
        self.emit_field_operation((&[], 0), &[0x88], byte_register, memory_offset);
    }

    /// `cmp qword [rbx + disp], simm32`.
    pub fn emit_compare_memory_constant(&mut self, memory_offset: u32, constant_value: i32) {
        self.emit_field_operation((&[], 0x48), &[0x81], 7, memory_offset);
        self.emit_bytes(&constant_value.to_le_bytes());
    }

    /// `mov r8d..r15d, imm32` (`extended_index` 0 is r8, 2 is r10).
    pub fn emit_load_extended_constant(&mut self, extended_index: u8, constant_value: u32) {
        self.emit_bytes(&[0x41, 0xB8 + extended_index]);
        self.emit_bytes(&constant_value.to_le_bytes());
    }

    /// `mov r8d..r15d, address` of constant data.
    pub fn emit_load_extended_address(&mut self, extended_index: u8, data_offset: u32) {
        self.emit_bytes(&[0x41, 0xB8 + extended_index]);
        self.address_fixups
            .push((self.find_position(), data_offset));
        self.emit_bytes(&[0; 4]);
    }

    /// `lea r8..r15, [rbx + disp]`.
    pub fn emit_load_extended_effective(&mut self, extended_index: u8, memory_offset: u32) {
        self.emit_field_operation((&[], 0x4C), &[0x8D], extended_index, memory_offset);
    }

    pub fn emit_jump(&mut self, code_label: CodeLabel) {
        self.emit_bytes(&[JUMP_OPCODE]);
        self.emit_label_offset(code_label);
        self.last_jump_items[usize::from(self.is_cold)] = Some((self.code_bytes.len(), code_label));
    }

    pub fn emit_jump_if(&mut self, condition_code: u8, code_label: CodeLabel) {
        if !self.is_cold {
            self.keep_jump_in_line();
        }
        self.emit_bytes(&[0x0F, 0x80 + condition_code]);
        self.emit_label_offset(code_label);
    }

    /// rax = 1 when the condition holds, 0 when not: `setcc al; movzx
    /// eax, al`.
    pub fn emit_set_if(&mut self, condition_code: u8) {
        self.emit_bytes(&[0x0F, 0x90 + condition_code, 0xC0, 0x0F, 0xB6, 0xC0]);
    }

    /// `cqo`: rdx = rax's sign, for [`CodeAssembler::emit_signed_divide`].
    pub fn emit_sign_extend(&mut self) {
        self.emit_bytes(&[0x48, 0x99]);
    }

    /// `shr reg, count`.
    pub fn emit_shift_right(&mut self, register_code: RegisterCode, shift_count: u8) {
        self.emit_bytes(&[0x48, 0xC1, 0xE8 | register_code, shift_count]);
    }

    /// `sar reg, count`: a shift that keeps the sign.
    pub fn emit_shift_right_signed(&mut self, register_code: RegisterCode, shift_count: u8) {
        self.emit_bytes(&[0x48, 0xC1, 0xF8 | register_code, shift_count]);
    }

    /// `shl reg, cl` (left) or `sar reg, cl`.
    pub fn emit_shift_by_count(&mut self, register_code: RegisterCode, is_left: bool) {
        let shift_code = if is_left { 0xE0 } else { 0xF8 };
        self.emit_bytes(&[0x48, 0xD3, shift_code | register_code]);
    }

    /// `and reg, simm32`.
    pub fn emit_and_constant(&mut self, register_code: RegisterCode, constant_value: i32) {
        self.emit_bytes(&[0x48, 0x81, 0xE0 | register_code]);
        self.emit_bytes(&constant_value.to_le_bytes());
    }

    /// `test reg, simm32`.
    pub fn emit_test_constant(&mut self, register_code: RegisterCode, constant_value: i32) {
        self.emit_bytes(&[0x48, 0xF7, 0xC0 | register_code]);
        self.emit_bytes(&constant_value.to_le_bytes());
    }

    /// `idiv reg`: rax = rdx:rax / reg, rdx = the remainder, signed.
    pub fn emit_signed_divide(&mut self, register_code: RegisterCode) {
        self.emit_bytes(&[0x48, 0xF7, 0xF8 | register_code]);
    }

    /// `xorps xmm, xmm` then `cvtsi2sd xmm, reg`: a whole number as a
    /// float (the `xorps` cuts the tie to the register's old value).
    pub fn emit_float_from_register(&mut self, float_register: u8, register_code: RegisterCode) {
        self.emit_bytes(&[0x0F, 0x57, 0xC0 | (float_register << 3) | float_register]);
        self.emit_bytes(&[
            0xF2,
            0x48,
            0x0F,
            0x2A,
            0xC0 | (float_register << 3) | register_code,
        ]);
    }

    /// `xorps xmm, xmm` then `cvtsi2sd xmm, qword [rbx + disp]`.
    pub fn emit_float_from_memory(&mut self, float_register: u8, memory_offset: u32) {
        self.emit_bytes(&[0x0F, 0x57, 0xC0 | (float_register << 3) | float_register]);
        self.emit_field_operation(
            (&[0xF2], 0x48),
            &[0x0F, 0x2A],
            float_register,
            memory_offset,
        );
    }

    /// `movsd xmm, [rbx + disp]`.
    pub fn emit_load_float(&mut self, float_register: u8, memory_offset: u32) {
        self.emit_field_operation((&[0xF2], 0), &[0x0F, 0x10], float_register, memory_offset);
    }

    /// `movsd [memory], xmm0`.
    pub fn emit_store_first_float(&mut self, memory_offset: u32) {
        self.emit_field_operation((&[0xF2], 0), &[0x0F, 0x11], 0, memory_offset);
    }

    /// `addsd`, `subsd`, `mulsd` or `divsd` (`FLOAT_*_OPCODE`) `xmm0, xmm1`.
    pub fn emit_float_operation(&mut self, operation_opcode: u8) {
        self.emit_bytes(&[0xF2, 0x0F, operation_opcode, 0xC1]);
    }

    /// `xorpd xmm2, xmm2` then `ucomisd xmm1, xmm2`: the flags say whether
    /// xmm1 is 0 (or NAN, which also sets ZF).
    pub fn emit_compare_float_zero(&mut self) {
        self.emit_bytes(&[0x66, 0x0F, 0x57, 0xD2, 0x66, 0x0F, 0x2E, 0xCA]);
    }

    /// `movaps xmm1, xmm0`.
    pub fn emit_copy_float(&mut self) {
        self.emit_bytes(&[0x0F, 0x28, 0xC8]);
    }

    /// `movq xmm, reg`: a float from its bits.
    pub fn emit_float_from_bits(&mut self, float_register: u8, register_code: RegisterCode) {
        self.emit_bytes(&[
            0x66,
            0x48,
            0x0F,
            0x6E,
            0xC0 | (float_register << 3) | register_code,
        ]);
    }

    /// `movq reg, xmm0`: a float's bits.
    pub fn emit_float_bits(&mut self, register_code: RegisterCode) {
        self.emit_bytes(&[0x66, 0x48, 0x0F, 0x7E, 0xC0 | register_code]);
    }

    pub fn emit_call(&mut self, code_label: CodeLabel) {
        self.emit_bytes(&[0xE8]);
        self.emit_label_offset(code_label);
    }

    /// `call` to an absolute address (a routine of the runtime), with the
    /// stack aligned to 16 bytes as the System V convention wants:
    /// `push rbp; mov rbp, rsp; and rsp, -16; call; mov rsp, rbp; pop rbp`.
    /// rax, rcx, rdx, rsi, rdi and r8 to r11 may change; rbx does not.
    pub fn emit_call_address(&mut self, target_address: u64) {
        self.emit_bytes(&[0x55, 0x48, 0x89, 0xE5, 0x48, 0x83, 0xE4, 0xF0, 0xE8]);
        self.runtime_fixups
            .push((self.find_position(), target_address));
        self.emit_bytes(&[0; 4]);
        self.emit_bytes(&[0xC9]); // leave: mov rsp, rbp; pop rbp
    }

    pub fn emit_return(&mut self) {
        self.emit_bytes(&[0xC3]);
    }

    pub fn emit_syscall(&mut self) {
        self.emit_bytes(&[0x0F, 0x05]);
    }

    /// The code, cold code last, with every jump and address filled in,
    /// for code loaded at `code_address` and constant data at
    /// `data_address`.
    #[cfg(test)]
    pub fn finish_code(self, code_address: u64, data_address: u32) -> Vec<u8> {
        self.finish_with_labels(code_address, data_address, &[]).0
    }

    /// As [`CodeAssembler::finish_code`], with the addresses of
    /// `wanted_labels`.
    pub fn finish_with_labels(
        mut self,
        code_address: u64,
        data_address: u32,
        wanted_labels: &[CodeLabel],
    ) -> (Vec<u8>, Vec<u64>) {
        assert!(!self.is_cold, "cold code was ended");
        let hot_size = self.code_bytes.len();
        let cold_bytes = std::mem::take(&mut self.cold_bytes);
        self.code_bytes.extend_from_slice(&cold_bytes);
        let place_position = |code_position: usize| {
            if code_position & COLD_POSITION_FLAG == 0 {
                code_position
            } else {
                hot_size + (code_position & !COLD_POSITION_FLAG)
            }
        };
        for label_offset in self.label_offsets.iter_mut().flatten() {
            *label_offset = place_position(*label_offset);
        }
        for (fixup_offset, _) in &mut self.jump_fixups {
            *fixup_offset = place_position(*fixup_offset);
        }
        for (fixup_offset, _) in &mut self.address_fixups {
            *fixup_offset = place_position(*fixup_offset);
        }
        for (fixup_offset, _) in &mut self.runtime_fixups {
            *fixup_offset = place_position(*fixup_offset);
        }
        for (fixup_offset, target_address) in std::mem::take(&mut self.runtime_fixups) {
            let relative_offset =
                target_address as i64 - (code_address as i64 + fixup_offset as i64 + 4);
            let relative_offset = i32::try_from(relative_offset).expect("code under 2 GiB");
            self.code_bytes[fixup_offset..fixup_offset + 4]
                .copy_from_slice(&relative_offset.to_le_bytes());
        }
        // Where each `jmp rel32` to a label starts, and its label: a jump
        // to such a jump goes straight to where that one goes.
        let jump_labels: std::collections::HashMap<usize, CodeLabel> = self
            .jump_fixups
            .iter()
            .filter(|(fixup_offset, _)| {
                *fixup_offset > 0 && self.code_bytes[fixup_offset - 1] == JUMP_OPCODE
            })
            .map(|&(fixup_offset, code_label)| (fixup_offset - 1, code_label))
            .collect();
        for (fixup_offset, code_label) in std::mem::take(&mut self.jump_fixups) {
            let mut target_offset =
                self.label_offsets[code_label.0].expect("every label is placed");
            // A few steps at most: a jump to itself stays as it is.
            for _ in 0..8 {
                match jump_labels.get(&target_offset) {
                    Some(next_label) => {
                        target_offset =
                            self.label_offsets[next_label.0].expect("every label is placed");
                    }
                    None => break,
                }
            }
            let relative_offset = target_offset as i64 - (fixup_offset as i64 + 4);
            let relative_offset = i32::try_from(relative_offset).expect("code under 2 GiB");
            self.code_bytes[fixup_offset..fixup_offset + 4]
                .copy_from_slice(&relative_offset.to_le_bytes());
        }
        for (fixup_offset, data_offset) in std::mem::take(&mut self.address_fixups) {
            let absolute_address = data_address + data_offset;
            self.code_bytes[fixup_offset..fixup_offset + 4]
                .copy_from_slice(&absolute_address.to_le_bytes());
        }
        let label_addresses = wanted_labels
            .iter()
            .map(|code_label| {
                code_address
                    + self.label_offsets[code_label.0].expect("every label is placed") as u64
            })
            .collect();
        (self.code_bytes, label_addresses)
    }

    fn emit_memory_operation(
        &mut self,
        operation_opcode: u8,
        register_code: RegisterCode,
        memory_offset: u32,
    ) {
        self.emit_field_operation(
            (&[], 0x48),
            &[operation_opcode],
            register_code,
            memory_offset,
        );
    }

    /// An instruction whose operand is a field of the program's memory,
    /// up to the constant it may take: the bytes that come first and the
    /// REX byte it has anyway (0 for none), its opcode, then the field,
    /// with `register_field` (a register, or the opcode's last 3 bits)
    /// beside it. A slot of a window, or near rbp, takes one byte of
    /// offset; any other field four, from rbx or rbp.
    fn emit_field_operation(
        &mut self,
        (first_bytes, rex_byte): (&[u8], u8),
        opcode_bytes: &[u8],
        register_field: u8,
        memory_offset: u32,
    ) {
        let (base_register, displacement) = self.split_memory_offset(memory_offset);
        self.emit_bytes(first_bytes);
        // The base's fourth bit is in the REX byte.
        let rex_byte = rex_byte | if base_register >= 8 { 0x41 } else { 0 };
        if rex_byte != 0 {
            self.emit_bytes(&[rex_byte]);
        }
        self.emit_bytes(opcode_bytes);
        let base_bits = base_register & 7;
        let short_offset = i8::try_from(displacement)
            .ok()
            .filter(|_| base_register != RBX_REGISTER);
        let form_bits = if short_offset.is_some() { 0x40 } else { 0x80 };
        self.emit_bytes(&[form_bits | (register_field << 3) | base_bits]);
        if base_bits == RSP_REGISTER {
            // r12 as a base takes the byte that says "no index".
            self.emit_bytes(&[0x24]);
        }
        match short_offset {
            Some(short_offset) => self.emit_bytes(&[short_offset as u8]),
            None => self.emit_bytes(&displacement.to_le_bytes()),
        }
    }

    /// The base register of a memory offset and the displacement from
    /// it: rbp for an offset with [`FRAME_OFFSET_FLAG`]; a window
    /// register for a slot of the script's own that one reaches; else
    /// rbx.
    fn split_memory_offset(&self, memory_offset: u32) -> (RegisterCode, i32) {
        if memory_offset & FRAME_OFFSET_FLAG == 0
            && let Some(window_field) = self.window_field
            && let Some(slot_offset) = memory_offset.checked_sub(window_field)
            && let Some(&window_register) =
                WINDOW_REGISTERS.get((slot_offset / SLOT_WINDOW_SIZE) as usize)
        {
            let window_offset = slot_offset % SLOT_WINDOW_SIZE;
            return (
                window_register,
                window_offset as i32 - (SLOT_WINDOW_SIZE / 2) as i32,
            );
        }
        let (base_register, displacement) = split_plain_offset(memory_offset);
        (base_register, displacement as i32)
    }

    /// Before a conditional jump: bytes that do nothing when it would
    /// cross two lines of [`CODE_LINE_SIZE`], with the instruction it
    /// runs as one with, if that comes just before. The code starts a
    /// line.
    fn keep_jump_in_line(&mut self) {
        let jump_position = self.code_bytes.len();
        let start_position = if self.joined_range.1 == jump_position {
            self.joined_range.0
        } else {
            jump_position
        };
        let end_position = jump_position + CONDITIONAL_JUMP_SIZE;
        if start_position / CODE_LINE_SIZE == end_position / CODE_LINE_SIZE {
            return;
        }
        // A label where the moved instruction was stays: what is filled
        // in runs before it.
        let moved_bytes = self.code_bytes.split_off(start_position);
        let mut filling_size = CODE_LINE_SIZE - start_position % CODE_LINE_SIZE;
        while filling_size > 0 {
            let filling_bytes = FILLING_ITEMS[filling_size.min(FILLING_ITEMS.len()) - 1];
            self.code_bytes.extend_from_slice(filling_bytes);
            filling_size -= filling_bytes.len();
        }
        self.code_bytes.extend_from_slice(&moved_bytes);
    }

    /// Where the next byte goes: flagged when it is cold code.
    fn find_position(&self) -> usize {
        if self.is_cold {
            self.code_bytes.len() | COLD_POSITION_FLAG
        } else {
            self.code_bytes.len()
        }
    }

    fn emit_label_offset(&mut self, code_label: CodeLabel) {
        self.jump_fixups.push((self.find_position(), code_label));
        self.emit_bytes(&[0; 4]);
    }
}

/// The base register of a memory offset and the displacement from it:
/// rbp for an offset with [`FRAME_OFFSET_FLAG`], else rbx.
fn split_plain_offset(memory_offset: u32) -> (RegisterCode, u32) {
    if memory_offset & FRAME_OFFSET_FLAG != 0 {
        (RBP_REGISTER, memory_offset & !FRAME_OFFSET_FLAG)
    } else {
        (RBX_REGISTER, memory_offset)
    }
}

#[cfg(test)]
mod x86_assembler_tests {
    use super::*;

    /// Encodings checked by decoding them with objdump (GNU as picks a
    /// shorter 8-bit offset for small addresses; both are valid).
    #[test]
    fn encodes_like_an_assembler() {
        let mut code_assembler = CodeAssembler::default();
        code_assembler.emit_load_memory(RCX_REGISTER, 0x10); // mov rcx, [rbx+0x10]
        code_assembler.emit_store_memory(0x10, RAX_REGISTER); // mov [rbx+0x10], rax
        code_assembler.emit_register_operation(ADD_OPCODE, RAX_REGISTER, RCX_REGISTER); // add rax, rcx
        code_assembler.emit_load_constant(RDX_REGISTER, -1); // mov rdx, -1
        code_assembler.emit_load_constant(RSI_REGISTER, 5); // mov esi, 5
        code_assembler.emit_compare_byte_zero(0x20); // cmp byte [rbx+0x20], 0
        code_assembler.emit_multiply(RCX_REGISTER); // mul rcx
        code_assembler.emit_set_if(LESS_CONDITION); // setl al; movzx eax, al
        code_assembler.emit_half_load(RCX_REGISTER, 0x10); // mov ecx, [rbx+0x10]
        code_assembler.emit_base_operation(&[0x48, 0x8B], RAX_REGISTER, RDX_REGISTER, 8); // mov rax, [rdx+8]
        assert_eq!(
            code_assembler.code_bytes,
            [
                0x48, 0x8B, 0x8B, 0x10, 0, 0, 0, //
                0x48, 0x89, 0x83, 0x10, 0, 0, 0, //
                0x48, 0x01, 0xC8, //
                0x48, 0xC7, 0xC2, 0xFF, 0xFF, 0xFF, 0xFF, //
                0xBE, 5, 0, 0, 0, //
                0x80, 0xBB, 0x20, 0, 0, 0, 0, //
                0x48, 0xF7, 0xE1, //
                0x0F, 0x9C, 0xC0, 0x0F, 0xB6, 0xC0, //
                0x8B, 0x8B, 0x10, 0, 0, 0, //
                0x48, 0x8B, 0x42, 8,
            ]
        );
    }

    /// The script's slots through the window registers, checked against
    /// `objdump -D -b binary -m i386:x86-64`: one byte of offset from
    /// r13, r14, r15 and r12; four from rbx past them and for the fields
    /// before them; rbp for a function's.
    #[test]
    fn encodes_window_slots() {
        let mut code_assembler = CodeAssembler::default();
        code_assembler.set_slot_windows(0x1000);
        code_assembler.emit_load_windows(0x4000_0000);
        code_assembler.emit_load_memory(RAX_REGISTER, 0x1000); // mov rax, [r13-0x80]
        code_assembler.emit_store_memory(0x10F8, RCX_REGISTER); // mov [r13+0x78], rcx
        code_assembler.emit_compare_byte(0x1108, 4); // cmp byte [r14-0x78], 4
        code_assembler.emit_store_tag(0x1208, 4); // mov qword [r15-0x78], 4
        code_assembler.emit_load_memory(RDX_REGISTER, 0x1380); // mov rdx, [r12]
        code_assembler.emit_step_memory(0x13F0, true); // dec qword [r12+0x70]
        code_assembler.emit_load_memory(RAX_REGISTER, 0x1400); // mov rax, [rbx+0x1400]
        code_assembler.emit_load_memory(RAX_REGISTER, 0xFF8); // mov rax, [rbx+0xff8]
        code_assembler.emit_load_float(1, 0x1010); // movsd xmm1, [r13-0x70]
        code_assembler.emit_float_from_memory(0, 0x1100); // xorps xmm0, xmm0; cvtsi2sd xmm0, qword [r14-0x80]
        code_assembler.emit_load_byte(RCX_REGISTER, 0x1008); // movzx ecx, byte [r13-0x78]
        code_assembler.emit_load_extended_effective(0, 0x1010); // lea r8, [r13-0x70]
        code_assembler.emit_store_low_byte(0x1008, 4); // mov [rbx+0x1008], ah
        code_assembler.emit_load_memory(RAX_REGISTER, FRAME_OFFSET_FLAG | 0x10); // mov rax, [rbp+0x10]
        code_assembler.emit_keep_windows(false);
        code_assembler.emit_keep_windows(true);
        assert_eq!(
            code_assembler.code_bytes,
            [
                0x41, 0xBD, 0x80, 0x10, 0, 0x40, //
                0x41, 0xBE, 0x80, 0x11, 0, 0x40, //
                0x41, 0xBF, 0x80, 0x12, 0, 0x40, //
                0x41, 0xBC, 0x80, 0x13, 0, 0x40, //
                0x49, 0x8B, 0x45, 0x80, //
                0x49, 0x89, 0x4D, 0x78, //
                0x41, 0x80, 0x7E, 0x88, 4, //
                0x49, 0xC7, 0x47, 0x88, 4, 0, 0, 0, //
                0x49, 0x8B, 0x54, 0x24, 0, //
                0x49, 0xFF, 0x4C, 0x24, 0x70, //
                0x48, 0x8B, 0x83, 0, 0x14, 0, 0, //
                0x48, 0x8B, 0x83, 0xF8, 0x0F, 0, 0, //
                0xF2, 0x41, 0x0F, 0x10, 0x4D, 0x90, //
                0x0F, 0x57, 0xC0, 0xF2, 0x49, 0x0F, 0x2A, 0x46, 0x80, //
                0x41, 0x0F, 0xB6, 0x4D, 0x88, //
                0x4D, 0x8D, 0x45, 0x90, //
                0x88, 0xA3, 0x08, 0x10, 0, 0, //
                0x48, 0x8B, 0x45, 0x10, //
                0x41, 0x55, 0x41, 0x56, 0x41, 0x57, 0x41, 0x54, //
                0x41, 0x5C, 0x41, 0x5F, 0x41, 0x5E, 0x41, 0x5D,
            ]
        );
    }

    /// The server's instructions, also checked by decoding with objdump.
    #[test]
    fn encodes_server_instructions() {
        let mut code_assembler = CodeAssembler::default();
        code_assembler.emit_call_register(RAX_REGISTER); // call rax
        code_assembler.emit_load_byte(RCX_REGISTER, 0x20); // movzx ecx, byte [rbx+0x20]
        code_assembler.emit_store_low_byte(0x20, 4); // mov [rbx+0x20], ah
        code_assembler.emit_compare_memory_constant(0x20, 2); // cmp qword [rbx+0x20], 2
        code_assembler.emit_load_extended_constant(2, 8); // mov r10d, 8
        assert_eq!(
            code_assembler.code_bytes,
            [
                0xFF, 0xD0, //
                0x0F, 0xB6, 0x8B, 0x20, 0, 0, 0, //
                0x88, 0xA3, 0x20, 0, 0, 0, //
                0x48, 0x81, 0xBB, 0x20, 0, 0, 0, 2, 0, 0, 0, //
                0x41, 0xBA, 8, 0, 0, 0,
            ]
        );
    }

    /// Checked against `objdump -D -b binary -m i386:x86-64`.
    #[test]
    fn encodes_float_instructions() {
        let mut code_assembler = CodeAssembler::default();
        code_assembler.emit_sign_extend(); // cqo
        code_assembler.emit_signed_divide(RCX_REGISTER); // idiv rcx
        code_assembler.emit_float_from_register(1, RCX_REGISTER); // xorps xmm1,xmm1; cvtsi2sd xmm1,rcx
        code_assembler.emit_float_from_memory(0, 0x20); // xorps xmm0,xmm0; cvtsi2sd xmm0,[rbx+0x20]
        code_assembler.emit_load_float(1, 0x20); // movsd xmm1,[rbx+0x20]
        code_assembler.emit_float_operation(FLOAT_DIVIDE_OPCODE); // divsd xmm0,xmm1
        code_assembler.emit_compare_float_zero(); // xorpd xmm2,xmm2; ucomisd xmm1,xmm2
        code_assembler.emit_float_bits(RAX_REGISTER); // movq rax,xmm0
        code_assembler.emit_shift_right(RDX_REGISTER, 32); // shr rdx,0x20
        code_assembler.emit_and_constant(RDX_REGISTER, 7); // and rdx,0x7
        code_assembler.emit_test_constant(RAX_REGISTER, 7); // test rax,0x7
        code_assembler.emit_compare_memory_constant(0x20, 10); // cmp qword [rbx+0x20],0xa
        assert_eq!(
            code_assembler.code_bytes,
            [
                0x48, 0x99, //
                0x48, 0xF7, 0xF9, //
                0x0F, 0x57, 0xC9, 0xF2, 0x48, 0x0F, 0x2A, 0xC9, //
                0x0F, 0x57, 0xC0, 0xF2, 0x48, 0x0F, 0x2A, 0x83, 0x20, 0, 0, 0, //
                0xF2, 0x0F, 0x10, 0x8B, 0x20, 0, 0, 0, //
                0xF2, 0x0F, 0x5E, 0xC1, //
                0x66, 0x0F, 0x57, 0xD2, 0x66, 0x0F, 0x2E, 0xCA, //
                0x66, 0x48, 0x0F, 0x7E, 0xC0, //
                0x48, 0xC1, 0xEA, 0x20, //
                0x48, 0x81, 0xE2, 7, 0, 0, 0, //
                0x48, 0xF7, 0xC0, 7, 0, 0, 0, //
                0x48, 0x81, 0xBB, 0x20, 0, 0, 0, 10, 0, 0, 0,
            ]
        );
    }

    /// A jump to a jump goes straight to the last one's target.
    #[test]
    fn skips_jumps_to_jumps() {
        let mut code_assembler = CodeAssembler::default();
        let first_label = code_assembler.create_label();
        let second_label = code_assembler.create_label();
        let end_label = code_assembler.create_label();
        code_assembler.emit_jump_if(LESS_CONDITION, first_label);
        code_assembler.emit_jump(first_label);
        code_assembler.emit_return();
        code_assembler.place_label(first_label);
        code_assembler.emit_jump(second_label);
        code_assembler.emit_return();
        code_assembler.place_label(second_label);
        code_assembler.emit_jump(end_label);
        code_assembler.emit_return();
        code_assembler.place_label(end_label);
        code_assembler.emit_return();
        let code_bytes = code_assembler.finish_code(0, 0);
        // Every jump goes to the last ret, at 24.
        assert_eq!(
            code_bytes,
            [
                0x0F, 0x8C, 18, 0, 0, 0, //
                0xE9, 13, 0, 0, 0, 0xC3, //
                0xE9, 7, 0, 0, 0, 0xC3, //
                0xE9, 1, 0, 0, 0, 0xC3, //
                0xC3,
            ]
        );
    }

    /// A jump to the label just after it is not written; one in the cold
    /// code stays where it is, and a jump to the label from elsewhere goes
    /// on to it.
    #[test]
    fn drops_jumps_to_next_label() {
        let mut code_assembler = CodeAssembler::default();
        let next_label = code_assembler.create_label();
        code_assembler.emit_jump_if(LESS_CONDITION, next_label);
        code_assembler.begin_cold_code();
        code_assembler.emit_jump(next_label);
        code_assembler.end_cold_code();
        code_assembler.emit_jump(next_label);
        code_assembler.place_label(next_label);
        code_assembler.emit_return();
        let code_bytes = code_assembler.finish_code(0, 0);
        assert_eq!(
            code_bytes,
            [
                0x0F, 0x8C, 0, 0, 0, 0,    //
                0xC3, //
                0xE9, 0xFA, 0xFF, 0xFF, 0xFF,
            ]
        );
    }

    /// A conditional jump that would cross a line of 32 bytes starts the
    /// next one, with the comparison before it, but not when a jump goes
    /// between the two.
    #[test]
    fn keeps_jumps_in_lines() {
        for is_label_between in [false, true] {
            let mut code_assembler = CodeAssembler::default();
            let end_label = code_assembler.create_label();
            code_assembler.emit_bytes(&[0x90; 19]);
            code_assembler.emit_compare_constant(RAX_REGISTER, 5);
            if is_label_between {
                let between_label = code_assembler.create_label();
                code_assembler.place_label(between_label);
            }
            code_assembler.emit_jump_if(LESS_CONDITION, end_label);
            code_assembler.place_label(end_label);
            code_assembler.emit_return();
            let code_bytes = code_assembler.finish_code(0, 0);
            let compare_bytes = [0x48, 0x81, 0xF8, 5, 0, 0, 0];
            let compare_position = if is_label_between { 19 } else { 32 };
            let jump_position = if is_label_between { 32 } else { 39 };
            assert_eq!(code_bytes[compare_position..][..7], compare_bytes);
            assert_eq!(code_bytes[jump_position..], [0x0F, 0x8C, 0, 0, 0, 0, 0xC3]);
        }
    }

    /// Cold code goes after all the rest, with its jumps, calls and
    /// addresses where they belong.
    #[test]
    fn puts_cold_code_last() {
        let mut code_assembler = CodeAssembler::default();
        let cold_label = code_assembler.create_label();
        let back_label = code_assembler.create_label();
        code_assembler.emit_jump_if(EQUAL_CONDITION, cold_label);
        code_assembler.begin_cold_code();
        code_assembler.place_label(cold_label);
        code_assembler.emit_load_address(RAX_REGISTER, 4);
        code_assembler.emit_jump(back_label);
        code_assembler.end_cold_code();
        code_assembler.place_label(back_label);
        code_assembler.emit_return();
        assert_eq!(code_assembler.find_code_size(), 17);
        let code_bytes = code_assembler.finish_code(0x1000, 0x2000);
        assert_eq!(
            code_bytes,
            [
                0x0F, 0x84, 1, 0, 0, 0,    // je 7 (the cold code)
                0xC3, // back_label: ret
                0xB8, 4, 0x20, 0, 0, // mov eax, 0x2004
                0xE9, 0xF5, 0xFF, 0xFF, 0xFF, // jmp 6
            ]
        );
    }

    #[test]
    fn fixes_jumps_backward_and_forward() {
        let mut code_assembler = CodeAssembler::default();
        let start_label = code_assembler.create_label();
        let end_label = code_assembler.create_label();
        code_assembler.place_label(start_label);
        code_assembler.emit_jump_if(LESS_CONDITION, end_label);
        code_assembler.emit_jump(start_label);
        code_assembler.place_label(end_label);
        let code_bytes = code_assembler.finish_code(0, 0);
        assert_eq!(
            code_bytes,
            [0x0F, 0x8C, 5, 0, 0, 0, 0xE9, 0xF5, 0xFF, 0xFF, 0xFF]
        );
    }
}
