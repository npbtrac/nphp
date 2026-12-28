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
    /// The labels of the addresses calls return to
    /// ([`CodeAssembler::place_return_label`]).
    return_labels: Vec<CodeLabel>,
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
    /// Where each conditional jump of the code that is not cold starts,
    /// after where the instruction it runs as one with does
    /// ([`Self::note_line_jump`]), in order.
    line_jump_items: Vec<(usize, usize)>,
    /// The last `jmp` written in the code and in the cold code, if
    /// nothing came after it there: where it ends, and its label.
    last_jump_items: [Option<(usize, CodeLabel)>; 2],
    /// The words the last instructions wrote, with the register each is in,
    /// and where those instructions end in `code_bytes`: what reads one of
    /// them next takes it from the register ([`Self::find_stored_register`]).
    stored_items: Vec<(StoredPlace, RegisterCode)>,
    stored_end: usize,
    /// In the code of a block of the script or of a function: how many
    /// bytes lower the stack is than where the block starts, where it is
    /// 8 bytes from being aligned to 16 ([`CodeAssembler::begin_body`]).
    body_depth: Option<i64>,
}

/// Where a word was stored: from a register, or a field's memory offset.
#[derive(Clone, Copy, Debug, PartialEq)]
enum StoredPlace {
    BaseOffset(RegisterCode, u8),
    FieldOffset(u32),
}

impl StoredPlace {
    /// Whether two places are surely apart: from one register, a word or
    /// more. Those reached in two ways may be the same.
    fn is_apart(self, other_place: StoredPlace) -> bool {
        match (self, other_place) {
            (
                StoredPlace::BaseOffset(base_register, base_offset),
                StoredPlace::BaseOffset(other_register, other_offset),
            ) => {
                base_register == other_register
                    && (base_offset as i8).abs_diff(other_offset as i8) >= 8
            }
            (
                StoredPlace::FieldOffset(memory_offset),
                StoredPlace::FieldOffset(other_memory_offset),
            ) => {
                (memory_offset ^ other_memory_offset) & FRAME_OFFSET_FLAG == 0
                    && memory_offset.abs_diff(other_memory_offset) >= 8
            }
            _ => false,
        }
    }
}

/// The processor keeps the code it has decoded by lines of this many
/// bytes. Many of Intel's decode a conditional jump that crosses two of
/// them, or ends where one does, again each time it runs, which made the
/// same loop 15 % slower when what came before it grew.
const CODE_LINE_SIZE: usize = 32;
/// The longest loop, in bytes of code, whose jumps are kept in such lines:
/// about what those processors have room for, 1,536 of their operations.
const LONGEST_LINED_LOOP: usize = 4096;
/// The sizes of `jcc rel32`, of `jmp rel32`, and of both with one byte of
/// offset.
const CONDITIONAL_JUMP_SIZE: usize = 6;
const PLAIN_JUMP_SIZE: usize = 5;
const SHORT_JUMP_SIZE: usize = 2;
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

/// A jump to a label, as [`CodeAssembler::shorten_jumps`] looks at it; the
/// positions are those before anything moved.
struct JumpItem {
    /// Where the instruction it runs as one with starts, or it does, for
    /// one that must not cross two lines.
    line_start: Option<usize>,
    start_position: usize,
    end_position: usize,
    code_label: CodeLabel,
    target_position: usize,
    is_short: bool,
    /// How many bytes that do nothing go before `line_start`.
    filling_size: usize,
}

/// How far the code from each position on moved, up to the next one, in
/// order.
#[derive(Default)]
struct MovedPlaces {
    move_items: Vec<(usize, i64)>,
}

impl MovedPlaces {
    /// Where the jumps leave the code, and the bytes to put before them.
    fn arrange_jumps(&mut self, jump_items: &mut [JumpItem]) {
        self.move_items.clear();
        let mut moved_size = 0i64;
        for jump_item in jump_items {
            let long_size = jump_item.end_position - jump_item.start_position;
            let jump_size = if jump_item.is_short {
                SHORT_JUMP_SIZE
            } else {
                long_size
            };
            if let Some(line_start) = jump_item.line_start {
                let start_position = (line_start as i64 + moved_size) as usize;
                let end_position =
                    start_position + (jump_item.start_position - line_start) + jump_size;
                jump_item.filling_size =
                    if start_position / CODE_LINE_SIZE == end_position / CODE_LINE_SIZE {
                        0
                    } else {
                        CODE_LINE_SIZE - start_position % CODE_LINE_SIZE
                    };
                if jump_item.filling_size > 0 {
                    moved_size += jump_item.filling_size as i64;
                    self.move_items.push((line_start, moved_size));
                }
            }
            if jump_item.is_short {
                moved_size -= (long_size - SHORT_JUMP_SIZE) as i64;
                self.move_items.push((jump_item.end_position, moved_size));
            }
        }
    }

    /// How far a jump of [`SHORT_JUMP_SIZE`] goes, from its own end: what
    /// follows it may start later, after bytes that do nothing.
    fn find_short_offset(&self, jump_item: &JumpItem) -> i64 {
        self.find_position(jump_item.target_position) as i64
            - (self.find_position(jump_item.start_position) + SHORT_JUMP_SIZE) as i64
    }

    fn find_position(&self, code_position: usize) -> usize {
        let later_index = self
            .move_items
            .partition_point(|&(first_position, _)| first_position <= code_position);
        let moved_size = match later_index {
            0 => 0,
            _ => self.move_items[later_index - 1].1,
        };
        (code_position as i64 + moved_size) as usize
    }
}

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
        // A jump to here skips the instruction before: it can't move, and
        // what it stored may be in no register.
        self.joined_range = (0, 0);
        self.stored_items.clear();
    }

    /// Places a label right after a call, where the call returns to:
    /// [`Self::shorten_jumps`] keeps it there, while any other label goes
    /// after the bytes it puts before a jump.
    pub fn place_return_label(&mut self, code_label: CodeLabel) {
        self.place_label(code_label);
        self.return_labels.push(code_label);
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
        self.stored_items.clear();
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
        self.stored_items.clear();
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

    /// From here, the code of a block of the script or of a function: the
    /// stack is aligned to 16 bytes there, so its calls of the runtime move
    /// nothing. The script's own block is called 8 bytes below the top of its
    /// stack, a function's frame and what a call keeps are multiples of 16
    /// bytes, and what else moves the stack does so for a few instructions,
    /// which are counted.
    pub fn begin_body(&mut self) {
        self.body_depth = Some(0);
    }

    /// The end of what [`CodeAssembler::begin_body`] started.
    pub fn end_body(&mut self) {
        self.body_depth = None;
    }

    /// The start of an instruction of the script: what the one before put
    /// on the stack for a while is off it.
    pub fn check_body_depth(&mut self) {
        debug_assert!(
            self.body_depth
                .is_none_or(|body_depth| body_depth.rem_euclid(16) == 0),
            "the stack is not where an instruction starts"
        );
    }

    /// The program stops where the last push was made: what follows runs
    /// without it.
    pub fn drop_push(&mut self) {
        self.move_body_depth(-8);
    }

    /// An operation of the group `81 /n` with a constant, by the byte that
    /// names it and its register: `83 /n`, 3 bytes shorter, for a small one.
    fn emit_constant_operation(&mut self, operand_byte: u8, constant_value: i32) {
        match i8::try_from(constant_value) {
            Ok(small_value) => self.emit_bytes(&[0x48, 0x83, operand_byte, small_value as u8]),
            Err(_) => {
                self.emit_bytes(&[0x48, 0x81, operand_byte]);
                self.emit_bytes(&constant_value.to_le_bytes());
            }
        }
    }

    fn move_body_depth(&mut self, byte_count: i64) {
        if let Some(body_depth) = &mut self.body_depth {
            *body_depth += byte_count;
        }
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

    /// `mov reg, [rbx + disp]`; from the register that word was just
    /// stored from, when it was.
    pub fn emit_load_memory(&mut self, register_code: RegisterCode, memory_offset: u32) {
        let stored_place = StoredPlace::FieldOffset(memory_offset);
        if !self.take_stored_word(register_code, stored_place) {
            self.emit_memory_operation(0x8B, register_code, memory_offset);
        }
    }

    /// `mov [rbx + disp], reg`.
    pub fn emit_store_memory(&mut self, memory_offset: u32, register_code: RegisterCode) {
        self.check_stored_end();
        self.emit_memory_operation(0x89, register_code, memory_offset);
        let stored_place = StoredPlace::FieldOffset(memory_offset);
        self.note_stored_word(stored_place, Some(register_code));
    }

    /// The register that has the word at a place, when the last
    /// instructions stored it from there and none came after them.
    fn find_stored_register(&self, stored_place: StoredPlace) -> Option<RegisterCode> {
        if self.stored_end != self.code_bytes.len() {
            return None;
        }
        self.stored_items
            .iter()
            .find(|&&(item_place, _)| item_place == stored_place)
            .map(|&(_, stored_register)| stored_register)
    }

    /// `reg` = the word at a place when a register has it: no instruction
    /// at all when it is that one.
    fn take_stored_word(&mut self, register_code: RegisterCode, stored_place: StoredPlace) -> bool {
        let Some(stored_register) = self.find_stored_register(stored_place) else {
            return false;
        };
        if stored_register != register_code {
            self.emit_register_operation(MOV_OPCODE, register_code, stored_register);
        }
        true
    }

    /// Before a store: forgets the words stored before an instruction that
    /// was no store, which may have changed them or their registers.
    fn check_stored_end(&mut self) {
        if self.stored_end != self.code_bytes.len() {
            self.stored_items.clear();
        }
    }

    /// After a store of a register (`None`: of a constant): what else was
    /// stored just before is still known if it is surely apart.
    fn note_stored_word(
        &mut self,
        stored_place: StoredPlace,
        stored_register: Option<RegisterCode>,
    ) {
        self.stored_items
            .retain(|&(item_place, _)| item_place.is_apart(stored_place));
        if let Some(stored_register) = stored_register {
            self.stored_items.push((stored_place, stored_register));
        }
        self.stored_end = self.code_bytes.len();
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
        self.check_stored_end();
        self.emit_field_operation((&[], 0x48), &[0xC7], 0, memory_offset);
        self.emit_bytes(&constant_value.to_le_bytes());
        self.note_stored_word(StoredPlace::FieldOffset(memory_offset), None);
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
        let direction_byte = if is_adding { 0xC4 } else { 0xEC };
        match i8::try_from(byte_count) {
            Ok(short_count) => {
                self.emit_bytes(&[0x48, 0x83, direction_byte, short_count as u8]);
            }
            Err(_) => {
                self.emit_bytes(&[0x48, 0x81, direction_byte]);
                self.emit_bytes(&byte_count.to_le_bytes());
            }
        }
        let moved_bytes = i64::from(byte_count);
        self.move_body_depth(if is_adding { -moved_bytes } else { moved_bytes });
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
        // The registers whose low byte takes no byte more: rax to rbx.
        if let Some(stored_register @ ..=RBX_REGISTER) =
            self.find_stored_register(StoredPlace::FieldOffset(memory_offset))
        {
            self.emit_bytes(&[0x80, 0xF8 | stored_register, byte_value]); // cmp reg8, imm8
            return;
        }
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
        self.emit_constant_operation(operation_code | register_code, constant_value);
        self.joined_range = (start_position, self.code_bytes.len());
    }

    /// `add reg, imm8` (sign-extended).
    pub fn emit_add_small(&mut self, register_code: RegisterCode, small_value: i8) {
        self.emit_bytes(&[0x48, 0x83, 0xC0 | register_code, small_value as u8]);
    }

    /// `cmp reg, simm32`.
    pub fn emit_compare_constant(&mut self, register_code: RegisterCode, constant_value: i32) {
        let start_position = self.code_bytes.len();
        self.emit_constant_operation(0xF8 | register_code, constant_value);
        self.joined_range = (start_position, self.code_bytes.len());
    }

    /// `imul rax, rax, simm32`: the overflow flag as `imul rax, reg` sets it.
    pub fn emit_multiply_constant(&mut self, constant_value: i32) {
        match i8::try_from(constant_value) {
            Ok(small_value) => self.emit_bytes(&[0x48, 0x6B, 0xC0, small_value as u8]),
            Err(_) => {
                self.emit_bytes(&[0x48, 0x69, 0xC0]);
                self.emit_bytes(&constant_value.to_le_bytes());
            }
        }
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
        self.move_body_depth(8);
    }

    pub fn emit_pop(&mut self, register_code: RegisterCode) {
        self.emit_bytes(&[0x58 + register_code]);
        self.move_body_depth(-8);
    }

    /// `push r8..r15` (`extended_index` 0 is r8).
    pub fn emit_push_extended(&mut self, extended_index: u8) {
        self.emit_bytes(&[0x41, 0x50 + extended_index]);
        self.move_body_depth(8);
    }

    /// `pop r8..r15`.
    pub fn emit_pop_extended(&mut self, extended_index: u8) {
        self.emit_bytes(&[0x41, 0x58 + extended_index]);
        self.move_body_depth(-8);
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
        let stored_place = StoredPlace::BaseOffset(base_register, base_offset);
        // `mov reg, [base]` and `mov [base], reg`.
        if operation_bytes == [0x48, 0x8B] && self.take_stored_word(register_code, stored_place) {
            return;
        }
        let is_store = operation_bytes == [0x48, 0x89];
        self.check_stored_end();
        self.emit_bytes(operation_bytes);
        let register_bits = (register_code << 3) | base_register;
        // rbp has no form without an offset.
        if base_offset == 0 && base_register != RBP_REGISTER {
            self.emit_bytes(&[register_bits]);
        } else {
            self.emit_bytes(&[0x40 | register_bits, base_offset]);
        }
        if is_store {
            self.note_stored_word(stored_place, Some(register_code));
        }
    }

    /// `movzx reg32, byte [rbx + disp]`.
    pub fn emit_load_byte(&mut self, register_code: RegisterCode, memory_offset: u32) {
        if let Some(stored_register @ ..=RBX_REGISTER) =
            self.find_stored_register(StoredPlace::FieldOffset(memory_offset))
        {
            // movzx reg32, reg8
            self.emit_bytes(&[0x0F, 0xB6, 0xC0 | (register_code << 3) | stored_register]);
            return;
        }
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
        if let Ok(short_value) = i8::try_from(constant_value) {
            self.emit_field_operation((&[], 0x48), &[0x83], 7, memory_offset);
            self.emit_bytes(&[short_value as u8]);
            return;
        }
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
            self.note_line_jump();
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
    /// `push rbp; mov rbp, rsp; and rsp, -16; call; mov rsp, rbp; pop rbp`,
    /// only `call` in a block, where it is aligned
    /// ([`CodeAssembler::begin_body`]), and `push rbp; call; pop rbp` where 8
    /// more bytes are on the stack.
    /// rax, rcx, rdx, rsi, rdi and r8 to r11 may change; rbx does not.
    pub fn emit_call_address(&mut self, target_address: u64) {
        if let Some(body_depth) = self.body_depth {
            let is_aligned = body_depth.rem_euclid(16) == 0;
            if !is_aligned {
                debug_assert_eq!(body_depth.rem_euclid(16), 8);
                self.emit_bytes(&[0x55]); // push rbp
            }
            self.emit_bytes(&[0xE8]);
            self.runtime_fixups
                .push((self.find_position(), target_address));
            self.emit_bytes(&[0; 4]);
            if !is_aligned {
                self.emit_bytes(&[0x5D]); // pop rbp
            }
            return;
        }
        self.emit_bytes(&[0x55, 0x48, 0x89, 0xE5, 0x48, 0x83, 0xE4, 0xF0, 0xE8]);
        self.runtime_fixups
            .push((self.find_position(), target_address));
        self.emit_bytes(&[0; 4]);
        self.emit_bytes(&[0xC9]); // leave: mov rsp, rbp; pop rbp
    }

    /// `jmp` to an absolute address (a routine of the runtime).
    pub fn emit_jump_address(&mut self, target_address: u64) {
        self.emit_bytes(&[0xE9]);
        self.runtime_fixups
            .push((self.find_position(), target_address));
        self.emit_bytes(&[0; 4]);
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
        self.join_cold_code();
        for (fixup_offset, target_address) in std::mem::take(&mut self.runtime_fixups) {
            let relative_offset =
                target_address as i64 - (code_address as i64 + fixup_offset as i64 + 4);
            let relative_offset = i32::try_from(relative_offset).expect("code under 2 GiB");
            self.code_bytes[fixup_offset..fixup_offset + 4]
                .copy_from_slice(&relative_offset.to_le_bytes());
        }
        for (fixup_offset, code_label) in self.follow_jumps() {
            let target_offset = self.find_label_offset(code_label);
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
            .map(|code_label| code_address + self.find_label_offset(*code_label) as u64)
            .collect();
        (self.code_bytes, label_addresses)
    }

    /// Puts the cold code after the rest: every position is one of
    /// `code_bytes` then. Gives where it starts.
    fn join_cold_code(&mut self) -> usize {
        assert!(!self.is_cold, "cold code was ended");
        let hot_size = self.code_bytes.len();
        let cold_bytes = std::mem::take(&mut self.cold_bytes);
        self.code_bytes.extend_from_slice(&cold_bytes);
        let place_position = |code_position: &mut usize| {
            if *code_position & COLD_POSITION_FLAG != 0 {
                *code_position = hot_size + (*code_position & !COLD_POSITION_FLAG);
            }
        };
        self.label_offsets
            .iter_mut()
            .flatten()
            .for_each(place_position);
        for (fixup_offset, _) in &mut self.jump_fixups {
            place_position(fixup_offset);
        }
        for (fixup_offset, _) in &mut self.address_fixups {
            place_position(fixup_offset);
        }
        for (fixup_offset, _) in &mut self.runtime_fixups {
            place_position(fixup_offset);
        }
        hot_size
    }

    fn find_label_offset(&self, code_label: CodeLabel) -> usize {
        self.label_offsets[code_label.0].expect("every label is placed")
    }

    /// Every offset to a label, with the label it goes to in the end: a
    /// jump to a `jmp` goes straight to where that one goes. The cold
    /// code was joined.
    fn follow_jumps(&mut self) -> Vec<(usize, CodeLabel)> {
        // Where each `jmp rel32` to a label starts, and its label.
        let jump_labels: std::collections::HashMap<usize, CodeLabel> = self
            .jump_fixups
            .iter()
            .filter(|(fixup_offset, _)| {
                *fixup_offset > 0 && self.code_bytes[fixup_offset - 1] == JUMP_OPCODE
            })
            .map(|&(fixup_offset, code_label)| (fixup_offset - 1, code_label))
            .collect();
        let mut jump_fixups = std::mem::take(&mut self.jump_fixups);
        for (_, code_label) in &mut jump_fixups {
            // A few steps at most: a jump to itself stays as it is.
            for _ in 0..8 {
                match jump_labels.get(&self.find_label_offset(*code_label)) {
                    Some(&next_label) => *code_label = next_label,
                    None => break,
                }
            }
        }
        jump_fixups
    }

    /// Writes each jump that goes no farther than one byte of offset says
    /// in 2 bytes, not in 5 or 6, and puts bytes that do nothing before a
    /// conditional jump that would cross two lines of [`CODE_LINE_SIZE`]
    /// in the code that is not cold, before the instruction it runs as one
    /// with, but not in a long loop ([`free_long_loops`]). The code starts
    /// a line. Called once, when all of it is
    /// written.
    pub fn shorten_jumps(&mut self) {
        let hot_size = self.join_cold_code();
        let mut jump_fixups = self.follow_jumps();
        jump_fixups.sort_unstable_by_key(|&(fixup_offset, _)| fixup_offset);
        let mut line_jumps = std::mem::take(&mut self.line_jump_items)
            .into_iter()
            .peekable();
        let mut other_fixups = Vec::new();
        let mut jump_items = Vec::new();
        for (fixup_offset, code_label) in jump_fixups {
            let last_byte = self.code_bytes[fixup_offset - 1];
            let jump_size = if last_byte == JUMP_OPCODE {
                PLAIN_JUMP_SIZE
            } else if last_byte & 0xF0 == 0x80
                && fixup_offset > 1
                && self.code_bytes[fixup_offset - 2] == 0x0F
            {
                CONDITIONAL_JUMP_SIZE
            } else {
                // A call, or the address of code.
                other_fixups.push((fixup_offset, code_label));
                continue;
            };
            let end_position = fixup_offset + 4;
            let start_position = end_position - jump_size;
            let line_start = line_jumps
                .next_if(|&(_, jump_position)| jump_position == start_position)
                .map(|(line_start, _)| line_start);
            jump_items.push(JumpItem {
                line_start,
                start_position,
                end_position,
                code_label,
                target_position: self.find_label_offset(code_label),
                is_short: true,
                filling_size: 0,
            });
        }
        assert!(line_jumps.next().is_none(), "every jump has its place");
        free_long_loops(&mut jump_items, hot_size);
        // Each is short until it turns out not to reach its label; one
        // made long moves what comes after it, so all are looked at again.
        let mut moved_places = MovedPlaces::default();
        loop {
            moved_places.arrange_jumps(&mut jump_items);
            let mut has_change = false;
            for jump_item in jump_items.iter_mut().filter(|jump_item| jump_item.is_short) {
                let jump_offset = moved_places.find_short_offset(jump_item);
                if i8::try_from(jump_offset).is_err() {
                    jump_item.is_short = false;
                    has_change = true;
                }
            }
            if !has_change {
                break;
            }
        }
        let long_bytes = std::mem::take(&mut self.code_bytes);
        let mut copied_end = 0;
        for jump_item in &jump_items {
            if let Some(line_start) = jump_item.line_start {
                self.code_bytes
                    .extend_from_slice(&long_bytes[copied_end..line_start]);
                copied_end = line_start;
                self.emit_filling(jump_item.filling_size);
            }
            if !jump_item.is_short {
                continue;
            }
            self.code_bytes
                .extend_from_slice(&long_bytes[copied_end..jump_item.start_position]);
            let jump_offset = moved_places.find_short_offset(jump_item);
            let short_opcode = match long_bytes[jump_item.start_position] {
                JUMP_OPCODE => 0xEB,
                _ => 0x70 | (long_bytes[jump_item.start_position + 1] & 0x0F),
            };
            self.code_bytes
                .extend_from_slice(&[short_opcode, jump_offset as i8 as u8]);
            copied_end = jump_item.end_position;
        }
        self.code_bytes.extend_from_slice(&long_bytes[copied_end..]);
        let return_places: Vec<(CodeLabel, usize)> = std::mem::take(&mut self.return_labels)
            .into_iter()
            .map(|return_label| {
                let last_position = self.find_label_offset(return_label) - 1;
                (return_label, moved_places.find_position(last_position) + 1)
            })
            .collect();
        for label_offset in self.label_offsets.iter_mut().flatten() {
            *label_offset = moved_places.find_position(*label_offset);
        }
        for (return_label, return_position) in return_places {
            self.label_offsets[return_label.0] = Some(return_position);
        }
        self.jump_fixups = jump_items
            .iter()
            .filter(|jump_item| !jump_item.is_short)
            .map(|jump_item| (jump_item.end_position - 4, jump_item.code_label))
            .chain(other_fixups)
            .collect();
        for (fixup_offset, _) in &mut self.jump_fixups {
            *fixup_offset = moved_places.find_position(*fixup_offset);
        }
        for (fixup_offset, _) in &mut self.address_fixups {
            *fixup_offset = moved_places.find_position(*fixup_offset);
        }
        for (fixup_offset, _) in &mut self.runtime_fixups {
            *fixup_offset = moved_places.find_position(*fixup_offset);
        }
    }

    fn emit_filling(&mut self, mut filling_size: usize) {
        while filling_size > 0 {
            let filling_bytes = FILLING_ITEMS[filling_size.min(FILLING_ITEMS.len()) - 1];
            self.code_bytes.extend_from_slice(filling_bytes);
            filling_size -= filling_bytes.len();
        }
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

    /// Before a conditional jump: notes where it starts, with the
    /// instruction it runs as one with if that comes just before, for
    /// [`Self::shorten_jumps`] to keep both in one line.
    fn note_line_jump(&mut self) {
        let jump_position = self.code_bytes.len();
        let start_position = if self.joined_range.1 == jump_position {
            self.joined_range.0
        } else {
            jump_position
        };
        self.line_jump_items.push((start_position, jump_position));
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

/// Takes the bytes before a jump that keep it in one line from the loops
/// whose code is longer than [`LONGEST_LINED_LOOP`], except from the
/// shorter ones in them. A line's jumps matter where the processors that
/// ask for it (Intel's of 2015 to 2019) run the loop's decoded
/// instructions again, and they have no room for those of a longer loop.
/// There the bytes only cost, most on AMD's, which count one instruction
/// for them in a cache the loop has to fit. The code before `hot_size` is
/// what runs most: a jump back from after it is no loop's.
fn free_long_loops(jump_items: &mut [JumpItem], hot_size: usize) {
    // Each loop from the label a jump goes back to, to that jump.
    let mut loop_ranges: Vec<(usize, usize)> = jump_items
        .iter()
        .filter(|jump_item| {
            jump_item.start_position < hot_size
                && jump_item.target_position <= jump_item.start_position
        })
        .map(|jump_item| (jump_item.target_position, jump_item.end_position))
        .collect();
    loop_ranges.sort_unstable();
    let (short_ranges, long_ranges): (Vec<_>, Vec<_>) = loop_ranges
        .into_iter()
        .partition(|(loop_start, loop_end)| loop_end - loop_start <= LONGEST_LINED_LOOP);
    // Whether a jump, in the order of the code, is in one of the ranges.
    let create_check = |code_ranges: Vec<(usize, usize)>| {
        let mut later_ranges = code_ranges.into_iter().peekable();
        let mut covered_end = 0;
        move |jump_position: usize| {
            while let Some((_, loop_end)) =
                later_ranges.next_if(|(loop_start, _)| *loop_start <= jump_position)
            {
                covered_end = covered_end.max(loop_end);
            }
            jump_position < covered_end
        }
    };
    let mut is_in_short = create_check(short_ranges);
    let mut is_in_long = create_check(long_ranges);
    for jump_item in jump_items {
        let start_position = jump_item.start_position;
        if is_in_long(start_position) && !is_in_short(start_position) {
            jump_item.line_start = None;
        }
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

    /// The label after a call stays where the call returns to, whatever
    /// is put before the jump that follows: stack traces look for it.
    #[test]
    fn keeps_return_labels_after_calls() {
        let mut filled_count = 0;
        for head_size in 0..CODE_LINE_SIZE {
            let mut code_assembler = CodeAssembler::default();
            let called_label = code_assembler.create_label();
            let return_label = code_assembler.create_label();
            let jump_label = code_assembler.create_label();
            code_assembler.emit_bytes(&vec![0x90; head_size]);
            code_assembler.emit_call(called_label);
            code_assembler.place_return_label(return_label);
            code_assembler.place_label(jump_label);
            code_assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
            code_assembler.emit_jump_if(EQUAL_CONDITION, called_label);
            code_assembler.place_label(called_label);
            code_assembler.emit_return();
            code_assembler.shorten_jumps();
            let (_, label_addresses) =
                code_assembler.finish_with_labels(0, 0, &[return_label, jump_label]);
            assert_eq!(label_addresses[0], head_size as u64 + 5);
            filled_count += usize::from(label_addresses[1] > label_addresses[0]);
        }
        assert!(filled_count > 0, "some jump had bytes put before it");
    }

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
                0x48, 0x83, 0xBB, 0x20, 0, 0, 0, 2, //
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
                0x48, 0x83, 0xBB, 0x20, 0, 0, 0, 10,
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
            code_assembler.emit_bytes(&[0x90; 23]);
            code_assembler.emit_compare_constant(RAX_REGISTER, 500);
            if is_label_between {
                let between_label = code_assembler.create_label();
                code_assembler.place_label(between_label);
            }
            code_assembler.emit_jump_if(LESS_CONDITION, end_label);
            code_assembler.place_label(end_label);
            code_assembler.emit_return();
            code_assembler.shorten_jumps();
            let code_bytes = code_assembler.finish_code(0, 0);
            let compare_bytes = [0x48, 0x81, 0xF8, 0xF4, 0x01, 0, 0];
            let compare_position = if is_label_between { 23 } else { 32 };
            let jump_position = if is_label_between { 32 } else { 39 };
            assert_eq!(code_bytes[compare_position..][..7], compare_bytes);
            assert_eq!(code_bytes[jump_position..], [0x7C, 0, 0xC3]);
        }
    }

    /// A jump that would cross a line is left where it is in a loop longer
    /// than the processors that ask for lines have room for, and moved in
    /// a short loop there.
    #[test]
    fn frees_long_loops() {
        for (long_size, short_size) in [(200, 0), (6000, 0), (6000, 200)] {
            let mut code_assembler = CodeAssembler::default();
            let [end_label, long_label, short_label] =
                [(); 3].map(|()| code_assembler.create_label());
            code_assembler.place_label(long_label);
            code_assembler.emit_bytes(&vec![0x90; long_size]);
            code_assembler.place_label(short_label);
            code_assembler.emit_bytes(&vec![0x90; short_size]);
            // To one byte before a line's end.
            let line_filling = (2 * CODE_LINE_SIZE - 1) - (long_size + short_size) % CODE_LINE_SIZE;
            code_assembler.emit_bytes(&vec![0x90; line_filling]);
            let jump_position = long_size + short_size + line_filling;
            code_assembler.emit_jump_if(LESS_CONDITION, end_label);
            if short_size != 0 {
                code_assembler.emit_jump_if(LESS_CONDITION, short_label);
            }
            code_assembler.emit_jump(long_label);
            code_assembler.place_label(end_label);
            code_assembler.emit_return();
            code_assembler.shorten_jumps();
            let code_bytes = code_assembler.finish_code(0, 0);
            let is_moved = code_bytes[jump_position] == 0x90;
            assert_eq!(is_moved, long_size < 4096 || short_size != 0);
            assert_eq!(code_bytes[jump_position + usize::from(is_moved)], 0x7C);
        }
    }

    #[test]
    fn calls_with_an_aligned_stack() {
        let write_call = |byte_count: Option<u32>| {
            let mut code_assembler = CodeAssembler::default();
            if let Some(byte_count) = byte_count {
                code_assembler.begin_body();
                code_assembler.emit_move_stack(byte_count, false);
            }
            let moved_size = code_assembler.code_bytes.len();
            code_assembler.emit_call_address(0x40_0000);
            code_assembler.code_bytes[moved_size..].to_vec()
        };
        // In a block the stack is aligned, and 8 more bytes take 8 others.
        assert_eq!(write_call(Some(0)), [0xE8, 0, 0, 0, 0]);
        assert_eq!(write_call(Some(32)), [0xE8, 0, 0, 0, 0]);
        assert_eq!(write_call(Some(24)), [0x55, 0xE8, 0, 0, 0, 0, 0x5D]);
        // Elsewhere nothing is known.
        assert_eq!(
            write_call(None),
            [
                0x55, 0x48, 0x89, 0xE5, 0x48, 0x83, 0xE4, 0xF0, 0xE8, 0, 0, 0, 0, 0xC9
            ]
        );
    }

    #[test]
    fn writes_small_constants_in_a_byte() {
        let mut code_assembler = CodeAssembler::default();
        code_assembler.emit_add_constant(RAX_REGISTER, 127, false);
        code_assembler.emit_add_constant(RAX_REGISTER, 128, true);
        code_assembler.emit_compare_constant(RCX_REGISTER, -128);
        code_assembler.emit_multiply_constant(-3);
        code_assembler.emit_multiply_constant(1000);
        assert_eq!(
            code_assembler.code_bytes,
            [
                0x48, 0x83, 0xC0, 0x7F, // add rax, 127
                0x48, 0x81, 0xE8, 0x80, 0, 0, 0, // sub rax, 128
                0x48, 0x83, 0xF9, 0x80, // cmp rcx, -128
                0x48, 0x6B, 0xC0, 0xFD, // imul rax, rax, -3
                0x48, 0x69, 0xC0, 0xE8, 0x03, 0, 0, // imul rax, rax, 1000
            ]
        );
    }

    /// What follows a store reads the word from its register, as long as
    /// nothing but stores to other places came between, and no jump lands
    /// there.
    #[test]
    fn reads_stored_words_from_registers() {
        let write_code = |write_items: &dyn Fn(&mut CodeAssembler)| {
            let mut code_assembler = CodeAssembler::default();
            code_assembler.emit_store_memory(0x1000, RAX_REGISTER);
            code_assembler.emit_store_memory(0x1008, RCX_REGISTER);
            let stored_size = code_assembler.code_bytes.len();
            write_items(&mut code_assembler);
            code_assembler.code_bytes[stored_size..].to_vec()
        };
        let load_bytes = [0x48, 0x8B, 0x83, 0x00, 0x10, 0x00, 0x00];
        // The same registers: nothing to do. Another: a copy.
        assert_eq!(
            write_code(&|code_assembler| {
                code_assembler.emit_load_memory(RCX_REGISTER, 0x1008);
                code_assembler.emit_load_memory(RAX_REGISTER, 0x1000);
                code_assembler.emit_load_memory(RDX_REGISTER, 0x1000);
            }),
            [0x48, 0x89, 0xC2]
        );
        assert_eq!(
            write_code(&|code_assembler| code_assembler.emit_compare_byte(0x1008, 6)),
            [0x80, 0xF9, 0x06]
        );
        assert_eq!(
            write_code(&|code_assembler| code_assembler.emit_load_byte(RDX_REGISTER, 0x1008)),
            [0x0F, 0xB6, 0xD1]
        );
        // A constant beside them leaves both known, and one over a word, or
        // over half of it, that one unknown.
        for (constant_offset, is_known) in [(0x1010, true), (0x1000, false), (0xFFC, false)] {
            let code_bytes = write_code(&|code_assembler| {
                code_assembler.emit_store_constant(constant_offset, 0);
                code_assembler.emit_load_memory(RAX_REGISTER, 0x1000);
            });
            assert_eq!(!code_bytes.ends_with(&load_bytes), is_known);
        }
        // A label, another instruction, a word reached in another way.
        let write_label = |code_assembler: &mut CodeAssembler| {
            let code_label = code_assembler.create_label();
            code_assembler.place_label(code_label);
        };
        let load_register = |code_assembler: &mut CodeAssembler| {
            code_assembler.emit_load_constant(RAX_REGISTER, 1);
        };
        let store_pointed = |code_assembler: &mut CodeAssembler| {
            code_assembler.emit_base_operation(&[0x48, 0x89], RSI_REGISTER, RDX_REGISTER, 0);
        };
        let write_items: [&dyn Fn(&mut CodeAssembler); 3] =
            [&write_label, &load_register, &store_pointed];
        for write_item in write_items {
            let code_bytes = write_code(&|code_assembler| {
                write_item(code_assembler);
                code_assembler.emit_load_memory(RAX_REGISTER, 0x1000);
            });
            assert!(code_bytes.ends_with(&load_bytes));
        }
        // Through a register, by its offsets.
        let mut code_assembler = CodeAssembler::default();
        for (stored_register, base_offset) in [(RAX_REGISTER, 0), (RCX_REGISTER, 8)] {
            code_assembler.emit_base_operation(
                &[0x48, 0x89],
                stored_register,
                RDX_REGISTER,
                base_offset,
            );
        }
        let stored_size = code_assembler.code_bytes.len();
        for (loaded_register, base_offset) in [(RCX_REGISTER, 8), (RAX_REGISTER, 0)] {
            code_assembler.emit_base_operation(
                &[0x48, 0x8B],
                loaded_register,
                RDX_REGISTER,
                base_offset,
            );
        }
        assert_eq!(code_assembler.code_bytes.len(), stored_size);
    }

    /// Jumps near and far, forward and back, from the code and the cold
    /// code: each still lands on its label, the near ones in 2 bytes, and
    /// no conditional jump of the code crosses two lines.
    #[test]
    fn lands_shortened_jumps() {
        const LABEL_COUNT: usize = 400;
        const MARK_OPCODE: u8 = 0xB8; // mov eax, imm32
        let mut code_assembler = CodeAssembler::default();
        let mark_labels: Vec<CodeLabel> = (0..LABEL_COUNT)
            .map(|_| code_assembler.create_label())
            .collect();
        let mut random_state = 12345u32;
        let mut give_random = |most_value: usize| {
            random_state = random_state.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (random_state >> 16) as usize % most_value
        };
        let mut wanted_items = Vec::new();
        for (mark_index, &mark_label) in mark_labels.iter().enumerate() {
            code_assembler.place_label(mark_label);
            code_assembler.emit_bytes(&[MARK_OPCODE]);
            code_assembler.emit_bytes(&(mark_index as u32).to_le_bytes());
            let is_cold = give_random(4) == 0;
            if is_cold {
                code_assembler.begin_cold_code();
            }
            for _ in 0..give_random(4) {
                let target_index = match give_random(8) {
                    0 => give_random(LABEL_COUNT),
                    near_step => (mark_index + near_step).clamp(3, LABEL_COUNT + 2) - 3,
                };
                code_assembler.emit_compare_constant(RAX_REGISTER, target_index as i32);
                code_assembler.emit_jump_if(LESS_CONDITION, mark_labels[target_index]);
                wanted_items.push((is_cold, target_index as u32));
            }
            if is_cold {
                code_assembler.emit_jump(mark_label);
                wanted_items.push((true, mark_index as u32));
                code_assembler.end_cold_code();
            }
        }
        code_assembler.emit_return();
        let long_size = code_assembler.find_code_size();
        code_assembler.shorten_jumps();
        assert!(code_assembler.find_code_size() < long_size);
        let hot_size = code_assembler.find_label_offset(mark_labels[LABEL_COUNT - 1]);
        let code_bytes = code_assembler.finish_code(0, 0);
        let read_number = |position: usize| {
            i32::from_le_bytes(code_bytes[position..position + 4].try_into().unwrap())
        };
        // The jumps in the order they are in the code, then in the cold
        // code: where each lands.
        let mut landed_items = Vec::new();
        let mut code_position = 0;
        while code_position < code_bytes.len() {
            let start_position = code_position;
            let (instruction_size, jump_offset) = match code_bytes[code_position..] {
                [0x7C | 0xEB, short_offset, ..] => (2, Some(i32::from(short_offset as i8))),
                [0x0F, 0x8C, ..] => (6, Some(read_number(code_position + 2))),
                [JUMP_OPCODE, ..] => (5, Some(read_number(code_position + 1))),
                [MARK_OPCODE, ..] => (5, None),
                [0x48, 0x83, ..] => (4, None),
                [0x48, 0x81, ..] => (7, None),
                [0xC3, ..] => (1, None),
                _ => {
                    let filling_size = FILLING_ITEMS
                        .iter()
                        .rev()
                        .find(|filling_bytes| {
                            code_bytes[code_position..].starts_with(filling_bytes)
                        })
                        .expect("an instruction the test writes")
                        .len();
                    (filling_size, None)
                }
            };
            code_position += instruction_size;
            let Some(jump_offset) = jump_offset else {
                continue;
            };
            let landed_position = (code_position as i64 + i64::from(jump_offset)) as usize;
            assert_eq!(code_bytes[landed_position], MARK_OPCODE);
            landed_items.push(read_number(landed_position + 1) as u32);
            if start_position < hot_size {
                assert_eq!(
                    start_position / CODE_LINE_SIZE,
                    code_position / CODE_LINE_SIZE
                );
            }
            if instruction_size > SHORT_JUMP_SIZE {
                assert!(i8::try_from(jump_offset).is_err());
            }
        }
        wanted_items.sort_by_key(|&(is_cold, _)| is_cold);
        let wanted_marks: Vec<u32> = wanted_items.iter().map(|&(_, mark)| mark).collect();
        assert_eq!(landed_items, wanted_marks);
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
