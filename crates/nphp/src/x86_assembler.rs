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
pub const RSI_REGISTER: RegisterCode = 6;
pub const RDI_REGISTER: RegisterCode = 7;

/// Condition codes for `jcc`.
pub const OVERFLOW_CONDITION: u8 = 0x0;
pub const BELOW_EQUAL_CONDITION: u8 = 0x6;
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
pub const ADD_OPCODE: u8 = 0x01;
pub const SUB_OPCODE: u8 = 0x29;
pub const XOR_OPCODE: u8 = 0x31;
pub const CMP_OPCODE: u8 = 0x39;
pub const MOV_OPCODE: u8 = 0x89;
pub const TEST_OPCODE: u8 = 0x85;
pub const FLOAT_ADD_OPCODE: u8 = 0x58;
pub const FLOAT_MULTIPLY_OPCODE: u8 = 0x59;
pub const FLOAT_SUBTRACT_OPCODE: u8 = 0x5C;
pub const FLOAT_DIVIDE_OPCODE: u8 = 0x5E;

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
}

impl CodeAssembler {
    pub fn create_label(&mut self) -> CodeLabel {
        self.label_offsets.push(None);
        CodeLabel(self.label_offsets.len() - 1)
    }

    pub fn place_label(&mut self, code_label: CodeLabel) {
        self.label_offsets[code_label.0] = Some(self.code_bytes.len());
    }

    pub fn emit_bytes(&mut self, byte_items: &[u8]) {
        self.code_bytes.extend_from_slice(byte_items);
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
        self.emit_bytes(&[0xC6, 0x83]);
        self.emit_bytes(&memory_offset.to_le_bytes());
        self.emit_bytes(&[byte_value]);
    }

    /// `mov qword [rbx + disp], simm32`.
    pub fn emit_store_constant(&mut self, memory_offset: u32, constant_value: i32) {
        self.emit_bytes(&[0x48, 0xC7, 0x83]);
        self.emit_bytes(&memory_offset.to_le_bytes());
        self.emit_bytes(&constant_value.to_le_bytes());
    }

    /// `cmp byte [rbx + disp], 0`.
    pub fn emit_compare_byte_zero(&mut self, memory_offset: u32) {
        self.emit_compare_byte(memory_offset, 0);
    }

    /// `cmp byte [rbx + offset], value`.
    pub fn emit_compare_byte(&mut self, memory_offset: u32, byte_value: u8) {
        self.emit_bytes(&[0x80, 0xBB]);
        self.emit_bytes(&memory_offset.to_le_bytes());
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
            .push((self.code_bytes.len(), data_offset));
        self.emit_bytes(&[0; 4]);
    }

    /// `op target, source` for the `op r/m64, r64` opcodes above.
    pub fn emit_register_operation(
        &mut self,
        operation_opcode: u8,
        target_register: RegisterCode,
        source_register: RegisterCode,
    ) {
        self.emit_bytes(&[
            0x48,
            operation_opcode,
            0xC0 | (source_register << 3) | target_register,
        ]);
    }

    /// `add reg, imm8` (sign-extended).
    pub fn emit_add_small(&mut self, register_code: RegisterCode, small_value: i8) {
        self.emit_bytes(&[0x48, 0x83, 0xC0 | register_code, small_value as u8]);
    }

    /// `cmp reg, simm32`.
    pub fn emit_compare_constant(&mut self, register_code: RegisterCode, constant_value: i32) {
        self.emit_bytes(&[0x48, 0x81, 0xF8 | register_code]);
        self.emit_bytes(&constant_value.to_le_bytes());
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

    /// `movzx reg32, byte [rbx + disp]`.
    pub fn emit_load_byte(&mut self, register_code: RegisterCode, memory_offset: u32) {
        self.emit_bytes(&[0x0F, 0xB6, 0x80 | (register_code << 3) | RBX_REGISTER]);
        self.emit_bytes(&memory_offset.to_le_bytes());
    }

    /// `mov byte [rbx + disp], reg8`, with the encoding's 8-bit register
    /// numbers (no REX): 0 al, 1 cl, 2 dl, 4 ah, 6 dh.
    pub fn emit_store_low_byte(&mut self, memory_offset: u32, byte_register: u8) {
        self.emit_bytes(&[0x88, 0x80 | (byte_register << 3) | RBX_REGISTER]);
        self.emit_bytes(&memory_offset.to_le_bytes());
    }

    /// `cmp qword [rbx + disp], simm32`.
    pub fn emit_compare_memory_constant(&mut self, memory_offset: u32, constant_value: i32) {
        self.emit_bytes(&[0x48, 0x81, 0xB8 | RBX_REGISTER]);
        self.emit_bytes(&memory_offset.to_le_bytes());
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
            .push((self.code_bytes.len(), data_offset));
        self.emit_bytes(&[0; 4]);
    }

    pub fn emit_jump(&mut self, code_label: CodeLabel) {
        self.emit_bytes(&[0xE9]);
        self.emit_label_offset(code_label);
    }

    pub fn emit_jump_if(&mut self, condition_code: u8, code_label: CodeLabel) {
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
        self.emit_bytes(&[
            0xF2,
            0x48,
            0x0F,
            0x2A,
            0x80 | (float_register << 3) | RBX_REGISTER,
        ]);
        self.emit_bytes(&memory_offset.to_le_bytes());
    }

    /// `movsd xmm, [rbx + disp]`.
    pub fn emit_load_float(&mut self, float_register: u8, memory_offset: u32) {
        self.emit_bytes(&[
            0xF2,
            0x0F,
            0x10,
            0x80 | (float_register << 3) | RBX_REGISTER,
        ]);
        self.emit_bytes(&memory_offset.to_le_bytes());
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
            .push((self.code_bytes.len(), target_address));
        self.emit_bytes(&[0; 4]);
        self.emit_bytes(&[0x48, 0x89, 0xEC, 0x5D]);
    }

    pub fn emit_return(&mut self) {
        self.emit_bytes(&[0xC3]);
    }

    pub fn emit_syscall(&mut self) {
        self.emit_bytes(&[0x0F, 0x05]);
    }

    /// Fills in every jump and call, and every address of constant data,
    /// which starts at the virtual address `data_address`. Gives the code.
    /// The code, with every jump and address filled in, for code loaded at
    /// `code_address` and constant data at `data_address`.
    pub fn finish_code(mut self, code_address: u64, data_address: u32) -> Vec<u8> {
        for (fixup_offset, target_address) in std::mem::take(&mut self.runtime_fixups) {
            let relative_offset =
                target_address as i64 - (code_address as i64 + fixup_offset as i64 + 4);
            let relative_offset = i32::try_from(relative_offset).expect("code under 2 GiB");
            self.code_bytes[fixup_offset..fixup_offset + 4]
                .copy_from_slice(&relative_offset.to_le_bytes());
        }
        for (fixup_offset, code_label) in std::mem::take(&mut self.jump_fixups) {
            let target_offset = self.label_offsets[code_label.0].expect("every label is placed");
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
        self.code_bytes
    }

    fn emit_memory_operation(
        &mut self,
        operation_opcode: u8,
        register_code: RegisterCode,
        memory_offset: u32,
    ) {
        // mod 10 (disp32), base rbx.
        self.emit_bytes(&[
            0x48,
            operation_opcode,
            0x80 | (register_code << 3) | RBX_REGISTER,
        ]);
        self.emit_bytes(&memory_offset.to_le_bytes());
    }

    fn emit_label_offset(&mut self, code_label: CodeLabel) {
        self.jump_fixups.push((self.code_bytes.len(), code_label));
        self.emit_bytes(&[0; 4]);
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
                0x0F, 0x9C, 0xC0, 0x0F, 0xB6, 0xC0,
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
                0x48, 0xC1, 0xEA, 0x20,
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
