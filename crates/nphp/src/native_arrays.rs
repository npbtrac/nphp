//! How a compiled program reads and writes the elements of arrays: where
//! they are, in the code itself, when the array has a place for the key
//! and is the variable's own. Whatever else there is to do (a key that is
//! added, an array to copy, PHP's messages) is the runtime's, from the
//! start: the code here changes nothing before it knows it can do it all.
//!
//! The registers, while an element is looked for: rax is the array's block
//! (`array_blocks.rs`), then rdx the element; its value is rax and its
//! type rcx while they are copied.

use super::*;
use crate::array_blocks::{
    ARRAY_HEADER_SIZE, ARRAY_ITEM_SIZE, ArrayValue, BLOCK_FORM_OFFSET, ELEMENT_COUNT_OFFSET,
    KEY_MARKS_OFFSET, MOST_HINTED_PLACES, MOST_KEPT_ROOM, NEXT_KEY_BITS, NEXT_KEY_OFFSET,
    NO_NEXT_KEY, POINTER_PLACE_OFFSET, ROOM_COUNT_OFFSET, SHARED_FORM, TABLE_FORM, TEXT_KEYS_MARK,
    USED_COUNT_OFFSET,
};
use crate::array_paths::PathAction;
use crate::key_texts::{KEPT_KEY_COUNT, KeptKey};
use crate::native_layout::{
    KEPT_KEYS_ADDRESS, NUMBER_HINT_COUNT, NUMBER_HINTS_FIELD, REFERENCE_TAG, TEXT_HEADER_SIZE,
    TEXT_LENGTH_OFFSET, TEXT_SIZE_OFFSET, WALK_ADDS_KEY, WALK_STEPS_DOWN,
};
use crate::reference_blocks::HELD_VALUE_OFFSET;
use crate::value_rules::{OffsetReadKind, PointerUse, StepDirection, find_text_key};

/// `mov r64, [base + disp8]` and the like, for
/// [`CodeAssembler::emit_base_operation`].
pub(super) const LOAD_WORD: &[u8] = &[0x48, 0x8B];
pub(super) const STORE_WORD: &[u8] = &[0x48, 0x89];
pub(super) const LOAD_HALF: &[u8] = &[0x8B];
pub(super) const COMPARE_HALF: &[u8] = &[0x3B];
/// With the operation in the register's place: `inc` 0, `cmp` 7.
const STEP_WORD: &[u8] = &[0x48, 0xFF];
const STEP_HALF: &[u8] = &[0xFF];
const CONSTANT_BYTE: &[u8] = &[0x80];
const CONSTANT_HALF: &[u8] = &[0x83];
const CONSTANT_WORD: &[u8] = &[0x48, 0x83];
pub(super) const COMPARE_WORD: &[u8] = &[0x48, 0x3B];
const LOAD_ADDRESS: &[u8] = &[0x48, 0x8D];
/// `mov qword [base + offset], imm32`, with the operation number 0.
const CONSTANT_STORE: &[u8] = &[0x48, 0xC7];
const COMPARE_NUMBER: RegisterCode = 7;
const STEP_NUMBER: RegisterCode = 0;

const TAG_OFFSET: u8 = CELL_TAG_OFFSET as u8;
/// The largest key written in the script whose place in a list is worked
/// out when compiling.
const MOST_WRITTEN_PLACE: i64 = 1 << 24;
/// The largest block of a string that waits in a temporary slot for the
/// next one made there ([`NativeCompiler::emit_item_store`]): the two
/// smallest sizes of blocks.
const SWAPPED_BLOCK_SIZE: u8 = 64;
/// The most values of a list that [`NativeCompiler::emit_list_refill`]
/// writes itself, and the most it looks at to let go of them.
const MOST_WRITTEN_VALUES: usize = 4;
const MOST_SCANNED_VALUES: u8 = 16;

/// A loop whose turn is one step on a list, as
/// `for (...; $key < <limit>; $key++) { $list[] = $other + $key; }` or
/// `{ $total += $list[$key]; }`: its usual turns are the runtime's, at
/// once ([`NativeCompiler::emit_list_turns`]).
#[derive(Debug, Clone, Copy)]
pub(super) struct ListTurns {
    /// The runtime's routine for these turns.
    routine_address: u64,
    key_slot: u32,
    /// Where the list, `$other` or `$total`, the temporary value and the
    /// limit are, each as its distance in slots from the counter, 16 bits
    /// each; the limit's is 0 when it is a number.
    slot_offsets: u64,
    limit_number: i64,
    /// The instruction after the loop.
    pub(super) end_index: usize,
}

impl ListTurns {
    /// The loop that begins at `head_index`, when it is such a one.
    pub(super) fn find_turns(
        instruction_items: &[CodeInstruction],
        head_index: usize,
    ) -> Option<ListTurns> {
        let (routine_address, turn_slots, step_index) = match (
            *instruction_items.get(head_index)?,
            *instruction_items.get(head_index + 1)?,
            *instruction_items.get(head_index + 2)?,
        ) {
            (
                CodeInstruction::ArithmeticValue {
                    arithmetic_operator: ArithmeticOperator::AddOperator,
                    target_slot,
                    left_operand: ValueOperand::SlotValue(left_slot),
                    right_operand: ValueOperand::SlotValue(right_slot),
                },
                CodeInstruction::ChangePath {
                    result_slot: NO_RESULT_SLOT,
                    container_slot,
                    stored_operand: StoredOperand::SlotValue(stored_slot),
                    path_action: PathAction::StoreValue,
                    key_count: 1,
                    ..
                },
                CodeInstruction::PathKey { key_operand: None },
            ) if stored_slot == target_slot => (
                NPHP_APPEND_TURNS_ADDRESS,
                [container_slot, left_slot, right_slot, target_slot],
                head_index + 3,
            ),
            (
                CodeInstruction::ReadOffset {
                    target_slot,
                    container_operand: ValueOperand::SlotValue(container_slot),
                    key_operand: ValueOperand::SlotValue(key_slot),
                    read_kind: OffsetReadKind::PlainRead,
                    is_compared: false,
                },
                CodeInstruction::ArithmeticValue {
                    arithmetic_operator: ArithmeticOperator::AddOperator,
                    target_slot: total_slot,
                    left_operand: ValueOperand::SlotValue(left_slot),
                    right_operand: ValueOperand::SlotValue(right_slot),
                },
                _,
            ) if (left_slot == total_slot && right_slot == target_slot)
                || (left_slot == target_slot && right_slot == total_slot) =>
            {
                (
                    NPHP_ADD_TURNS_ADDRESS,
                    [container_slot, total_slot, key_slot, target_slot],
                    head_index + 2,
                )
            }
            _ => return None,
        };
        let (
            CodeInstruction::StepSlot {
                variable_slot: key_slot,
                step_direction: StepDirection::StepUp,
            },
            CodeInstruction::JumpIfLess {
                left_operand: ValueOperand::SlotValue(compared_slot),
                right_operand,
                target_index,
            },
        ) = (
            *instruction_items.get(step_index)?,
            *instruction_items.get(step_index + 1)?,
        )
        else {
            return None;
        };
        // The counter is one of the two a sum of the first kind adds.
        let [list_slot, first_slot, second_slot, target_slot] = turn_slots;
        let other_slot = match (first_slot == key_slot, second_slot == key_slot) {
            (true, false) => second_slot,
            (false, true) => first_slot,
            _ => return None,
        };
        let (limit_slot, limit_number) = match right_operand {
            ValueOperand::ConstantValue(limit_number) => (None, limit_number),
            ValueOperand::SlotValue(limit_slot) => (Some(limit_slot), 0),
            ValueOperand::ConstantItem(_) => return None,
        };
        let is_other_named = [list_slot, target_slot, other_slot]
            .iter()
            .any(|&named_slot| named_slot == key_slot || Some(named_slot) == limit_slot);
        if compared_slot != key_slot
            || target_index as usize != head_index
            || is_other_named
            || list_slot == target_slot
            || list_slot == other_slot
            || target_slot == other_slot
        {
            return None;
        }
        let mut slot_offsets = 0;
        for (place_index, named_slot) in [
            Some(list_slot),
            Some(other_slot),
            Some(target_slot),
            limit_slot,
        ]
        .into_iter()
        .enumerate()
        {
            let Some(named_slot) = named_slot else {
                continue;
            };
            let slot_offset = i16::try_from(i64::from(named_slot) - i64::from(key_slot)).ok()?;
            slot_offsets |= u64::from(slot_offset as u16) << (16 * place_index);
        }
        Some(ListTurns {
            routine_address,
            key_slot,
            slot_offsets,
            limit_number,
            end_index: step_index + 2,
        })
    }
}

/// `foreach ($list as $key => $value) { $total += $value; }`: its usual
/// turns are the runtime's, at once ([`NativeCompiler::emit_walk_turns`]).
/// The body may add the key instead, step a counter by one first, or
/// begin with `if ($value < $limit) { break; }`.
#[derive(Debug, Clone, Copy)]
pub(super) struct WalkTurns {
    list_slot: u32,
    /// Where the value, the key, the total and the counter are, each as
    /// its distance in slots from the list, 16 bits each; 0 for a key or
    /// a counter there is none of.
    slot_offsets: u64,
    /// The limit's distance in its lowest 16 bits, 0 for none, then
    /// [`WALK_ADDS_KEY`] and [`WALK_STEPS_DOWN`].
    turn_shape: u64,
    /// The instruction after the loop.
    pub(super) end_index: usize,
}

impl WalkTurns {
    /// The loop whose [`CodeInstruction::WalkNext`] is at `walk_index`,
    /// when it is such a one.
    pub(super) fn find_turns(
        instruction_items: &[CodeInstruction],
        walk_index: usize,
    ) -> Option<WalkTurns> {
        let CodeInstruction::WalkNext {
            list_slot,
            value_slot,
            key_slot,
            target_index,
        } = *instruction_items.get(walk_index)?
        else {
            return None;
        };
        let body_index = target_index as usize;
        let add_index = walk_index.checked_sub(1)?;
        let CodeInstruction::ArithmeticValue {
            arithmetic_operator: ArithmeticOperator::AddOperator,
            target_slot: total_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::SlotValue(right_slot),
        } = *instruction_items.get(add_index)?
        else {
            return None;
        };
        let added_slot = match (left_slot == total_slot, right_slot == total_slot) {
            (true, false) => right_slot,
            (false, true) => left_slot,
            _ => return None,
        };
        let adds_key = added_slot == key_slot && key_slot != NO_RESULT_SLOT;
        if !adds_key && added_slot != value_slot {
            return None;
        }
        let (count_slot, limit_slot, steps_down) =
            match *instruction_items.get(body_index..add_index)? {
                [] => (None, None, false),
                [
                    CodeInstruction::StepSlot {
                        variable_slot,
                        step_direction,
                    },
                ] => (
                    Some(variable_slot),
                    None,
                    step_direction == StepDirection::StepDown,
                ),
                // `if ($value < $limit) { break; }`.
                [
                    CodeInstruction::JumpIfCompare {
                        comparison_operator: ComparisonOperator::IsLess,
                        jump_when: false,
                        left_operand: ValueOperand::SlotValue(compared_slot),
                        right_operand: ValueOperand::SlotValue(limit_slot),
                        target_index: other_index,
                    },
                    CodeInstruction::JumpTo {
                        target_index: left_index,
                    },
                ] if compared_slot == value_slot
                    && other_index as usize == add_index
                    && left_index as usize == walk_index + 1 =>
                {
                    (None, Some(limit_slot), false)
                }
                _ => return None,
            };
        // Each of them is another slot.
        let mut named_slots = vec![list_slot, list_slot.checked_add(1)?, value_slot, total_slot];
        named_slots.extend([count_slot, limit_slot].into_iter().flatten());
        if key_slot != NO_RESULT_SLOT {
            named_slots.push(key_slot);
        }
        let is_apart = named_slots
            .iter()
            .enumerate()
            .all(|(slot_place, named_slot)| !named_slots[..slot_place].contains(named_slot));
        if !is_apart {
            return None;
        }
        let find_offset = |named_slot: Option<u32>| match named_slot {
            Some(named_slot) => i16::try_from(i64::from(named_slot) - i64::from(list_slot))
                .ok()
                .map(|slot_offset| u64::from(slot_offset as u16)),
            None => Some(0),
        };
        let shown_key = (key_slot != NO_RESULT_SLOT).then_some(key_slot);
        let slot_offsets = find_offset(Some(value_slot))?
            | find_offset(shown_key)? << 16
            | find_offset(Some(total_slot))? << 32
            | find_offset(count_slot)? << 48;
        let mut turn_shape = find_offset(limit_slot)?;
        if adds_key {
            turn_shape |= WALK_ADDS_KEY;
        }
        if steps_down {
            turn_shape |= WALK_STEPS_DOWN;
        }
        Some(WalkTurns {
            list_slot,
            slot_offsets,
            turn_shape,
            end_index: walk_index + 1,
        })
    }
}

/// The longest string written in the script that a [`JoinedKeyRead`] joins
/// a number to: the runtime's `MOST_JOINED_KEY`.
const MOST_JOINED_KEY: usize = 24;

/// `target = $container['<text>' . $right]`: a join of a string written
/// in the script and a slot, into a temporary slot that
/// [`find_once_read_texts`] found read only by the read of an element
/// right after, as its key ([`NativeCompiler::emit_joined_key_read`]).
#[derive(Debug, Clone)]
pub(super) struct JoinedKeyRead {
    target_slot: u32,
    container_slot: u32,
    right_slot: u32,
    read_kind: OffsetReadKind,
    left_bytes: Vec<u8>,
}

impl JoinedKeyRead {
    /// The [`JoinedKeyRead`] at `join_index`.
    pub(super) fn find_read(
        bytecode_program: &BytecodeProgram,
        instruction_items: &[CodeInstruction],
        join_index: usize,
    ) -> Option<JoinedKeyRead> {
        let (
            CodeInstruction::JoinValues {
                target_slot: join_slot,
                left_operand: ValueOperand::ConstantItem(constant_index),
                right_operand: ValueOperand::SlotValue(right_slot),
            },
            CodeInstruction::ReadOffset {
                target_slot,
                container_operand: ValueOperand::SlotValue(container_slot),
                key_operand: ValueOperand::SlotValue(key_slot),
                read_kind,
                is_compared: false,
            },
        ) = (
            *instruction_items.get(join_index)?,
            *instruction_items.get(join_index + 1)?,
        )
        else {
            return None;
        };
        if key_slot != join_slot
            || right_slot == join_slot
            || container_slot == join_slot
            || target_slot == join_slot
        {
            return None;
        }
        Some(JoinedKeyRead {
            target_slot,
            container_slot,
            right_slot,
            read_kind,
            left_bytes: find_joined_text(bytecode_program, constant_index)?,
        })
    }
}

/// The constant a key is joined of, as a [`JoinedKeyRead`] and a
/// [`JoinedKeyWrite`] take it: a string that begins as no whole number
/// does (`'8'` is 8).
fn find_joined_text(bytecode_program: &BytecodeProgram, constant_index: u32) -> Option<Vec<u8>> {
    let crate::value_rules::ValueView::TextBytes(left_bytes) =
        view_constant(&bytecode_program.constant_items[constant_index as usize])
    else {
        return None;
    };
    let is_text_key = left_bytes
        .first()
        .is_some_and(|&first_byte| !first_byte.is_ascii_digit() && first_byte != b'-');
    (is_text_key && left_bytes.len() <= MOST_JOINED_KEY).then(|| left_bytes.to_vec())
}

/// `$container['<text>' . $right] = source`, joined and read as a
/// [`JoinedKeyRead`]'s key is ([`NativeCompiler::emit_joined_key_write`]).
#[derive(Debug, Clone)]
pub(super) struct JoinedKeyWrite {
    container_slot: u32,
    right_slot: u32,
    source_operand: ValueOperand,
    is_moved: bool,
    left_bytes: Vec<u8>,
}

impl JoinedKeyWrite {
    /// The [`JoinedKeyWrite`] at `join_index`.
    pub(super) fn find_write(
        bytecode_program: &BytecodeProgram,
        instruction_items: &[CodeInstruction],
        join_index: usize,
    ) -> Option<JoinedKeyWrite> {
        let (
            CodeInstruction::JoinValues {
                target_slot: join_slot,
                left_operand: ValueOperand::ConstantItem(constant_index),
                right_operand: ValueOperand::SlotValue(right_slot),
            },
            CodeInstruction::WriteOffset {
                result_slot: NO_RESULT_SLOT,
                container_slot,
                key_operand: ValueOperand::SlotValue(key_slot),
                stored_operand,
                is_moved,
            },
        ) = (
            *instruction_items.get(join_index)?,
            *instruction_items.get(join_index + 1)?,
        )
        else {
            return None;
        };
        let source_operand = stored_operand.find_operand();
        if key_slot != join_slot
            || [right_slot, container_slot].contains(&join_slot)
            || [join_slot, container_slot]
                .iter()
                .any(|&used_slot| source_operand == ValueOperand::SlotValue(used_slot))
        {
            return None;
        }
        Some(JoinedKeyWrite {
            container_slot,
            right_slot,
            source_operand,
            is_moved,
            left_bytes: find_joined_text(bytecode_program, constant_index)?,
        })
    }
}

/// `target = $left[<key>] . $right[<key>]`: two reads of an element, each
/// into a temporary slot that [`find_once_read_texts`] found read only by
/// the join right after ([`NativeCompiler::emit_joined_items`]).
#[derive(Debug, Clone, Copy)]
pub(super) struct JoinedItems {
    target_slot: u32,
    /// The slot of each element's array, and its key.
    side_items: [(u32, ValueOperand); 2],
}

impl JoinedItems {
    /// The [`JoinedItems`] whose first read is at `read_index`.
    pub(super) fn find_items(
        instruction_items: &[CodeInstruction],
        once_read_items: &[bool],
        read_index: usize,
    ) -> Option<JoinedItems> {
        let find_read =
            |instruction_index: usize| match *instruction_items.get(instruction_index)? {
                CodeInstruction::ReadOffset {
                    target_slot,
                    container_operand: ValueOperand::SlotValue(container_slot),
                    key_operand:
                        key_operand @ (ValueOperand::SlotValue(_) | ValueOperand::ConstantValue(_)),
                    read_kind: OffsetReadKind::PlainRead,
                    is_compared: false,
                } if once_read_items[instruction_index] => {
                    Some((target_slot, (container_slot, key_operand)))
                }
                _ => None,
            };
        let (left_slot, left_item) = find_read(read_index)?;
        let (right_slot, right_item) = find_read(read_index + 1)?;
        let CodeInstruction::JoinValues {
            target_slot,
            left_operand,
            right_operand,
        } = *instruction_items.get(read_index + 2)?
        else {
            return None;
        };
        // The second read may not use what the first one gave, and the
        // arrays have to be there until the join is done.
        let is_apart = left_slot != right_slot
            && right_item.0 != left_slot
            && right_item.1 != ValueOperand::SlotValue(left_slot)
            && left_item.0 != target_slot
            && right_item.0 != target_slot;
        (is_apart
            && left_operand == ValueOperand::SlotValue(left_slot)
            && right_operand == ValueOperand::SlotValue(right_slot))
        .then_some(JoinedItems {
            target_slot,
            side_items: [left_item, right_item],
        })
    }
}

/// The key of an element.
#[derive(Debug, Clone, Copy)]
enum ItemKey {
    WholeNumber(i64),
    /// A string written in the script: its cell in the constant data.
    WrittenText(u32),
    SlotValue(u32),
}

/// Where [`NativeCompiler::emit_table_key`] goes on for each kind of key.
struct TableKeyLabels {
    number_label: CodeLabel,
    block_label: CodeLabel,
    miss_label: CodeLabel,
    ready_label: CodeLabel,
}

/// What a search does about a key that isn't there.
#[derive(Debug, Clone, Copy)]
enum SearchEnd {
    /// It goes on there.
    PlainSearch(CodeLabel),
    /// It makes the element, out of the way, at that label, where a cell
    /// that isn't an array of its own goes too; unless this slot has no
    /// value.
    OpenItem(CodeLabel, Option<u32>),
}

/// A path of keys written to, and what is done where it ends.
pub(super) struct PathChange<'path> {
    pub(super) container_slot: u32,
    /// `None`: `[]`.
    pub(super) key_items: &'path [Option<ValueOperand>],
    pub(super) path_action: PathAction,
    pub(super) source_operand: Option<ValueOperand>,
    pub(super) is_moved: bool,
    pub(super) result_slot: u32,
}

/// How many keys written in the script as strings the program looks
/// elements up by: each keeps the place it found last. Twice as many as the
/// script has: a loop's code may be there twice (`crate::whole_loops`), and
/// keys that share a place would each write over the other's.
pub(super) fn count_place_hints(bytecode_program: &BytecodeProgram) -> u32 {
    let is_text_key = |value_operand: ValueOperand| match value_operand {
        ValueOperand::ConstantItem(constant_index) => matches!(
            bytecode_program.constant_items.get(constant_index as usize),
            Some(ScriptConstant::TextBytes(_))
        ),
        _ => false,
    };
    bytecode_program
        .block_items
        .iter()
        .flat_map(|code_block| &code_block.instruction_items)
        .filter(|code_instruction| match **code_instruction {
            CodeInstruction::ReadOffset { key_operand, .. }
            | CodeInstruction::WriteOffset { key_operand, .. } => is_text_key(key_operand),
            CodeInstruction::PathKey { key_operand } => key_operand.is_some_and(is_text_key),
            CodeInstruction::CallArray {
                function_place,
                argument_items,
                ..
            } => {
                is_key_test(FIRST_ARRAY_FUNCTION - i64::from(function_place))
                    && argument_items[0].find_operand().is_some_and(is_text_key)
            }
            _ => false,
        })
        .count() as u32
        * 2
}

/// Whether the function only says whether an array has a key.
fn is_key_test(function_number: i64) -> bool {
    matches!(function_number, NAMED_KEY_FUNCTION | KEY_EXISTS_FUNCTION)
}

impl NativeCompiler<'_> {
    /// `array_key_exists($key, $array)` of an array and a whole number or a
    /// string: looked for as an element that is read, with no call of the
    /// function. Gives the label of the general way, where nothing was
    /// done yet, and the one where rax and rdx have the value and its
    /// type, which is placed after it.
    pub(super) fn emit_key_test(
        &mut self,
        bytecode_program: &BytecodeProgram,
        function_number: i64,
        argument_items: &[PartOperand],
    ) -> Option<(CodeLabel, CodeLabel)> {
        let [key_operand, array_operand] = argument_items else {
            return None;
        };
        let Some(ValueOperand::SlotValue(array_slot)) = array_operand.find_operand() else {
            return None;
        };
        if !is_key_test(function_number) {
            return None;
        }
        let item_keys = self.find_item_keys(bytecode_program, &[key_operand.find_operand()])?;
        let general_label = self.code_assembler.create_label();
        let given_label = self.code_assembler.create_label();
        let missing_label = self.code_assembler.create_label();
        self.emit_array_load(array_slot, general_label);
        match item_keys[0] {
            ItemKey::SlotValue(key_slot) => {
                self.emit_slot_test(key_slot, (given_label, missing_label), general_label)
            }
            item_key => self.emit_item_search(
                item_key,
                SearchEnd::PlainSearch(missing_label),
                general_label,
            ),
        }
        let assembler = &mut self.code_assembler;
        assembler.emit_load_constant(RAX_REGISTER, 0);
        assembler.emit_load_constant(RDX_REGISTER, i64::from(TRUE_TAG));
        assembler.begin_cold_code();
        assembler.place_label(missing_label);
        assembler.emit_load_constant(RAX_REGISTER, 0);
        assembler.emit_load_constant(RDX_REGISTER, i64::from(FALSE_TAG));
        assembler.emit_jump(given_label);
        assembler.end_cold_code();
        Some((general_label, given_label))
    }

    /// `strlen` of a string in a slot; the labels as
    /// [`Self::emit_end_look`]'s.
    pub(super) fn emit_length_look(
        &mut self,
        function_number: i64,
        argument_items: &[PartOperand],
    ) -> Option<(CodeLabel, CodeLabel)> {
        let [text_operand] = argument_items else {
            return None;
        };
        let Some(ValueOperand::SlotValue(text_slot)) = text_operand.find_operand() else {
            return None;
        };
        if find_part_number(function_number) != TEXT_LENGTH_FUNCTION {
            return None;
        }
        let assembler = &mut self.code_assembler;
        let general_label = assembler.create_label();
        let given_label = assembler.create_label();
        assembler.emit_compare_byte(find_tag_field(self.slot_base, text_slot), TEXT_TAG);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        assembler.emit_load_memory(RAX_REGISTER, find_cell_field(self.slot_base, text_slot));
        assembler.emit_base_operation(
            LOAD_HALF,
            RAX_REGISTER,
            RAX_REGISTER,
            TEXT_LENGTH_OFFSET as u8,
        );
        assembler.emit_load_constant(RDX_REGISTER, i64::from(INTEGER_TAG));
        Some((general_label, given_label))
    }

    /// `array_key_first`, `array_key_last`, `array_first`, `array_last` and
    /// `array_is_list` of an array in a variable, read from its block with
    /// no call. The general way has the rest: an array with no element or
    /// with places that have none, a string or an array as what is given,
    /// and references. The labels are [`Self::emit_key_test`]'s.
    pub(super) fn emit_end_look(
        &mut self,
        function_number: i64,
        argument_items: &[PartOperand],
    ) -> Option<(CodeLabel, CodeLabel)> {
        let [array_operand] = argument_items else {
            return None;
        };
        let Some(ValueOperand::SlotValue(array_slot)) = array_operand.find_operand() else {
            return None;
        };
        if !matches!(
            function_number,
            FIRST_KEY_FUNCTION
                | LAST_KEY_FUNCTION
                | FIRST_VALUE_FUNCTION
                | LAST_VALUE_FUNCTION
                | IS_LIST_FUNCTION
        ) {
            return None;
        }
        let general_label = self.code_assembler.create_label();
        let given_label = self.code_assembler.create_label();
        self.emit_array_load(array_slot, general_label);
        let assembler = &mut self.code_assembler;
        if matches!(function_number, FIRST_VALUE_FUNCTION | LAST_VALUE_FUNCTION) {
            emit_end_value(assembler, function_number, general_label);
            return Some((general_label, given_label));
        }
        emit_form_compare(assembler);
        if function_number == LAST_KEY_FUNCTION {
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        } else {
            let table_label = assembler.create_label();
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, table_label);
            assembler.begin_cold_code();
            assembler.place_label(table_label);
            emit_first_key(assembler, function_number, (general_label, given_label));
            assembler.end_cold_code();
        }
        let load_count = |assembler: &mut CodeAssembler, count_offset: usize| {
            assembler.emit_base_operation(
                LOAD_HALF,
                RCX_REGISTER,
                RAX_REGISTER,
                count_offset as u8,
            );
        };
        // A list whose places all have an element has the keys from 0 on.
        load_count(assembler, USED_COUNT_OFFSET);
        assembler.emit_base_operation(
            COMPARE_HALF,
            RCX_REGISTER,
            RAX_REGISTER,
            ELEMENT_COUNT_OFFSET as u8,
        );
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        if function_number != IS_LIST_FUNCTION {
            assembler.emit_bytes(&[0x85, 0xC9]); // test ecx, ecx
            assembler.emit_jump_if(EQUAL_CONDITION, general_label);
        }
        let value_tag = if function_number == IS_LIST_FUNCTION {
            TRUE_TAG
        } else {
            INTEGER_TAG
        };
        if function_number == LAST_KEY_FUNCTION {
            assembler.emit_bytes(&[0x8D, 0x41, 0xFF]); // lea eax, [rcx-1]
        } else {
            assembler.emit_load_constant(RAX_REGISTER, 0);
        }
        assembler.emit_load_constant(RDX_REGISTER, i64::from(value_tag));
        Some((general_label, given_label))
    }

    /// Whether the array rax points at has the key of a slot: on to
    /// `given_label` with the answer in rax and rdx, to `missing_label` with
    /// none, or past it when a list has it. In a table, whose keys are as
    /// often not there as they are, nothing is looked at where the last
    /// key was found.
    fn emit_slot_test(
        &mut self,
        key_slot: u32,
        (given_label, missing_label): (CodeLabel, CodeLabel),
        general_label: CodeLabel,
    ) {
        const _: () = assert!(TRUE_TAG == FALSE_TAG + 1);
        let emit_table_test = |assembler: &mut CodeAssembler, routine_address: u64| {
            assembler.emit_register_operation(MOV_OPCODE, RDI_REGISTER, RAX_REGISTER);
            assembler.emit_call_address(routine_address);
            assembler.emit_bytes(&[0x8D, 0x50, FALSE_TAG]); // lea edx, [rax+imm8]
            assembler.emit_load_constant(RAX_REGISTER, 0);
            assembler.emit_jump(given_label);
        };
        let key_field = find_cell_field(self.slot_base, key_slot);
        let tag_field = find_tag_field(self.slot_base, key_slot);
        let is_whole = self.is_surely_whole(key_slot);
        let text_label = self.code_assembler.create_label();
        let table_label = self.code_assembler.create_label();
        self.emit_integer_check(ValueOperand::SlotValue(key_slot), text_label);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_memory(RSI_REGISTER, key_field);
        emit_form_compare(assembler);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, table_label);
        assembler.emit_base_operation(
            LOAD_HALF,
            RCX_REGISTER,
            RAX_REGISTER,
            USED_COUNT_OFFSET as u8,
        );
        assembler.emit_register_operation(CMP_OPCODE, RSI_REGISTER, RCX_REGISTER);
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, missing_label);
        assembler.emit_bytes(&[0x48, 0xC1, 0xE6, 0x04]); // shl rsi, 4
        assembler.emit_bytes(&[0x48, 0x8D, 0x54, 0x30, ARRAY_HEADER_SIZE as u8]); // lea rdx, [rax+rsi+32]
        emit_tag_compare(assembler, RDX_REGISTER, UNSET_TAG);
        assembler.emit_jump_if(EQUAL_CONDITION, missing_label);
        assembler.begin_cold_code();
        assembler.place_label(table_label);
        // Only strings are its keys: no call to find that out.
        assembler.emit_bytes(&[0xF6, 0x40, KEY_MARKS_OFFSET as u8, TEXT_KEYS_MARK]); // test byte [rax+6], imm8
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, missing_label);
        emit_table_test(assembler, NPHP_HAS_NUMBER_KEY_ADDRESS);
        assembler.place_label(text_label);
        if !is_whole {
            assembler.emit_compare_byte(tag_field, TEXT_TAG);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
            assembler.emit_load_memory(RSI_REGISTER, key_field);
            emit_table_test(assembler, NPHP_HAS_TEXT_KEY_ADDRESS);
        }
        assembler.end_cold_code();
    }

    /// `target = container[key]...`, when every key is there. Gives the
    /// label of the general way, where nothing was done yet; `None` when
    /// there is no other.
    pub(super) fn emit_item_read(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (target_slot, container_operand): (u32, ValueOperand),
        key_operands: &[Option<ValueOperand>],
        read_kind: OffsetReadKind,
    ) -> Option<CodeLabel> {
        // An array written in the script, whose place is known.
        let written_cell = match container_operand {
            ValueOperand::SlotValue(_) => None,
            ValueOperand::ConstantItem(constant_index) => match bytecode_program
                .constant_items
                .get(constant_index as usize)?
            {
                array_constant @ ScriptConstant::ArrayItems(_) => {
                    Some(self.find_constant_cell(array_constant))
                }
                _ => return None,
            },
            ValueOperand::ConstantValue(_) => return None,
        };
        let item_keys = self.find_item_keys(bytecode_program, key_operands)?;
        let general_label = self.code_assembler.create_label();
        let missing_label = if read_kind.is_quiet() {
            self.code_assembler.create_label()
        } else {
            general_label
        };
        match (container_operand, written_cell) {
            (ValueOperand::SlotValue(container_slot), _) => {
                self.emit_array_load(container_slot, general_label);
            }
            (_, Some(cell_offset)) => {
                let assembler = &mut self.code_assembler;
                assembler.emit_load_address(RAX_REGISTER, cell_offset);
                assembler.emit_base_operation(LOAD_WORD, RAX_REGISTER, RAX_REGISTER, 0);
            }
            _ => return None,
        }
        for (key_index, &item_key) in item_keys.iter().enumerate() {
            if key_index > 0 {
                let assembler = &mut self.code_assembler;
                emit_tag_compare(assembler, RDX_REGISTER, ARRAY_TAG);
                assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
                assembler.emit_base_operation(LOAD_WORD, RAX_REGISTER, RDX_REGISTER, 0);
            }
            self.emit_item_search(
                item_key,
                // Before the last key, the ones after it are still to be read.
                SearchEnd::PlainSearch(if key_index + 1 == item_keys.len() {
                    missing_label
                } else {
                    general_label
                }),
                general_label,
            );
        }
        // A plain read's value stays in rax and rcx for an instruction
        // that takes it from there.
        let held_value = (read_kind == OffsetReadKind::PlainRead)
            .then(|| {
                self.plan_held_value(
                    bytecode_program,
                    self.current_block,
                    target_slot,
                    Some(RCX_REGISTER),
                )
            })
            .flatten();
        self.emit_found_read(
            bytecode_program,
            (target_slot, held_value),
            read_kind,
            (missing_label, general_label),
        );
        Some(general_label)
    }

    /// `target =` the element at rdx, as a read of this kind gives it; a
    /// quiet read's `missing_label` is placed, where `null` is given.
    /// `held_value` is what the next instruction takes from rax and rcx
    /// ([`NativeCompiler::plan_held_value`]).
    fn emit_found_read(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (target_slot, held_value): (u32, Option<HeldValue>),
        read_kind: OffsetReadKind,
        (missing_label, general_label): (CodeLabel, CodeLabel),
    ) {
        if read_kind == OffsetReadKind::PlainRead {
            self.emit_element_compare(bytecode_program, target_slot);
        }
        let assembler = &mut self.code_assembler;
        let ready_label = assembler.create_label();
        assembler.emit_base_operation(LOAD_WORD, RCX_REGISTER, RDX_REGISTER, TAG_OFFSET);
        assembler.emit_base_operation(LOAD_WORD, RAX_REGISTER, RDX_REGISTER, 0);
        emit_block_use(
            assembler,
            ready_label,
            read_kind.is_test().then_some(general_label),
            false,
        );
        if read_kind.is_quiet() {
            assembler.begin_cold_code();
            assembler.place_label(missing_label);
            assembler.emit_load_constant(RAX_REGISTER, 0);
            assembler.emit_load_constant(RCX_REGISTER, i64::from(NULL_TAG));
            assembler.emit_jump(ready_label);
            assembler.end_cold_code();
        }
        if held_value.is_none_or(|held_value| held_value.is_stored) {
            self.emit_pair_release(target_slot, (RAX_REGISTER, RCX_REGISTER));
            let slot_base = self.slot_base;
            let assembler = &mut self.code_assembler;
            assembler.emit_store_memory(find_cell_field(slot_base, target_slot), RAX_REGISTER);
            assembler.emit_store_memory(find_tag_field(slot_base, target_slot), RCX_REGISTER);
        }
        if held_value.is_some() {
            self.held_value = held_value;
        }
    }

    /// `target =` the element whose address the instruction before left
    /// in rdx ([`NativeCompiler::plan_held_element`]), which has a value:
    /// nothing is looked for. What the read does itself otherwise is at
    /// `ordinary_label`.
    pub(super) fn emit_held_read(
        &mut self,
        bytecode_program: &BytecodeProgram,
        target_slot: u32,
        read_kind: OffsetReadKind,
        ordinary_label: CodeLabel,
    ) {
        let missing_label = if read_kind.is_quiet() {
            self.code_assembler.create_label()
        } else {
            ordinary_label
        };
        let held_value = (read_kind == OffsetReadKind::PlainRead)
            .then(|| {
                self.plan_held_value(
                    bytecode_program,
                    self.current_block,
                    target_slot,
                    Some(RCX_REGISTER),
                )
            })
            .flatten();
        self.emit_found_read(
            bytecode_program,
            (target_slot, held_value),
            read_kind,
            (missing_label, ordinary_label),
        );
    }

    /// `target = $container['<text>' . $right]` when the key is joined
    /// for this read alone ([`JoinedKeyRead`]) and `$right` is a whole
    /// number: the runtime looks for the key by its bytes, with no string
    /// made, then on to `after_label` past both instructions; on to the
    /// join and the read, as written, for anything else.
    pub(super) fn emit_joined_key_read(
        &mut self,
        bytecode_program: &BytecodeProgram,
        key_read: &JoinedKeyRead,
        after_label: CodeLabel,
    ) {
        let general_label = self.code_assembler.create_label();
        let read_kind = key_read.read_kind;
        let missing_label = if read_kind.is_quiet() {
            self.code_assembler.create_label()
        } else {
            general_label
        };
        self.emit_integer_check(ValueOperand::SlotValue(key_read.right_slot), general_label);
        self.emit_array_load(key_read.container_slot, general_label);
        self.emit_joined_search(&key_read.left_bytes, key_read.right_slot, missing_label);
        self.emit_found_read(
            bytecode_program,
            (key_read.target_slot, None),
            read_kind,
            (missing_label, general_label),
        );
        let assembler = &mut self.code_assembler;
        assembler.emit_jump(after_label);
        assembler.place_label(general_label);
    }

    /// `$container['<text>' . $right] = source`, as
    /// [`Self::emit_joined_key_read`], when the array is the variable's own
    /// and has the key: on to `after_label` past the join and the write.
    pub(super) fn emit_joined_key_write(
        &mut self,
        bytecode_program: &BytecodeProgram,
        key_write: &JoinedKeyWrite,
        after_label: CodeLabel,
    ) {
        let general_label = self.code_assembler.create_label();
        self.emit_integer_check(ValueOperand::SlotValue(key_write.right_slot), general_label);
        self.emit_array_load(key_write.container_slot, general_label);
        emit_own_check(&mut self.code_assembler, general_label);
        self.emit_joined_search(&key_write.left_bytes, key_write.right_slot, general_label);
        let assembler = &mut self.code_assembler;
        emit_tag_compare(assembler, RDX_REGISTER, REFERENCE_TAG);
        assembler.emit_jump_if(EQUAL_CONDITION, general_label);
        self.emit_source_load(
            bytecode_program,
            key_write.source_operand,
            key_write.is_moved,
            general_label,
        );
        self.emit_item_store(match key_write.source_operand {
            ValueOperand::SlotValue(source_slot) if key_write.is_moved => Some(source_slot),
            _ => None,
        });
        let assembler = &mut self.code_assembler;
        assembler.emit_jump(after_label);
        assembler.place_label(general_label);
    }

    /// rdx = the element of the array rax points at whose key is the text
    /// joined with the whole number of `right_slot`; on to `missing_label`
    /// when there is none.
    fn emit_joined_search(&mut self, left_bytes: &[u8], right_slot: u32, missing_label: CodeLabel) {
        // The left part's length, then its bytes in as many as the
        // runtime copies.
        self.align_constants();
        let left_offset = self.add_constant(&(left_bytes.len() as u64).to_le_bytes());
        let mut record_bytes = [0; MOST_JOINED_KEY];
        record_bytes[..left_bytes.len()].copy_from_slice(left_bytes);
        self.add_constant(&record_bytes);
        let right_field = find_cell_field(self.slot_base, right_slot);
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(MOV_OPCODE, RDI_REGISTER, RAX_REGISTER);
        assembler.emit_load_address(RSI_REGISTER, left_offset);
        assembler.emit_load_memory(RDX_REGISTER, right_field);
        assembler.emit_call_address(NPHP_FIND_JOINED_ITEM_ADDRESS);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, missing_label);
        assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RAX_REGISTER);
    }

    /// `target = $left[<key>] . $right[<key>]` when both arrays are lists,
    /// both keys whole numbers of theirs and both elements strings: the
    /// runtime joins them from their places, with no copy counted and let
    /// go of, then on to `after_label` past the three instructions; on to
    /// them, as written, for anything else. No code of the script runs in
    /// a join of strings, so the lists stay as they are.
    pub(super) fn emit_joined_items(
        &mut self,
        block_index: usize,
        joined_items: JoinedItems,
        join_line: u32,
        after_label: CodeLabel,
    ) {
        let slot_base = self.slot_base;
        let general_label = self.code_assembler.create_label();
        for (side_index, (container_slot, key_operand)) in
            joined_items.side_items.into_iter().enumerate()
        {
            self.emit_array_load(container_slot, general_label);
            let assembler = &mut self.code_assembler;
            match key_operand {
                ValueOperand::SlotValue(key_slot) => {
                    assembler.emit_compare_byte(find_tag_field(slot_base, key_slot), INTEGER_TAG);
                    assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
                    assembler.emit_load_memory(RSI_REGISTER, find_cell_field(slot_base, key_slot));
                }
                ValueOperand::ConstantValue(key_number) => {
                    assembler.emit_load_constant(RSI_REGISTER, key_number);
                }
                ValueOperand::ConstantItem(_) => unreachable!("no such key is found"),
            }
            emit_form_compare(assembler);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
            assembler.emit_base_operation(
                LOAD_HALF,
                RCX_REGISTER,
                RAX_REGISTER,
                USED_COUNT_OFFSET as u8,
            );
            assembler.emit_register_operation(CMP_OPCODE, RSI_REGISTER, RCX_REGISTER);
            assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, general_label);
            assembler.emit_bytes(&[0x48, 0xC1, 0xE6, 0x04]); // shl rsi, 4
            assembler.emit_bytes(&[0x48, 0x8D, 0x54, 0x30, ARRAY_HEADER_SIZE as u8]); // lea rdx, [rax+rsi+32]
            // A place whose element was taken out is no string either.
            emit_tag_compare(assembler, RDX_REGISTER, TEXT_TAG);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
            if side_index == 0 {
                assembler.emit_bytes(&[0x49, 0x89, 0xD0]); // mov r8, rdx
            }
        }
        let stub_label = self.add_runtime_stub(block_index, join_line);
        let assembler = &mut self.code_assembler;
        assembler.emit_bytes(&[0x4C, 0x89, 0xC6]); // mov rsi, r8
        assembler.emit_load_effective(
            RDI_REGISTER,
            find_cell_field(slot_base, joined_items.target_slot),
        );
        // Two strings give no warning.
        assembler.emit_call_address(NPHP_JOIN_VALUES_ADDRESS);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, stub_label);
        assembler.emit_jump(after_label);
        assembler.place_label(general_label);
    }

    /// Writes, steps or takes out an element whose arrays are all there and
    /// the variable's own; as [`Self::emit_item_read`].
    pub(super) fn emit_item_change(
        &mut self,
        bytecode_program: &BytecodeProgram,
        path_change: PathChange<'_>,
    ) -> Option<CodeLabel> {
        let PathChange {
            container_slot,
            key_items,
            path_action,
            source_operand,
            is_moved,
            result_slot,
        } = path_change;
        let gives_result = result_slot != NO_RESULT_SLOT;
        let is_known = match path_action {
            PathAction::StoreValue => {
                !gives_result && source_operand != Some(ValueOperand::SlotValue(container_slot))
            }
            PathAction::StepValue { .. } => true,
            PathAction::ComputeNumber(arithmetic_operator) => matches!(
                arithmetic_operator,
                ArithmeticOperator::AddOperator | ArithmeticOperator::SubtractOperator
            ),
            PathAction::RemoveItem => !gives_result,
            PathAction::TakeReference => gives_result,
            PathAction::JoinText | PathAction::MovePointer(_) | PathAction::StoreReference => false,
        };
        let (last_key, outer_keys) = key_items.split_last()?;
        if !is_known || (last_key.is_none() && path_action != PathAction::StoreValue) {
            return None;
        }
        let outer_items = self.find_item_keys(bytecode_program, outer_keys)?;
        let last_item = match last_key {
            Some(_) => Some(self.find_item_keys(bytecode_program, &[*last_key])?[0]),
            None => None,
        };
        if path_action == PathAction::TakeReference
            && matches!(last_item, Some(ItemKey::WrittenText(_)))
        {
            return None;
        }
        let general_label = self.code_assembler.create_label();
        // Only a value that is written makes what isn't there.
        let is_opening = path_action == PathAction::StoreValue;
        let mut open_label = general_label;
        if is_opening {
            open_label = self.code_assembler.create_label();
            self.code_assembler
                .emit_load_extended_effective(0, find_cell_field(self.slot_base, container_slot));
        }
        self.emit_array_load(container_slot, open_label);
        emit_own_check(&mut self.code_assembler, open_label);
        for item_key in outer_items {
            let search_end = if is_opening {
                SearchEnd::OpenItem(open_label, None)
            } else {
                SearchEnd::PlainSearch(general_label)
            };
            self.emit_item_search(item_key, search_end, general_label);
            let assembler = &mut self.code_assembler;
            if is_opening {
                open_label = assembler.create_label();
                assembler.emit_bytes(&[0x49, 0x89, 0xD0]); // mov r8, rdx
            }
            emit_tag_compare(assembler, RDX_REGISTER, ARRAY_TAG);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, open_label);
            assembler.emit_base_operation(LOAD_WORD, RAX_REGISTER, RDX_REGISTER, 0);
            emit_own_check(assembler, open_label);
        }
        match (path_action, last_item) {
            (PathAction::StoreValue, None) => self.emit_item_append(
                bytecode_program,
                source_operand.unwrap_or(ValueOperand::ConstantValue(0)),
                is_moved,
                (open_label, general_label),
            ),
            (PathAction::RemoveItem, Some(item_key)) => {
                self.emit_item_removal(item_key, general_label);
            }
            (_, None) => unreachable!("no value is read at []"),
            (PathAction::TakeReference, Some(item_key)) => {
                self.emit_reference_search(item_key, general_label);
                self.emit_reference_take(result_slot, general_label);
            }
            (PathAction::StoreValue, Some(item_key)) => {
                let source_operand = source_operand.unwrap_or(ValueOperand::ConstantValue(0));
                let checked_slot = match source_operand {
                    ValueOperand::SlotValue(source_slot) => Some(source_slot),
                    _ => None,
                };
                self.emit_item_search(
                    item_key,
                    SearchEnd::OpenItem(open_label, checked_slot),
                    general_label,
                );
                self.emit_source_load(bytecode_program, source_operand, is_moved, general_label);
                self.emit_item_store(checked_slot.filter(|_| is_moved));
                // The element's address stays in rdx for a read of it.
                self.held_value =
                    self.plan_held_element(bytecode_program, container_slot, key_items);
            }
            (_, Some(item_key)) => {
                self.emit_item_search(
                    item_key,
                    SearchEnd::PlainSearch(general_label),
                    general_label,
                );
                self.emit_number_change(
                    bytecode_program,
                    path_action,
                    source_operand,
                    result_slot,
                    general_label,
                )?;
            }
        }
        Some(general_label)
    }

    /// rdx = the element at a whole number of the list rax points at, one
    /// with references: itself, where [`Self::emit_item_search`] gives the
    /// value of one. On to `general_label` for anything else.
    fn emit_reference_search(&mut self, item_key: ItemKey, general_label: CodeLabel) {
        let slot_base = self.slot_base;
        match item_key {
            ItemKey::WholeNumber(key_number) => {
                self.code_assembler
                    .emit_load_constant(RSI_REGISTER, key_number);
            }
            ItemKey::SlotValue(key_slot) => {
                self.emit_integer_check(ValueOperand::SlotValue(key_slot), general_label);
                self.code_assembler
                    .emit_load_memory(RSI_REGISTER, find_cell_field(slot_base, key_slot));
            }
            ItemKey::WrittenText(_) => unreachable!("such a key is the general way's"),
        }
        let assembler = &mut self.code_assembler;
        assembler.emit_base_operation(
            CONSTANT_BYTE,
            COMPARE_NUMBER,
            RAX_REGISTER,
            BLOCK_FORM_OFFSET as u8,
        );
        assembler.emit_bytes(&[LIST_FORM | SHARED_FORM]);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        assembler.emit_base_operation(
            LOAD_HALF,
            RCX_REGISTER,
            RAX_REGISTER,
            USED_COUNT_OFFSET as u8,
        );
        assembler.emit_register_operation(CMP_OPCODE, RSI_REGISTER, RCX_REGISTER);
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, general_label);
        assembler.emit_bytes(&[0x48, 0xC1, 0xE6, 0x04]); // shl rsi, 4
        assembler.emit_bytes(&[0x48, 0x8D, 0x54, 0x30, ARRAY_HEADER_SIZE as u8]); // lea rdx, [rax+rsi+32]
    }

    /// The variable in `result_slot` becomes the reference the element at
    /// rdx is, when it is one, and the variable has no value or is a
    /// reference others have too: nothing is freed.
    fn emit_reference_take(&mut self, result_slot: u32, general_label: CodeLabel) {
        let slot_base = self.slot_base;
        let result_tag = find_tag_field(slot_base, result_slot);
        let result_field = find_cell_field(slot_base, result_slot);
        let assembler = &mut self.code_assembler;
        let [taken_label, filled_label, next_label] =
            core::array::from_fn(|_| assembler.create_label());
        emit_tag_compare(assembler, RDX_REGISTER, REFERENCE_TAG);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        assembler.emit_base_operation(LOAD_WORD, RCX_REGISTER, RDX_REGISTER, 0);
        const _: () = assert!(UNSET_TAG == 0);
        assembler.emit_compare_byte_zero(result_tag);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, filled_label);
        assembler.place_label(taken_label);
        // A reference's count is the first half of its block.
        assembler.emit_bytes(&[0xFF, 0x01]); // inc dword [rcx]
        assembler.emit_store_memory(result_field, RCX_REGISTER);
        assembler.emit_load_constant(RSI_REGISTER, i64::from(REFERENCE_TAG));
        assembler.emit_store_memory(result_tag, RSI_REGISTER);
        assembler.begin_cold_code();
        assembler.place_label(filled_label);
        assembler.emit_compare_byte(result_tag, REFERENCE_TAG);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        assembler.emit_load_memory(RSI_REGISTER, result_field);
        assembler.emit_register_operation(CMP_OPCODE, RSI_REGISTER, RCX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, next_label);
        assembler.emit_bytes(&[0x83, 0x3E, 1]); // cmp dword [rsi], 1
        assembler.emit_jump_if(EQUAL_CONDITION, general_label);
        assembler.emit_bytes(&[0xFF, 0x0E]); // dec dword [rsi]
        assembler.emit_jump(taken_label);
        assembler.end_cold_code();
        assembler.place_label(next_label);
    }

    /// The next element of an array being made in a temporary value, as
    /// [`Self::emit_item_change`].
    pub(super) fn emit_element_append(
        &mut self,
        bytecode_program: &BytecodeProgram,
        target_slot: u32,
        source_operand: ValueOperand,
        is_moved: bool,
    ) -> CodeLabel {
        let general_label = self.code_assembler.create_label();
        self.code_assembler
            .emit_load_memory(RAX_REGISTER, find_cell_field(self.slot_base, target_slot));
        let full_label = self.code_assembler.create_label();
        self.code_assembler
            .emit_load_extended_effective(0, find_cell_field(self.slot_base, target_slot));
        emit_own_check(&mut self.code_assembler, full_label);
        self.emit_item_append(
            bytecode_program,
            source_operand,
            is_moved,
            (full_label, general_label),
        );
        general_label
    }

    /// [`NativeCompiler::emit_array_refill`] with no call, for an array
    /// of a few places: with the block of the array written in the script
    /// in rax and that of the variable's array in rdx, goes on with rdx
    /// ready to be written over (as `nphp_refill_array` leaves it) when
    /// nothing else uses it and it has the written array's header and
    /// keys: the values written in the script are back in their places,
    /// and the places the program writes next hold no array, and no
    /// string but in those of `swapped_places`, where
    /// [`Self::emit_place_store`] gives the string a place to wait. On to
    /// `call_label`, where the runtime looks, for any other array. rsi
    /// and rdi are used; rax and rdx are as they were.
    pub(super) fn emit_refill_look(
        &mut self,
        (place_count, list_marks): (u32, Option<u8>),
        (filled_places, swapped_places): (u64, u64),
        call_label: CodeLabel,
    ) {
        let is_list = list_marks.is_some();
        let assembler = &mut self.code_assembler;
        let item_field =
            |place_index: u32| ARRAY_HEADER_SIZE as u32 + ARRAY_ITEM_SIZE as u32 * place_index;
        let key_start = item_field(place_count);
        let hash_start = key_start + 8 * place_count;
        // Its use count, and its form.
        emit_block_operation(assembler, CONSTANT_HALF, COMPARE_NUMBER, RDX_REGISTER, 0);
        assembler.emit_bytes(&[1]);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, call_label);
        if let Some(list_marks) = list_marks {
            // A list's kind, form and marks, which hold the room PHP has
            // for it: those of the written one.
            const _: () = assert!(BLOCK_FORM_OFFSET == 5);
            // cmp dword [rdx+4], imm32
            assembler.emit_bytes(&[0x81, 0x7A, 0x04, ARRAY_KIND, LIST_FORM, list_marks, 0]);
        } else {
            emit_block_operation(
                assembler,
                CONSTANT_BYTE,
                COMPARE_NUMBER,
                RDX_REGISTER,
                BLOCK_FORM_OFFSET as u32,
            );
            assembler.emit_bytes(&[WRITTEN_FORM]);
        }
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, call_label);
        // Its counts, its room and pointer, its next key; a table's keys
        // and their hashes, two at a time.
        let mut word_fields = vec![
            ELEMENT_COUNT_OFFSET as u32,
            ROOM_COUNT_OFFSET as u32,
            NEXT_KEY_OFFSET as u32,
        ];
        if !is_list {
            word_fields.extend((0..place_count).map(|place_index| key_start + 8 * place_index));
            word_fields.extend((0..place_count / 2).map(|pair_index| hash_start + 8 * pair_index));
        }
        for word_field in word_fields {
            emit_block_operation(assembler, LOAD_WORD, RSI_REGISTER, RAX_REGISTER, word_field);
            emit_block_operation(
                assembler,
                COMPARE_WORD,
                RSI_REGISTER,
                RDX_REGISTER,
                word_field,
            );
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, call_label);
        }
        if !is_list && place_count % 2 == 1 {
            let hash_field = hash_start + 4 * (place_count - 1);
            emit_block_operation(assembler, LOAD_HALF, RSI_REGISTER, RAX_REGISTER, hash_field);
            emit_block_operation(
                assembler,
                COMPARE_HALF,
                RSI_REGISTER,
                RDX_REGISTER,
                hash_field,
            );
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, call_label);
        }
        for place_index in 0..place_count {
            let cell_field = item_field(place_index);
            let tag_field = cell_field + u32::from(TAG_OFFSET);
            let is_filled = filled_places >> place_index & 1 != 0;
            let release_label = assembler.create_label();
            let ready_label = assembler.create_label();
            emit_block_operation(
                assembler,
                CONSTANT_BYTE,
                COMPARE_NUMBER,
                RDX_REGISTER,
                tag_field,
            );
            assembler.emit_bytes(&[TEXT_TAG]);
            // A string stays where one is moved to next.
            let is_swapped = is_filled && swapped_places >> place_index & 1 != 0;
            assembler.emit_jump_if(
                if is_swapped {
                    ABOVE_CONDITION
                } else {
                    ABOVE_EQUAL_CONDITION
                },
                release_label,
            );
            assembler.place_label(ready_label);
            assembler.begin_cold_code();
            assembler.place_label(release_label);
            assembler.emit_push(RAX_REGISTER);
            assembler.emit_push(RDX_REGISTER);
            emit_block_operation(
                assembler,
                LOAD_ADDRESS,
                RDI_REGISTER,
                RDX_REGISTER,
                cell_field,
            );
            assembler.emit_call_address(NPHP_RELEASE_CELL_ADDRESS);
            assembler.emit_pop(RDX_REGISTER);
            assembler.emit_pop(RAX_REGISTER);
            if is_filled {
                // `null` until the program writes it.
                emit_block_operation(assembler, CONSTANT_STORE, 0, RDX_REGISTER, tag_field);
                assembler.emit_bytes(&u32::from(NULL_TAG).to_le_bytes());
            }
            assembler.emit_jump(ready_label);
            assembler.end_cold_code();
            if !is_filled {
                // A value written in the script, never counted.
                for word_field in [cell_field, tag_field] {
                    emit_block_operation(
                        assembler,
                        LOAD_WORD,
                        RSI_REGISTER,
                        RAX_REGISTER,
                        word_field,
                    );
                    emit_block_operation(
                        assembler,
                        STORE_WORD,
                        RSI_REGISTER,
                        RDX_REGISTER,
                        word_field,
                    );
                }
            }
        }
    }

    /// The element at a place of an array being made from a template
    /// ([`CodeInstruction::SetPlace`]), whose value is `null` until then,
    /// or the string an earlier turn put there when the array is written
    /// again ([`Self::emit_refill_look`]): that one changes places with
    /// the string moved in ([`Self::emit_item_store`]).
    ///
    /// The label is where the runtime has to do it, if it ever has.
    pub(super) fn emit_place_store(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (target_slot, place_index): (u32, u32),
        source_operand: ValueOperand,
        (is_moved, is_own_array): (bool, bool),
    ) -> Option<CodeLabel> {
        let general_label = self.code_assembler.create_label();
        self.code_assembler
            .emit_load_memory(RAX_REGISTER, find_cell_field(self.slot_base, target_slot));
        if !is_own_array {
            emit_own_check(&mut self.code_assembler, general_label);
        }
        if self.emit_whole_place(source_operand, place_index) {
            return (!is_own_array).then_some(general_label);
        }
        emit_place_address(&mut self.code_assembler, i64::from(place_index));
        self.emit_source_load(bytecode_program, source_operand, is_moved, general_label);
        match source_operand {
            ValueOperand::SlotValue(source_slot) if is_moved => {
                self.emit_item_store(Some(source_slot));
            }
            _ => emit_value_store(&mut self.code_assembler),
        }
        Some(general_label)
    }

    /// The element `place_index` of the array rax points at = a whole
    /// number, where the source surely is one.
    fn emit_whole_place(&mut self, source_operand: ValueOperand, place_index: u32) -> bool {
        let place_offset = ARRAY_HEADER_SIZE as u32 + ARRAY_ITEM_SIZE as u32 * place_index;
        let written_number = match source_operand {
            ValueOperand::ConstantValue(integer_value) => match i32::try_from(integer_value) {
                Ok(short_number) => Some(short_number),
                Err(_) => return false,
            },
            ValueOperand::SlotValue(source_slot) if self.is_surely_whole(source_slot) => None,
            _ => return false,
        };
        if written_number.is_none() {
            self.emit_load_integer(RCX_REGISTER, source_operand);
        }
        let assembler = &mut self.code_assembler;
        match written_number {
            Some(short_number) => {
                emit_block_constant(assembler, RAX_REGISTER, place_offset, short_number);
            }
            None => emit_block_operation(
                assembler,
                STORE_WORD,
                RCX_REGISTER,
                RAX_REGISTER,
                place_offset,
            ),
        }
        emit_block_constant(
            assembler,
            RAX_REGISTER,
            place_offset + u32::from(TAG_OFFSET),
            i32::from(INTEGER_TAG),
        );
        true
    }

    /// The next turn of a `foreach` ([`CodeInstruction::WalkNext`]): the
    /// value and the key in their slots, then on to `body_label`; past the
    /// last element, on to the next instruction.
    pub(super) fn emit_walk_step(
        &mut self,
        (block_index, instruction_line): (usize, u32),
        [list_slot, value_slot, key_slot]: [u32; 3],
        body_label: CodeLabel,
    ) {
        let slot_base = self.slot_base;
        let list_field = find_cell_field(slot_base, list_slot);
        let place_field = find_cell_field(slot_base, list_slot + 1);
        let assembler = &mut self.code_assembler;
        let look_label = assembler.create_label();
        let end_label = assembler.create_label();
        // The slot has an array since the loop started.
        assembler.emit_load_memory(RAX_REGISTER, list_field);
        assembler.place_label(look_label);
        assembler.emit_load_memory(RCX_REGISTER, place_field);
        assembler.emit_base_operation(
            COMPARE_HALF,
            RCX_REGISTER,
            RAX_REGISTER,
            USED_COUNT_OFFSET as u8,
        );
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, end_label);
        assembler.emit_step_memory(place_field, false);
        assembler.emit_bytes(&[0x48, 0xC1, 0xE1, 0x04]); // shl rcx, 4
        assembler.emit_bytes(&[0x48, 0x8D, 0x54, 0x08, ARRAY_HEADER_SIZE as u8]); // lea rdx, [rax+rcx+32]
        // A place whose element was taken out.
        emit_tag_compare(assembler, RDX_REGISTER, UNSET_TAG);
        assembler.emit_jump_if(EQUAL_CONDITION, look_label);
        let ready_label = assembler.create_label();
        assembler.emit_base_operation(LOAD_WORD, RCX_REGISTER, RDX_REGISTER, TAG_OFFSET);
        assembler.emit_base_operation(LOAD_WORD, RAX_REGISTER, RDX_REGISTER, 0);
        emit_block_use(assembler, ready_label, None, true);
        self.emit_pair_release(value_slot, (RAX_REGISTER, RCX_REGISTER));
        let assembler = &mut self.code_assembler;
        assembler.emit_store_memory(find_cell_field(slot_base, value_slot), RAX_REGISTER);
        assembler.emit_store_memory(find_tag_field(slot_base, value_slot), RCX_REGISTER);
        if key_slot != NO_RESULT_SLOT {
            let makes_references = self.makes_references;
            let assembler = &mut self.code_assembler;
            let table_label = assembler.create_label();
            assembler.emit_load_memory(RAX_REGISTER, list_field);
            emit_form_compare(assembler);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, table_label);
            let list_label = assembler.create_label();
            assembler.place_label(list_label);
            assembler.emit_load_memory(RAX_REGISTER, place_field);
            assembler.emit_bytes(&[0x48, 0xFF, 0xC8]); // dec rax
            assembler.begin_cold_code();
            assembler.place_label(table_label);
            if makes_references {
                // A list with references.
                const _: () = assert!(LIST_FORM | SHARED_FORM == 0x80);
                assembler.emit_base_operation(
                    CONSTANT_BYTE,
                    COMPARE_NUMBER,
                    RAX_REGISTER,
                    BLOCK_FORM_OFFSET as u8,
                );
                assembler.emit_bytes(&[SHARED_FORM]);
                assembler.emit_jump_if(EQUAL_CONDITION, list_label);
            }
            let key_labels = TableKeyLabels {
                number_label: assembler.create_label(),
                block_label: assembler.create_label(),
                miss_label: assembler.create_label(),
                ready_label: assembler.create_label(),
            };
            let stub_label = self.add_runtime_stub(block_index, instruction_line);
            self.emit_table_key(place_field, &key_labels);
            self.emit_pair_release(key_slot, (RAX_REGISTER, RCX_REGISTER));
            let assembler = &mut self.code_assembler;
            assembler.emit_store_memory(find_cell_field(slot_base, key_slot), RAX_REGISTER);
            assembler.emit_store_memory(find_tag_field(slot_base, key_slot), RCX_REGISTER);
            assembler.emit_jump(body_label);
            self.emit_other_keys(&key_labels);
            // A short key whose string isn't kept: the runtime makes one.
            let assembler = &mut self.code_assembler;
            assembler.place_label(key_labels.miss_label);
            assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RAX_REGISTER);
            assembler.emit_load_effective(RDI_REGISTER, find_cell_field(slot_base, key_slot));
            self.emit_value_routine(NPHP_WRITE_KEY_ADDRESS, block_index);
            let assembler = &mut self.code_assembler;
            assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, stub_label);
            assembler.emit_jump(body_label);
            assembler.end_cold_code();
            self.emit_store_slot(key_slot, RAX_REGISTER);
        }
        let assembler = &mut self.code_assembler;
        assembler.emit_jump(body_label);
        assembler.place_label(end_label);
    }

    /// rax = the key of the element before the place in `place_field`, of
    /// the table rax points at, and rcx = its type: a whole number, or a
    /// string, of which this is one use more. A short key, which the table
    /// keeps itself, is the string kept for it, as
    /// `key_texts::share_kept_key` gives it; when none is, on to
    /// `miss_label` with rax = the key's word and rdx = the place in
    /// `place_field`. [`Self::emit_other_keys`] writes the way of the
    /// others.
    fn emit_table_key(&mut self, place_field: u32, key_labels: &TableKeyLabels) {
        let assembler = &mut self.code_assembler;
        let room_offset = ROOM_COUNT_OFFSET as u8;
        // The keys follow the room for the values, 8 bytes each, and the
        // hashes the room for the keys, 4 bytes each.
        const _: () = assert!(ARRAY_HEADER_SIZE == 32 && ARRAY_ITEM_SIZE == 16);
        assembler.emit_base_operation(LOAD_HALF, RCX_REGISTER, RAX_REGISTER, room_offset);
        assembler.emit_load_memory(RDX_REGISTER, place_field);
        assembler.emit_bytes(&[0x48, 0xC1, 0xE1, 0x04]); // shl rcx, 4
        assembler.emit_bytes(&[0x48, 0x01, 0xC1]); // add rcx, rax
        assembler.emit_bytes(&[0x8B, 0x78, room_offset]); // mov edi, [rax+disp8]
        assembler.emit_bytes(&[0x48, 0x8B, 0x44, 0xD1, 0x18]); // mov rax, [rcx+rdx*8+24]
        assembler.emit_bytes(&[0x48, 0x8D, 0x0C, 0xF9]); // lea rcx, [rcx+rdi*8]
        assembler.emit_bytes(&[0x8B, 0x4C, 0x91, 0x1C]); // mov ecx, [rcx+rdx*4+28]
        // A string's hash has its highest bit set.
        assembler.emit_bytes(&[0x85, 0xC9]); // test ecx, ecx
        assembler.emit_jump_if(NOT_SIGN_CONDITION, key_labels.number_label);
        assembler.emit_bytes(&[0xA8, 0x01]); // test al, 1
        assembler.emit_jump_if(EQUAL_CONDITION, key_labels.block_label);
        const _: () = assert!(size_of::<KeptKey>() == 1 << 4);
        const _: () = assert!(KEPT_KEY_COUNT.is_power_of_two() && KEPT_KEY_COUNT <= 128);
        let kept_address = KEPT_KEYS_ADDRESS as u32;
        assembler.emit_bytes(&[0x89, 0xD1]); // mov ecx, edx
        assembler.emit_bytes(&[0x83, 0xE1, KEPT_KEY_COUNT as u8 - 1]); // and ecx, imm8
        assembler.emit_bytes(&[0xC1, 0xE1, 0x04]); // shl ecx, 4
        assembler.emit_bytes(&[0x48, 0x39, 0x81]); // cmp [rcx+disp32], rax
        assembler.emit_bytes(&kept_address.to_le_bytes());
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, key_labels.miss_label);
        assembler.emit_bytes(&[0x48, 0x8B, 0x89]); // mov rcx, [rcx+disp32]
        assembler.emit_bytes(&(kept_address + 8).to_le_bytes());
        assembler.emit_register_operation(TEST_OPCODE, RCX_REGISTER, RCX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, key_labels.miss_label);
        assembler.emit_base_operation(STEP_WORD, STEP_NUMBER, RCX_REGISTER, 0);
        assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RCX_REGISTER);
        assembler.emit_load_constant(RCX_REGISTER, i64::from(TEXT_TAG));
        assembler.place_label(key_labels.ready_label);
    }

    /// The way of the keys [`Self::emit_table_key`] doesn't go straight
    /// on with: a longer string, which has a block, and a whole number.
    fn emit_other_keys(&mut self, key_labels: &TableKeyLabels) {
        let assembler = &mut self.code_assembler;
        assembler.place_label(key_labels.block_label);
        // The key 0 is no block.
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, key_labels.number_label);
        assembler.emit_load_constant(RCX_REGISTER, i64::from(TEXT_TAG));
        const _: () = assert!(STATIC_COUNT == u64::MAX);
        assembler.emit_base_operation(CONSTANT_WORD, COMPARE_NUMBER, RAX_REGISTER, 0);
        assembler.emit_bytes(&[0xFF]);
        assembler.emit_jump_if(EQUAL_CONDITION, key_labels.ready_label);
        assembler.emit_base_operation(STEP_WORD, STEP_NUMBER, RAX_REGISTER, 0);
        assembler.emit_jump(key_labels.ready_label);
        assembler.place_label(key_labels.number_label);
        assembler.emit_load_constant(RCX_REGISTER, i64::from(INTEGER_TAG));
        assembler.emit_jump(key_labels.ready_label);
    }

    /// rax = the block of the array a slot has.
    fn emit_array_load(&mut self, container_slot: u32, general_label: CodeLabel) {
        let slot_base = self.slot_base;
        let assembler = &mut self.code_assembler;
        assembler.emit_compare_byte(find_tag_field(slot_base, container_slot), ARRAY_TAG);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        assembler.emit_load_memory(RAX_REGISTER, find_cell_field(slot_base, container_slot));
    }

    /// The keys, when each is a string or a whole number, or a slot.
    fn find_item_keys(
        &mut self,
        bytecode_program: &BytecodeProgram,
        key_operands: &[Option<ValueOperand>],
    ) -> Option<Vec<ItemKey>> {
        key_operands
            .iter()
            .map(|key_operand| match (*key_operand)? {
                ValueOperand::ConstantValue(key_number) => Some(ItemKey::WholeNumber(key_number)),
                ValueOperand::SlotValue(key_slot) => Some(ItemKey::SlotValue(key_slot)),
                ValueOperand::ConstantItem(constant_index) => {
                    let script_constant = bytecode_program
                        .constant_items
                        .get(constant_index as usize)?;
                    match script_constant {
                        ScriptConstant::IntegerNumber(key_number) => {
                            Some(ItemKey::WholeNumber(*key_number))
                        }
                        ScriptConstant::TextBytes(key_bytes) => {
                            Some(match find_text_key(key_bytes) {
                                ArrayKey::WholeNumber(key_number) => {
                                    ItemKey::WholeNumber(key_number)
                                }
                                ArrayKey::TextKey(_) => {
                                    ItemKey::WrittenText(self.find_constant_cell(script_constant))
                                }
                            })
                        }
                        _ => None,
                    }
                }
            })
            .collect()
    }

    /// rdx = the element with this key in the array rax points at, which
    /// has a value; on to `general_label` for a key of another type.
    fn emit_item_search(
        &mut self,
        item_key: ItemKey,
        search_end: SearchEnd,
        general_label: CodeLabel,
    ) {
        let missing_label = match search_end {
            SearchEnd::PlainSearch(missing_label) => missing_label,
            SearchEnd::OpenItem(open_label, checked_slot) => {
                let opened_label = self.code_assembler.create_label();
                self.emit_key_search(item_key, open_label, open_label, true);
                self.code_assembler.place_label(opened_label);
                self.emit_item_opening(
                    item_key,
                    (open_label, opened_label),
                    checked_slot,
                    general_label,
                );
                return;
            }
        };
        self.emit_key_search(item_key, missing_label, general_label, false);
    }

    /// Out of the way: rdx = the element with this key of the cell r8 points
    /// at, `null` when it is new, of an array the cell alone has (the runtime
    /// makes what isn't there). Nothing is made when `checked_slot`, which is
    /// written there, has no value: that warns first.
    fn emit_item_opening(
        &mut self,
        item_key: ItemKey,
        (open_label, opened_label): (CodeLabel, CodeLabel),
        checked_slot: Option<u32>,
        general_label: CodeLabel,
    ) {
        let slot_base = self.slot_base;
        self.code_assembler.begin_cold_code();
        self.code_assembler.place_label(open_label);
        if let Some(checked_slot) = checked_slot {
            self.code_assembler
                .emit_compare_byte_zero(find_tag_field(slot_base, checked_slot));
            self.code_assembler
                .emit_jump_if(EQUAL_CONDITION, general_label);
        }
        // A string's character is the general way's.
        let assembler = &mut self.code_assembler;
        assembler.emit_bytes(&[0x41, 0x80, 0x78, CELL_TAG_OFFSET as u8, TEXT_TAG]); // cmp byte [r8+8], imm8
        assembler.emit_jump_if(EQUAL_CONDITION, general_label);
        self.emit_key_load(item_key, general_label);
        let assembler = &mut self.code_assembler;
        assembler.emit_bytes(&[0x4C, 0x89, 0xC7]); // mov rdi, r8
        assembler.emit_call_address(NPHP_OPEN_ITEM_ADDRESS);
        assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RAX_REGISTER);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, general_label);
        assembler.emit_jump(opened_label);
        assembler.end_cold_code();
    }

    /// rsi = the key, rdx = 0 for a whole number, another number for a
    /// string's block.
    fn emit_key_load(&mut self, item_key: ItemKey, general_label: CodeLabel) {
        let slot_base = self.slot_base;
        match item_key {
            ItemKey::WholeNumber(key_number) => {
                self.code_assembler
                    .emit_load_constant(RSI_REGISTER, key_number);
                self.code_assembler.emit_load_constant(RDX_REGISTER, 0);
            }
            ItemKey::WrittenText(cell_offset) => {
                let text_offset = self.find_payload_offset(cell_offset);
                self.code_assembler
                    .emit_load_address(RSI_REGISTER, text_offset);
                self.code_assembler.emit_load_constant(RDX_REGISTER, 1);
            }
            ItemKey::SlotValue(key_slot) => {
                let assembler = &mut self.code_assembler;
                assembler.emit_load_byte(RDX_REGISTER, find_tag_field(slot_base, key_slot));
                assembler.emit_load_memory(RSI_REGISTER, find_cell_field(slot_base, key_slot));
                assembler.emit_bytes(&[0x83, 0xEA, INTEGER_TAG]); // sub edx, imm8
                let known_label = assembler.create_label();
                assembler.emit_jump_if(EQUAL_CONDITION, known_label);
                assembler.emit_bytes(&[0x83, 0xFA, TEXT_TAG - INTEGER_TAG]); // cmp edx, imm8
                assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
                assembler.place_label(known_label);
            }
        }
    }

    /// [`Self::emit_item_search`], which goes on to `missing_label` when the
    /// key isn't there; where the array is a table whose place isn't known,
    /// too, when the runtime opens the element there (`is_opening`).
    fn emit_key_search(
        &mut self,
        item_key: ItemKey,
        missing_label: CodeLabel,
        general_label: CodeLabel,
        is_opening: bool,
    ) {
        let found_label = self.code_assembler.create_label();
        let table_label = self.code_assembler.create_label();
        let makes_references = self.makes_references;
        match item_key {
            ItemKey::WrittenText(cell_offset) => {
                self.emit_hinted_search(cell_offset, (found_label, missing_label), is_opening);
                return;
            }
            ItemKey::WholeNumber(key_number) => {
                let assembler = &mut self.code_assembler;
                emit_form_compare(assembler);
                assembler.emit_jump_if(NOT_EQUAL_CONDITION, table_label);
                if (0..MOST_WRITTEN_PLACE).contains(&key_number) {
                    // cmp dword [rax+disp8], imm32
                    assembler.emit_bytes(&[0x81, 0x78, USED_COUNT_OFFSET as u8]);
                    assembler.emit_bytes(&(key_number as u32).to_le_bytes());
                    assembler.emit_jump_if(BELOW_EQUAL_CONDITION, missing_label);
                    emit_place_address(assembler, key_number);
                } else {
                    assembler.emit_jump(missing_label);
                }
                assembler.begin_cold_code();
                assembler.place_label(table_label);
                assembler.emit_load_constant(RSI_REGISTER, key_number);
                emit_hint_search(assembler, Some(key_number), found_label, makes_references);
                if is_opening {
                    assembler.emit_jump(missing_label);
                }
                emit_search_call(
                    assembler,
                    NPHP_FIND_NUMBER_ITEM_ADDRESS,
                    (found_label, missing_label),
                );
                assembler.end_cold_code();
            }
            ItemKey::SlotValue(key_slot) => {
                let slot_base = self.slot_base;
                let is_whole = self.is_surely_whole(key_slot);
                let text_label = self.code_assembler.create_label();
                self.emit_integer_check(ValueOperand::SlotValue(key_slot), text_label);
                let assembler = &mut self.code_assembler;
                let key_field = find_cell_field(slot_base, key_slot);
                let tag_field = find_tag_field(slot_base, key_slot);
                assembler.emit_load_memory(RSI_REGISTER, key_field);
                emit_form_compare(assembler);
                assembler.emit_jump_if(NOT_EQUAL_CONDITION, table_label);
                assembler.emit_base_operation(
                    LOAD_HALF,
                    RCX_REGISTER,
                    RAX_REGISTER,
                    USED_COUNT_OFFSET as u8,
                );
                assembler.emit_register_operation(CMP_OPCODE, RSI_REGISTER, RCX_REGISTER);
                assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, missing_label);
                assembler.emit_bytes(&[0x48, 0xC1, 0xE6, 0x04]); // shl rsi, 4
                assembler.emit_bytes(&[0x48, 0x8D, 0x54, 0x30, ARRAY_HEADER_SIZE as u8]); // lea rdx, [rax+rsi+32]
                assembler.begin_cold_code();
                assembler.place_label(table_label);
                emit_hint_search(assembler, None, found_label, makes_references);
                if is_opening {
                    assembler.emit_jump(missing_label);
                }
                emit_search_call(
                    assembler,
                    NPHP_FIND_NUMBER_ITEM_ADDRESS,
                    (found_label, missing_label),
                );
                assembler.place_label(text_label);
                if is_opening {
                    assembler.emit_jump(missing_label);
                }
                if !is_whole {
                    assembler.emit_compare_byte(tag_field, TEXT_TAG);
                    assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
                    assembler.emit_load_memory(RSI_REGISTER, key_field);
                    emit_search_call(
                        assembler,
                        NPHP_FIND_TEXT_ITEM_ADDRESS,
                        (found_label, missing_label),
                    );
                }
                assembler.end_cold_code();
            }
        }
        // A place whose element was taken out.
        let assembler = &mut self.code_assembler;
        emit_tag_compare(assembler, RDX_REGISTER, UNSET_TAG);
        assembler.emit_jump_if(EQUAL_CONDITION, missing_label);
        assembler.place_label(found_label);
    }

    /// [`Self::emit_item_search`] for a key written in the script: looked at
    /// first is the place the last search from here found.
    fn emit_hinted_search(
        &mut self,
        cell_offset: u32,
        (found_label, missing_label): (CodeLabel, CodeLabel),
        is_opening: bool,
    ) {
        let last_hint = self.place_hint_count.saturating_sub(1);
        let hint_field = self.place_hint_field + 4 * self.used_hint_count.min(last_hint);
        self.used_hint_count += 1;
        let search_label = self.code_assembler.create_label();
        let text_offset = self.find_payload_offset(cell_offset);
        let packed_word = self.find_packed_key(text_offset);
        let makes_references = self.makes_references;
        let assembler = &mut self.code_assembler;
        assembler.emit_load_address(RSI_REGISTER, text_offset);
        emit_form_compare(assembler);
        assembler.emit_jump_if(EQUAL_CONDITION, missing_label);
        // The runtime looks through the elements that are references.
        const _: () = assert!(LIST_FORM == 0 && SHARED_FORM == 0x80);
        if makes_references {
            assembler.emit_jump_if(SIGN_CONDITION, search_label);
        }
        if packed_word != 0 {
            // What a table keeps for a short key: its bytes.
            assembler.emit_load_constant(RSI_REGISTER, packed_word as i64);
        }
        assembler.emit_half_load(RCX_REGISTER, hint_field);
        assembler.emit_base_operation(
            COMPARE_HALF,
            RCX_REGISTER,
            RAX_REGISTER,
            USED_COUNT_OFFSET as u8,
        );
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, search_label);
        assembler.emit_base_operation(
            LOAD_HALF,
            RDI_REGISTER,
            RAX_REGISTER,
            ROOM_COUNT_OFFSET as u8,
        );
        assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RDI_REGISTER);
        assembler.emit_bytes(&[0x48, 0xC1, 0xE2, 0x04]); // shl rdx, 4
        assembler.emit_bytes(&[0x48, 0x8D, 0x54, 0x10, ARRAY_HEADER_SIZE as u8]); // lea rdx, [rax+rdx+32]
        assembler.emit_bytes(&[0x48, 0x3B, 0x34, 0xCA]); // cmp rsi, [rdx+rcx*8]
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, search_label);
        // Whether it is a string, not a whole number equal to its address,
        // is the first bit of its hash.
        assembler.emit_bytes(&[0x48, 0x8D, 0x14, 0xFA]); // lea rdx, [rdx+rdi*8]
        assembler.emit_bytes(&[0x83, 0x3C, 0x8A, 0x00]); // cmp dword [rdx+rcx*4], 0
        assembler.emit_jump_if(NOT_SIGN_CONDITION, search_label);
        assembler.emit_bytes(&[0x48, 0xC1, 0xE1, 0x04]); // shl rcx, 4
        assembler.emit_bytes(&[0x48, 0x8D, 0x54, 0x08, ARRAY_HEADER_SIZE as u8]); // lea rdx, [rax+rcx+32]
        emit_tag_compare(assembler, RDX_REGISTER, UNSET_TAG);
        assembler.emit_jump_if(EQUAL_CONDITION, search_label);
        assembler.begin_cold_code();
        assembler.place_label(search_label);
        if packed_word != 0 {
            assembler.emit_load_address(RSI_REGISTER, text_offset);
        }
        assembler.emit_load_effective(RDX_REGISTER, hint_field);
        if is_opening {
            // The cell, for the runtime to open the element if it isn't there.
            assembler.emit_push_extended(0);
        }
        assembler.emit_register_operation(MOV_OPCODE, RDI_REGISTER, RAX_REGISTER);
        assembler.emit_call_address(NPHP_FIND_WRITTEN_ITEM_ADDRESS);
        if is_opening {
            assembler.emit_pop_extended(0);
        }
        emit_search_end(assembler, (found_label, missing_label));
        assembler.end_cold_code();
        assembler.place_label(found_label);
    }

    /// rax and rcx = the source's value and type, with a use of its own: that
    /// of a temporary value which `is_moved`. rdx and rsi stay. On to
    /// `general_label`, with nothing done, when it has no value.
    fn emit_source_load(
        &mut self,
        bytecode_program: &BytecodeProgram,
        source_operand: ValueOperand,
        is_moved: bool,
        general_label: CodeLabel,
    ) {
        let source_slot = match source_operand {
            ValueOperand::SlotValue(source_slot) => source_slot,
            ValueOperand::ConstantValue(integer_value) => {
                let assembler = &mut self.code_assembler;
                assembler.emit_load_constant(RAX_REGISTER, integer_value);
                assembler.emit_load_constant(RCX_REGISTER, i64::from(INTEGER_TAG));
                return;
            }
            ValueOperand::ConstantItem(_) => {
                // One the program never frees.
                self.emit_operand_address(bytecode_program, RCX_REGISTER, source_operand, 0, 0);
                let assembler = &mut self.code_assembler;
                assembler.emit_base_operation(LOAD_WORD, RAX_REGISTER, RCX_REGISTER, 0);
                assembler.emit_base_operation(LOAD_WORD, RCX_REGISTER, RCX_REGISTER, TAG_OFFSET);
                return;
            }
        };
        let value_field = find_cell_field(self.slot_base, source_slot);
        let tag_field = find_tag_field(self.slot_base, source_slot);
        let is_text_free = self.is_text_free(source_slot);
        if self.is_surely_whole(source_slot) {
            let assembler = &mut self.code_assembler;
            assembler.emit_load_memory(RAX_REGISTER, value_field);
            assembler.emit_load_constant(RCX_REGISTER, i64::from(INTEGER_TAG));
            return;
        }
        if self.is_surely_number(source_slot) {
            let assembler = &mut self.code_assembler;
            assembler.emit_load_memory(RCX_REGISTER, tag_field);
            assembler.emit_load_memory(RAX_REGISTER, value_field);
            return;
        }
        let assembler = &mut self.code_assembler;
        let ready_label = assembler.create_label();
        assembler.emit_load_memory(RCX_REGISTER, tag_field);
        // A slot a call's frame starts with has a type only in its first
        // byte, until a value is written.
        const _: () = assert!(UNSET_TAG == 0);
        assembler.emit_bytes(&[0x84, 0xC9]); // test cl, cl
        assembler.emit_jump_if(EQUAL_CONDITION, general_label);
        assembler.emit_load_memory(RAX_REGISTER, value_field);
        if is_text_free {
            return;
        }
        if !is_moved {
            emit_block_use(assembler, ready_label, None, false);
            return;
        }
        let block_label = assembler.create_label();
        assembler.emit_bytes(&[0x80, 0xF9, TEXT_TAG]); // cmp cl, imm8
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, block_label);
        assembler.place_label(ready_label);
        assembler.begin_cold_code();
        assembler.place_label(block_label);
        assembler.emit_store_tag(tag_field, UNSET_TAG);
        assembler.emit_jump(ready_label);
        assembler.end_cold_code();
    }

    /// The value rax of the type rcx in the place of the element at rdx,
    /// which is let go of. A string moved from `moved_slot`, a temporary
    /// value, changes places with a string the element held in one of the
    /// two smallest blocks: the old one waits in the slot, where the next
    /// string made is written in its block when nothing else uses it, so
    /// a loop that names an element again on each turn asks for no
    /// memory. A longer string is let go of at once, as it was. A string
    /// that is not moved, over a string, is the runtime's to store or to
    /// write into the element's block (`nphp_replace_text`).
    fn emit_item_store(&mut self, moved_slot: Option<u32>) {
        let slot_base = self.slot_base;
        let assembler = &mut self.code_assembler;
        let release_label = assembler.create_label();
        let store_label = assembler.create_label();
        let done_label = assembler.create_label();
        emit_tag_compare(assembler, RDX_REGISTER, TEXT_TAG);
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, release_label);
        assembler.place_label(store_label);
        emit_value_store(assembler);
        assembler.place_label(done_label);
        assembler.begin_cold_code();
        assembler.place_label(release_label);
        if moved_slot.is_none() {
            let plain_label = assembler.create_label();
            assembler.emit_bytes(&[0x80, 0xF9, TEXT_TAG]); // cmp cl, imm8
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, plain_label);
            emit_tag_compare(assembler, RDX_REGISTER, TEXT_TAG);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, plain_label);
            for register_code in [RAX_REGISTER, RCX_REGISTER, RDX_REGISTER, RDX_REGISTER] {
                assembler.emit_push(register_code);
            }
            assembler.emit_register_operation(MOV_OPCODE, RDI_REGISTER, RDX_REGISTER);
            assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RAX_REGISTER);
            assembler.emit_call_address(NPHP_REPLACE_TEXT_ADDRESS);
            // The pops leave the flags as they are.
            assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
            for register_code in [RDX_REGISTER, RDX_REGISTER, RCX_REGISTER, RAX_REGISTER] {
                assembler.emit_pop(register_code);
            }
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, done_label);
            assembler.emit_jump(store_label);
            assembler.place_label(plain_label);
        }
        if let Some(moved_slot) = moved_slot {
            let plain_label = assembler.create_label();
            assembler.emit_bytes(&[0x80, 0xF9, TEXT_TAG]); // cmp cl, imm8
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, plain_label);
            emit_tag_compare(assembler, RDX_REGISTER, TEXT_TAG);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, plain_label);
            assembler.emit_base_operation(LOAD_WORD, RDI_REGISTER, RDX_REGISTER, 0);
            assembler.emit_base_operation(
                CONSTANT_HALF,
                COMPARE_NUMBER,
                RDI_REGISTER,
                TEXT_SIZE_OFFSET as u8,
            );
            assembler.emit_bytes(&[SWAPPED_BLOCK_SIZE]);
            assembler.emit_jump_if(ABOVE_CONDITION, plain_label);
            assembler.emit_store_memory(find_cell_field(slot_base, moved_slot), RDI_REGISTER);
            assembler.emit_store_tag(find_tag_field(slot_base, moved_slot), TEXT_TAG);
            assembler.emit_jump(store_label);
            assembler.place_label(plain_label);
        }
        // Twice, to keep the stack aligned for the call.
        for register_code in [RAX_REGISTER, RCX_REGISTER, RDX_REGISTER, RDX_REGISTER] {
            assembler.emit_push(register_code);
        }
        assembler.emit_register_operation(MOV_OPCODE, RDI_REGISTER, RDX_REGISTER);
        assembler.emit_call_address(NPHP_RELEASE_CELL_ADDRESS);
        for register_code in [RDX_REGISTER, RDX_REGISTER, RCX_REGISTER, RAX_REGISTER] {
            assembler.emit_pop(register_code);
        }
        assembler.emit_jump(store_label);
        assembler.end_cold_code();
    }

    /// `[] = source` on the array rax points at, a list of the variable's
    /// own with room for it. r8 is the array's cell, for the runtime to make
    /// the room when there is none, where `full_label` is placed.
    fn emit_item_append(
        &mut self,
        bytecode_program: &BytecodeProgram,
        source_operand: ValueOperand,
        is_moved: bool,
        (full_label, general_label): (CodeLabel, CodeLabel),
    ) {
        let assembler = &mut self.code_assembler;
        let roomy_label = assembler.create_label();
        assembler.begin_cold_code();
        assembler.place_label(full_label);
        assembler.emit_bytes(&[0x4C, 0x89, 0xC7]); // mov rdi, r8
        assembler.emit_call_address(NPHP_MAKE_LIST_ROOM_ADDRESS);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, general_label);
        assembler.emit_base_operation(
            LOAD_HALF,
            RDX_REGISTER,
            RAX_REGISTER,
            USED_COUNT_OFFSET as u8,
        );
        assembler.emit_jump(roomy_label);
        assembler.end_cold_code();
        emit_form_compare(assembler);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        let used_offset = USED_COUNT_OFFSET as u8;
        assembler.emit_base_operation(LOAD_HALF, RDX_REGISTER, RAX_REGISTER, used_offset);
        assembler.emit_base_operation(
            COMPARE_HALF,
            RDX_REGISTER,
            RAX_REGISTER,
            ROOM_COUNT_OFFSET as u8,
        );
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, full_label);
        // A list whose last elements were taken off may have another key;
        // one with no element and no key yet has all but its first bit 0.
        const _: () = assert!(NEXT_KEY_BITS == i64::MAX);
        assembler.emit_base_operation(LOAD_WORD, RCX_REGISTER, RAX_REGISTER, NEXT_KEY_OFFSET as u8);
        assembler.emit_bytes(&[0x48, 0x0F, 0xBA, 0xF1, 0x3F]); // btr rcx, 63
        assembler.emit_register_operation(CMP_OPCODE, RCX_REGISTER, RDX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        assembler.place_label(roomy_label);
        // The next key is the count of places, here and where the runtime
        // made the room: both are one more after this. Each is written once
        // and not read again, or the next turn of a loop would wait for it.
        assembler.emit_bytes(&[0x4C, 0x8D, 0x4A, 0x01]); // lea r9, [rdx+1]
        assembler.emit_bytes(&[0x48, 0xC1, 0xE2, 0x04]); // shl rdx, 4
        assembler.emit_bytes(&[0x48, 0x8D, 0x54, 0x10, ARRAY_HEADER_SIZE as u8]); // lea rdx, [rax+rdx+32]
        assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RAX_REGISTER);
        self.emit_source_load(bytecode_program, source_operand, is_moved, general_label);
        let assembler = &mut self.code_assembler;
        emit_value_store(assembler);
        assembler.emit_base_operation(
            STEP_HALF,
            STEP_NUMBER,
            RSI_REGISTER,
            ELEMENT_COUNT_OFFSET as u8,
        );
        assembler.emit_bytes(&[0x44, 0x89, 0x4E, USED_COUNT_OFFSET as u8]); // mov [rsi+used], r9d
        assembler.emit_bytes(&[0x4C, 0x89, 0x4E, NEXT_KEY_OFFSET as u8]); // mov [rsi+next], r9
    }

    /// An array written in the script copied into a slot, or a slot
    /// emptied (`None`), when the slot holds a list of its own: the list
    /// keeps its room ([`ArrayValue::refill_list`],
    /// [`ArrayValue::empty_list`]). Done here for a list of few plain
    /// values; the runtime does the others (rdi the slot's cell, rsi that
    /// of the array written in the script). On to `done_label` then, else
    /// to what follows.
    ///
    /// [`ArrayValue::refill_list`]: crate::array_blocks::ArrayValue::refill_list
    /// [`ArrayValue::empty_list`]: crate::array_blocks::ArrayValue::empty_list
    pub(super) fn emit_list_refill(
        &mut self,
        list_slot: u32,
        written_list: Option<(&ArrayValue, u32)>,
        done_label: CodeLabel,
    ) {
        let cell_field = find_cell_field(self.slot_base, list_slot);
        let tag_field = find_tag_field(self.slot_base, list_slot);
        let assembler = &mut self.code_assembler;
        let other_label = assembler.create_label();
        let call_label = assembler.create_label();
        assembler.begin_cold_code();
        assembler.place_label(call_label);
        assembler.emit_load_effective(RDI_REGISTER, cell_field);
        let routine_address = match written_list {
            Some((_, written_cell)) => {
                assembler.emit_load_address(RSI_REGISTER, written_cell);
                NPHP_REFILL_LIST_ADDRESS
            }
            None => NPHP_EMPTY_LIST_ADDRESS,
        };
        assembler.emit_call_address(routine_address);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, done_label);
        assembler.emit_jump(other_label);
        assembler.end_cold_code();
        assembler.emit_compare_byte(tag_field, ARRAY_TAG);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
        let written_values = match written_list {
            Some((array_value, _)) => list_plain_values(array_value),
            None => Some(Vec::new()),
        };
        let Some(written_values) = written_values else {
            assembler.emit_jump(call_label);
            assembler.place_label(other_label);
            return;
        };
        let written_count = written_values.len() as u32;
        assembler.emit_load_memory(RAX_REGISTER, cell_field);
        emit_own_check(assembler, call_label);
        emit_form_compare(assembler);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, call_label);
        // Room for the values, and no more than is kept.
        let room_offset = ROOM_COUNT_OFFSET as u8;
        assembler.emit_base_operation(LOAD_HALF, RCX_REGISTER, RAX_REGISTER, room_offset);
        assembler.emit_bytes(&[0x83, 0xE9, written_count as u8]); // sub ecx, imm8
        let most_left = MOST_KEPT_ROOM - written_count;
        if most_left <= i8::MAX as u32 {
            assembler.emit_bytes(&[0x83, 0xF9, most_left as u8]); // cmp ecx, imm8
        } else {
            assembler.emit_bytes(&[0x81, 0xF9]); // cmp ecx, imm32
            assembler.emit_bytes(&most_left.to_le_bytes());
        }
        assembler.emit_jump_if(ABOVE_CONDITION, call_label);
        if written_count == 0 {
            // The values it has are let go of: plain ones need nothing.
            let value_label = assembler.create_label();
            let emptied_label = assembler.create_label();
            let used_offset = USED_COUNT_OFFSET as u8;
            assembler.emit_base_operation(LOAD_HALF, RCX_REGISTER, RAX_REGISTER, used_offset);
            assembler.emit_bytes(&[0x83, 0xF9, MOST_SCANNED_VALUES]); // cmp ecx, imm8
            assembler.emit_jump_if(ABOVE_CONDITION, call_label);
            assembler.emit_bytes(&[0xC1, 0xE1, 0x04]); // shl ecx, 4
            assembler.place_label(value_label);
            assembler.emit_bytes(&[0x83, 0xE9, ARRAY_ITEM_SIZE as u8]); // sub ecx, 16
            assembler.emit_jump_if(BELOW_CONDITION, emptied_label);
            // cmp byte [rax + rcx + 40], imm8
            const FIRST_TAG_OFFSET: u8 = ARRAY_HEADER_SIZE as u8 + TAG_OFFSET;
            assembler.emit_bytes(&[0x80, 0x7C, 0x08, FIRST_TAG_OFFSET, TEXT_TAG]);
            assembler.emit_jump_if(BELOW_CONDITION, value_label);
            assembler.emit_jump(call_label);
            assembler.place_label(emptied_label);
        } else {
            assembler.emit_base_operation(
                CONSTANT_HALF,
                COMPARE_NUMBER,
                RAX_REGISTER,
                USED_COUNT_OFFSET as u8,
            );
            assembler.emit_bytes(&[0]);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, call_label);
            for (place_index, &(value_tag, cell_payload)) in written_values.iter().enumerate() {
                let item_offset = (ARRAY_HEADER_SIZE + ARRAY_ITEM_SIZE * place_index) as u8;
                emit_word_store(assembler, item_offset, cell_payload as i64);
                emit_word_store(assembler, item_offset + TAG_OFFSET, i64::from(value_tag));
            }
        }
        // Both counts, the array's own pointer, the next key, and the room
        // PHP has for a new array (no more kept of the old one's).
        assembler.emit_bytes(&[0xC6, 0x40, KEY_MARKS_OFFSET as u8, 0]); // mov byte [rax+6], 0
        const _: () = assert!(USED_COUNT_OFFSET == ELEMENT_COUNT_OFFSET + 4);
        emit_word_store(
            assembler,
            ELEMENT_COUNT_OFFSET as u8,
            i64::from(written_count) << 32 | i64::from(written_count),
        );
        assembler.emit_bytes(&[0xC7, 0x40, POINTER_PLACE_OFFSET as u8, 0, 0, 0, 0]); // mov dword [rax+20], 0
        let next_key = match written_count {
            0 => NO_NEXT_KEY,
            _ => i64::from(written_count),
        };
        emit_word_store(assembler, NEXT_KEY_OFFSET as u8, next_key);
        assembler.emit_jump(done_label);
        assembler.place_label(other_label);
    }

    /// At the head of a loop of one step on a list: the runtime does its
    /// usual turns at once, and the loop's own code the others, one at a
    /// time (the first one of a list with no room, which makes it). To
    /// `end_label`, the instruction after the loop, when the loop is over.
    pub(super) fn emit_list_turns(&mut self, list_turns: ListTurns, end_label: CodeLabel) {
        let key_field = find_cell_field(self.slot_base, list_turns.key_slot);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_effective(RDI_REGISTER, key_field);
        assembler.emit_load_constant(RSI_REGISTER, list_turns.slot_offsets as i64);
        assembler.emit_load_constant(RDX_REGISTER, list_turns.limit_number);
        assembler.emit_call_address(list_turns.routine_address);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, end_label);
    }

    /// Before the next turn of a `foreach` with a short body, when it is
    /// its first: the runtime does its usual turns at once, and the
    /// loop's own code the others, one at a time. To `end_label`, the
    /// instruction after the loop, when a turn left it.
    pub(super) fn emit_walk_turns(&mut self, walk_turns: WalkTurns, end_label: CodeLabel) {
        let list_field = find_cell_field(self.slot_base, walk_turns.list_slot);
        let place_field = find_cell_field(self.slot_base, walk_turns.list_slot + 1);
        let assembler = &mut self.code_assembler;
        let turns_label = assembler.create_label();
        let walk_label = assembler.create_label();
        assembler.emit_compare_memory_constant(place_field, 0);
        assembler.emit_jump_if(EQUAL_CONDITION, turns_label);
        assembler.begin_cold_code();
        assembler.place_label(turns_label);
        assembler.emit_load_effective(RDI_REGISTER, list_field);
        assembler.emit_load_constant(RSI_REGISTER, walk_turns.slot_offsets as i64);
        assembler.emit_load_constant(RDX_REGISTER, walk_turns.turn_shape as i64);
        assembler.emit_call_address(NPHP_WALK_TURNS_ADDRESS);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, end_label);
        assembler.emit_jump(walk_label);
        assembler.end_cold_code();
        assembler.place_label(walk_label);
    }

    /// `target = next($source)` and the others of an array's own pointer
    /// ([`CodeInstruction::UsePointer`]) where they are quick: in an array
    /// with an element in each of its places, whose pointer is at one of
    /// them and stays at one, which nothing else uses when the pointer
    /// moves, and for a value that is no string and no array (`key`: in a
    /// list). On to the label this gives, with nothing done, for any
    /// other, which the runtime does.
    pub(super) fn emit_quick_pointer(
        &mut self,
        [target_slot, source_slot]: [u32; 2],
        pointer_use: PointerUse,
    ) -> CodeLabel {
        let slot_base = self.slot_base;
        let assembler = &mut self.code_assembler;
        let call_label = assembler.create_label();
        let pointer_offset = POINTER_PLACE_OFFSET as u8;
        assembler.emit_compare_byte(find_tag_field(slot_base, source_slot), ARRAY_TAG);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, call_label);
        assembler.emit_load_memory(RAX_REGISTER, find_cell_field(slot_base, source_slot));
        assembler.emit_base_operation(
            LOAD_HALF,
            RCX_REGISTER,
            RAX_REGISTER,
            USED_COUNT_OFFSET as u8,
        );
        assembler.emit_base_operation(
            COMPARE_HALF,
            RCX_REGISTER,
            RAX_REGISTER,
            ELEMENT_COUNT_OFFSET as u8,
        );
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, call_label);
        assembler.emit_base_operation(LOAD_HALF, RSI_REGISTER, RAX_REGISTER, pointer_offset);
        assembler.emit_bytes(&[0x39, 0xCE]); // cmp esi, ecx
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, call_label);
        // esi = the place the pointer is at after it.
        match pointer_use {
            PointerUse::ReadValue | PointerUse::ReadPosition | PointerUse::ReadKey => {}
            PointerUse::MoveNext => {
                assembler.emit_bytes(&[0xFF, 0xC6]); // inc esi
                assembler.emit_bytes(&[0x39, 0xCE]); // cmp esi, ecx
                assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, call_label);
            }
            PointerUse::MovePrevious => {
                assembler.emit_bytes(&[0x83, 0xEE, 0x01]); // sub esi, 1
                assembler.emit_jump_if(BELOW_CONDITION, call_label);
            }
            PointerUse::MoveFirst => assembler.emit_bytes(&[0x31, 0xF6]), // xor esi, esi
            PointerUse::MoveLast => assembler.emit_bytes(&[0x8D, 0x71, 0xFF]), // lea esi, [rcx-1]
        }
        if pointer_use.is_moving() {
            emit_own_check(assembler, call_label);
        }
        if pointer_use == PointerUse::ReadKey {
            emit_form_compare(assembler);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, call_label);
            assembler.emit_bytes(&[0x89, 0xF0]); // mov eax, esi
            self.emit_store_tagged(target_slot, RAX_REGISTER, INTEGER_TAG);
            return call_label;
        }
        assembler.emit_bytes(&[0x89, 0xF2]); // mov edx, esi
        assembler.emit_bytes(&[0x48, 0xC1, 0xE2, 0x04]); // shl rdx, 4
        assembler.emit_bytes(&[0x48, 0x8D, 0x54, 0x10, ARRAY_HEADER_SIZE as u8]); // lea rdx, [rax+rdx+32]
        assembler.emit_base_operation(LOAD_WORD, RCX_REGISTER, RDX_REGISTER, TAG_OFFSET);
        assembler.emit_bytes(&[0x80, 0xF9, TEXT_TAG]); // cmp cl, imm8
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, call_label);
        if pointer_use.is_moving() {
            assembler.emit_bytes(&[0x89, 0x70, pointer_offset]); // mov [rax+disp8], esi
        }
        assembler.emit_base_operation(LOAD_WORD, RAX_REGISTER, RDX_REGISTER, 0);
        self.emit_pair_release(target_slot, (RAX_REGISTER, RCX_REGISTER));
        let assembler = &mut self.code_assembler;
        assembler.emit_store_memory(find_cell_field(slot_base, target_slot), RAX_REGISTER);
        assembler.emit_store_memory(find_tag_field(slot_base, target_slot), RCX_REGISTER);
        call_label
    }

    /// `unset` of an element of the array rax points at.
    fn emit_item_removal(&mut self, item_key: ItemKey, general_label: CodeLabel) {
        self.emit_key_load(item_key, general_label);
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(MOV_OPCODE, RDI_REGISTER, RAX_REGISTER);
        assembler.emit_call_address(NPHP_REMOVE_OWN_ITEM_ADDRESS);
        // Not done where the array may move: the runtime does it then,
        // with the place that holds the array.
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
    }

    /// `++`, `--`, `+=` and `-=` where the element at rdx and the source are
    /// whole numbers, and so is what they give.
    fn emit_number_change(
        &mut self,
        bytecode_program: &BytecodeProgram,
        path_action: PathAction,
        source_operand: Option<ValueOperand>,
        result_slot: u32,
        general_label: CodeLabel,
    ) -> Option<()> {
        let assembler = &mut self.code_assembler;
        emit_tag_compare(assembler, RDX_REGISTER, INTEGER_TAG);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        assembler.emit_base_operation(LOAD_WORD, RAX_REGISTER, RDX_REGISTER, 0);
        let mut result_register = RAX_REGISTER;
        match path_action {
            PathAction::StepValue {
                step_direction,
                gives_old,
            } => {
                if gives_old && result_slot != NO_RESULT_SLOT {
                    result_register = RSI_REGISTER;
                    assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RAX_REGISTER);
                }
                let is_down = step_direction == StepDirection::StepDown;
                assembler.emit_add_small(RAX_REGISTER, if is_down { -1 } else { 1 });
            }
            PathAction::ComputeNumber(arithmetic_operator) => {
                let source_operand = source_operand?;
                match source_operand {
                    ValueOperand::SlotValue(source_slot) => {
                        self.emit_integer_check(source_operand, general_label);
                        let assembler = &mut self.code_assembler;
                        assembler.emit_load_memory(
                            RCX_REGISTER,
                            find_cell_field(self.slot_base, source_slot),
                        );
                    }
                    ValueOperand::ConstantValue(integer_value) => {
                        assembler.emit_load_constant(RCX_REGISTER, integer_value);
                    }
                    ValueOperand::ConstantItem(constant_index) => {
                        let constant_item =
                            bytecode_program.constant_items.get(constant_index as usize);
                        match constant_item {
                            Some(ScriptConstant::IntegerNumber(integer_value)) => {
                                assembler.emit_load_constant(RCX_REGISTER, *integer_value);
                            }
                            _ => assembler.emit_jump(general_label),
                        }
                    }
                }
                let operation_opcode = if arithmetic_operator == ArithmeticOperator::AddOperator {
                    ADD_OPCODE
                } else {
                    SUB_OPCODE
                };
                let assembler = &mut self.code_assembler;
                assembler.emit_register_operation(operation_opcode, RAX_REGISTER, RCX_REGISTER);
            }
            _ => unreachable!("only the changes of numbers"),
        }
        let assembler = &mut self.code_assembler;
        assembler.emit_jump_if(OVERFLOW_CONDITION, general_label);
        assembler.emit_base_operation(STORE_WORD, RAX_REGISTER, RDX_REGISTER, 0);
        if result_slot != NO_RESULT_SLOT {
            self.emit_store_slot(result_slot, result_register);
        }
        Some(())
    }

    /// Where the block a string's constant cell points at is, in the
    /// constant data.
    fn find_packed_key(&self, text_offset: u32) -> u64 {
        let (length_start, bytes_start) = (
            text_offset as usize + TEXT_LENGTH_OFFSET as usize,
            text_offset as usize + TEXT_HEADER_SIZE as usize,
        );
        let length_bytes = &self.constant_bytes[length_start..length_start + 4];
        let text_length = u32::from_le_bytes(length_bytes.try_into().expect("4 bytes")) as usize;
        pack_key_bytes(&self.constant_bytes[bytes_start..bytes_start + text_length])
    }

    fn find_payload_offset(&self, cell_offset: u32) -> u32 {
        let payload_start = cell_offset as usize;
        let payload_bytes = &self.constant_bytes[payload_start..payload_start + 4];
        u32::from_le_bytes(payload_bytes.try_into().expect("4 bytes"))
    }
}

/// The types and the values of a list written in the script that
/// [`NativeCompiler::emit_list_refill`] writes itself: few and plain.
fn list_plain_values(array_value: &ArrayValue) -> Option<Vec<(u8, u64)>> {
    let array_view = array_value.find_view();
    let value_count = array_view.count_places();
    if value_count > MOST_WRITTEN_VALUES || !array_view.is_plain_list() {
        return None;
    }
    (0..value_count)
        .map(|place_index| {
            Some(
                match array_view.find_place_value(place_index)?.view_value() {
                    ValueView::NullValue => (NULL_TAG, 0),
                    ValueView::BooleanValue(false) => (FALSE_TAG, 0),
                    ValueView::BooleanValue(true) => (TRUE_TAG, 0),
                    ValueView::IntegerNumber(whole_number) => (INTEGER_TAG, whole_number as u64),
                    ValueView::FloatNumber(float_number) => (FLOAT_TAG, float_number.to_bits()),
                    ValueView::TextBytes(_)
                    | ValueView::ArrayItems(_)
                    | ValueView::ClosureItem(_) => return None,
                },
            )
        })
        .collect()
}

/// `mov qword [rax + offset], number`, by rcx when it is a long one.
fn emit_word_store(assembler: &mut CodeAssembler, block_offset: u8, word_value: i64) {
    if let Ok(short_value) = i32::try_from(word_value) {
        assembler.emit_base_operation(CONSTANT_STORE, 0, RAX_REGISTER, block_offset);
        assembler.emit_bytes(&short_value.to_le_bytes());
    } else {
        assembler.emit_load_constant(RCX_REGISTER, word_value);
        assembler.emit_base_operation(STORE_WORD, RCX_REGISTER, RAX_REGISTER, block_offset);
    }
}

/// The first or the last value of the array rax points at, in rax with its
/// type in rdx, when it is one that nothing counts the uses of.
fn emit_end_value(assembler: &mut CodeAssembler, function_number: i64, general_label: CodeLabel) {
    const _: () = assert!(ARRAY_HEADER_SIZE == 32 && ARRAY_ITEM_SIZE == 16);
    const _: () = assert!(UNSET_TAG == 0 && NULL_TAG == 1 && TEXT_TAG == FLOAT_TAG + 1);
    // One with references is a number below 0.
    const _: () = assert!(LIST_FORM == 0 && SHARED_FORM == 0x80);
    emit_form_compare(assembler);
    assembler.emit_jump_if(LESS_CONDITION, general_label);
    assembler.emit_base_operation(
        LOAD_HALF,
        RCX_REGISTER,
        RAX_REGISTER,
        USED_COUNT_OFFSET as u8,
    );
    assembler.emit_bytes(&[0x85, 0xC9]); // test ecx, ecx
    assembler.emit_jump_if(EQUAL_CONDITION, general_label);
    if function_number == LAST_VALUE_FUNCTION {
        assembler.emit_bytes(&[0x48, 0xC1, 0xE1, 0x04]); // shl rcx, 4
        assembler.emit_bytes(&[0x48, 0x8B, 0x54, 0x08, 0x18]); // mov rdx, [rax+rcx+24]
        assembler.emit_bytes(&[0x48, 0x8B, 0x44, 0x08, 0x10]); // mov rax, [rax+rcx+16]
    } else {
        assembler.emit_bytes(&[0x48, 0x8B, 0x50, 0x28]); // mov rdx, [rax+40]
        assembler.emit_bytes(&[0x48, 0x8B, 0x40, 0x20]); // mov rax, [rax+32]
    }
    assembler.emit_bytes(&[0x8D, 0x4A, 0xFF]); // lea ecx, [rdx-1]
    assembler.emit_bytes(&[0x80, 0xF9, TEXT_TAG - 1]); // cmp cl, imm8
    assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, general_label);
}

/// `array_key_first` or `array_is_list` of the array rax points at, which
/// has not the form of a plain list, by the key of a table's first place:
/// on to `given_label` with the answer in rax and rdx, or to
/// `general_label`.
fn emit_first_key(
    assembler: &mut CodeAssembler,
    function_number: i64,
    (general_label, given_label): (CodeLabel, CodeLabel),
) {
    const _: () = assert!(ARRAY_HEADER_SIZE == 32 && ARRAY_ITEM_SIZE == 16);
    assembler.emit_bytes(&[0xF6, 0x40, BLOCK_FORM_OFFSET as u8, TABLE_FORM]); // test byte [rax+5], imm8
    assembler.emit_jump_if(EQUAL_CONDITION, general_label);
    assembler.emit_base_operation(
        CONSTANT_HALF,
        COMPARE_NUMBER,
        RAX_REGISTER,
        USED_COUNT_OFFSET as u8,
    );
    assembler.emit_bytes(&[0]);
    assembler.emit_jump_if(EQUAL_CONDITION, general_label);
    assembler.emit_bytes(&[0x80, 0x78, 0x28, UNSET_TAG]); // cmp byte [rax+40], imm8
    assembler.emit_jump_if(EQUAL_CONDITION, general_label);
    assembler.emit_base_operation(
        LOAD_HALF,
        RCX_REGISTER,
        RAX_REGISTER,
        ROOM_COUNT_OFFSET as u8,
    );
    // The keys come after the room for the values, 8 bytes each, and their
    // hashes after those: one below 0 is a string's.
    assembler.emit_bytes(&[0x48, 0x8D, 0x14, 0x49]); // lea rdx, [rcx+rcx*2]
    assembler.emit_bytes(&[0x83, 0x7C, 0xD0, 0x20, 0]); // cmp dword [rax+rdx*8+32], 0
    if function_number == IS_LIST_FUNCTION {
        let other_label = assembler.create_label();
        assembler.emit_jump_if(LESS_CONDITION, other_label);
        assembler.emit_bytes(&[0x48, 0xC1, 0xE1, 0x04]); // shl rcx, 4
        assembler.emit_bytes(&[0x48, 0x83, 0x7C, 0x08, 0x20, 0]); // cmp qword [rax+rcx+32], 0
        assembler.emit_jump_if(EQUAL_CONDITION, general_label);
        assembler.place_label(other_label);
        assembler.emit_load_constant(RAX_REGISTER, 0);
        assembler.emit_load_constant(RDX_REGISTER, i64::from(FALSE_TAG));
    } else {
        assembler.emit_jump_if(LESS_CONDITION, general_label);
        assembler.emit_bytes(&[0x48, 0xC1, 0xE1, 0x04]); // shl rcx, 4
        assembler.emit_bytes(&[0x48, 0x8B, 0x44, 0x08, 0x20]); // mov rax, [rax+rcx+32]
        assembler.emit_load_constant(RDX_REGISTER, i64::from(INTEGER_TAG));
    }
    assembler.emit_jump(given_label);
}

/// Compares the array's form with that of a list.
fn emit_form_compare(assembler: &mut CodeAssembler) {
    assembler.emit_base_operation(
        CONSTANT_BYTE,
        COMPARE_NUMBER,
        RAX_REGISTER,
        BLOCK_FORM_OFFSET as u8,
    );
    assembler.emit_bytes(&[LIST_FORM]);
}

/// Compares the type of the cell a register points at.
pub(super) fn emit_tag_compare(
    assembler: &mut CodeAssembler,
    cell_register: RegisterCode,
    value_tag: u8,
) {
    assembler.emit_base_operation(CONSTANT_BYTE, COMPARE_NUMBER, cell_register, TAG_OFFSET);
    assembler.emit_bytes(&[value_tag]);
}

/// On when the array rax points at has one use, `general_label` otherwise.
fn emit_own_check(assembler: &mut CodeAssembler, general_label: CodeLabel) {
    assembler.emit_base_operation(CONSTANT_HALF, COMPARE_NUMBER, RAX_REGISTER, 0);
    assembler.emit_bytes(&[1]);
    assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
}

/// rdx = the place `place_index` of the array rax points at.
fn emit_place_address(assembler: &mut CodeAssembler, place_index: i64) {
    let place_offset = ARRAY_HEADER_SIZE as i64 + ARRAY_ITEM_SIZE as i64 * place_index;
    if let Ok(short_offset) = i8::try_from(place_offset) {
        assembler.emit_bytes(&[0x48, 0x8D, 0x50, short_offset as u8]); // lea rdx, [rax+disp8]
        return;
    }
    assembler.emit_bytes(&[0x48, 0x8D, 0x90]); // lea rdx, [rax+disp32]
    assembler.emit_bytes(&(place_offset as u32).to_le_bytes());
}

/// [`CodeAssembler::emit_base_operation`] with any offset in a block.
fn emit_block_operation(
    assembler: &mut CodeAssembler,
    operation_bytes: &[u8],
    register_code: RegisterCode,
    base_register: RegisterCode,
    block_offset: u32,
) {
    if let Ok(base_offset) = i8::try_from(block_offset) {
        assembler.emit_base_operation(
            operation_bytes,
            register_code,
            base_register,
            base_offset as u8,
        );
    } else {
        assembler.emit_bytes(operation_bytes);
        assembler.emit_bytes(&[0x80 | (register_code << 3) | base_register]);
        assembler.emit_bytes(&block_offset.to_le_bytes());
    }
}

/// `mov qword [base + block_offset], simm32`.
fn emit_block_constant(
    assembler: &mut CodeAssembler,
    base_register: RegisterCode,
    block_offset: u32,
    constant_value: i32,
) {
    emit_block_operation(assembler, &[0x48, 0xC7], 0, base_register, block_offset);
    assembler.emit_bytes(&constant_value.to_le_bytes());
}

/// The cell at rdx = rax, of the type rcx.
fn emit_value_store(assembler: &mut CodeAssembler) {
    assembler.emit_base_operation(STORE_WORD, RAX_REGISTER, RDX_REGISTER, 0);
    assembler.emit_base_operation(STORE_WORD, RCX_REGISTER, RDX_REGISTER, TAG_OFFSET);
}

/// One use more of the string or the array rax, of the type rcx, then
/// `ready_label`, placed here; on to `array_label` for an array, if any.
/// `is_element`: it may be a reference, whose value it is then.
fn emit_block_use(
    assembler: &mut CodeAssembler,
    ready_label: CodeLabel,
    array_label: Option<CodeLabel>,
    is_element: bool,
) {
    let block_label = assembler.create_label();
    let used_label = assembler.create_label();
    let look_label = assembler.create_label();
    if is_element {
        assembler.place_label(look_label);
    }
    assembler.emit_bytes(&[0x80, 0xF9, TEXT_TAG]); // cmp cl, imm8
    assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, block_label);
    assembler.place_label(ready_label);
    assembler.begin_cold_code();
    assembler.place_label(block_label);
    assembler.emit_jump_if(NOT_EQUAL_CONDITION, array_label.unwrap_or(used_label));
    // All ones: one the program never frees.
    const _: () = assert!(STATIC_COUNT == u64::MAX && UNCOUNTED_USES == u32::MAX);
    assembler.emit_base_operation(CONSTANT_WORD, COMPARE_NUMBER, RAX_REGISTER, 0);
    assembler.emit_bytes(&[0xFF]);
    assembler.emit_jump_if(EQUAL_CONDITION, ready_label);
    assembler.emit_base_operation(STEP_WORD, STEP_NUMBER, RAX_REGISTER, 0);
    assembler.emit_jump(ready_label);
    if array_label.is_none() {
        assembler.place_label(used_label);
        if is_element {
            let array_label = assembler.create_label();
            assembler.emit_bytes(&[0x80, 0xF9, REFERENCE_TAG]); // cmp cl, imm8
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, array_label);
            let value_offset = HELD_VALUE_OFFSET as u8;
            assembler.emit_base_operation(
                LOAD_WORD,
                RCX_REGISTER,
                RAX_REGISTER,
                value_offset + TAG_OFFSET,
            );
            assembler.emit_base_operation(LOAD_WORD, RAX_REGISTER, RAX_REGISTER, value_offset);
            assembler.emit_jump(look_label);
            assembler.place_label(array_label);
        }
        assembler.emit_base_operation(CONSTANT_HALF, COMPARE_NUMBER, RAX_REGISTER, 0);
        assembler.emit_bytes(&[0xFF]);
        assembler.emit_jump_if(EQUAL_CONDITION, ready_label);
        assembler.emit_base_operation(STEP_HALF, STEP_NUMBER, RAX_REGISTER, 0);
        assembler.emit_jump(ready_label);
    }
    assembler.end_cold_code();
}

/// rdx = the element of the table rax whose key is the whole number rsi,
/// and on to `found_label`, when it is at the place kept for such a key
/// of this table (`ArrayView::find_place_hint`, which the runtime's
/// searches write); the code goes on here otherwise, with rax and rsi as
/// they were. rcx and rdi are used. A key written in the script is
/// `known_key` too.
fn emit_hint_search(
    assembler: &mut CodeAssembler,
    known_key: Option<i64>,
    found_label: CodeLabel,
    makes_references: bool,
) {
    const _: () = assert!(NUMBER_HINT_COUNT == 2048);
    let other_label = assembler.create_label();
    // An array with references, which may be a list, is looked in by the
    // runtime.
    if makes_references {
        emit_form_compare(assembler);
        assembler.emit_jump_if(SIGN_CONDITION, other_label);
    }
    // A table that uses more places than the kept places are looked at
    // for (`MOST_HINTED_PLACES`) is searched by the runtime.
    // cmp dword [rax+disp8], imm32
    assembler.emit_bytes(&[0x81, 0x78, USED_COUNT_OFFSET as u8]);
    assembler.emit_bytes(&(MOST_HINTED_PLACES + 1).to_le_bytes());
    assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, other_label);
    assembler.emit_register_operation(MOV_OPCODE, RCX_REGISTER, RAX_REGISTER);
    // The place of the block and the key, mixed as `find_place_hint`
    // mixes them.
    assembler.emit_bytes(&[0x48, 0xC1, 0xE9, 0x04]); // shr rcx, 4
    match known_key {
        // All that is left of the key once mixed, worked out here.
        Some(key_number) => {
            let mixed_number =
                (key_number << 5 ^ key_number) as u32 & (NUMBER_HINT_COUNT as u32 - 1);
            assembler.emit_bytes(&[0x81, 0xF1]); // xor ecx, imm32
            assembler.emit_bytes(&mixed_number.to_le_bytes());
        }
        None => {
            assembler.emit_bytes(&[0x48, 0x89, 0xF7]); // mov rdi, rsi
            assembler.emit_bytes(&[0x48, 0xC1, 0xE7, 0x05]); // shl rdi, 5
            assembler.emit_bytes(&[0x48, 0x31, 0xF7]); // xor rdi, rsi
            assembler.emit_bytes(&[0x48, 0x31, 0xF9]); // xor rcx, rdi
        }
    }
    assembler.emit_bytes(&[0x81, 0xE1, 0xFF, 0x07, 0x00, 0x00]); // and ecx, 2047
    assembler.emit_bytes(&[0x0F, 0xB7, 0x8C, 0x4B]); // movzx ecx, word [rbx+rcx*2+disp32]
    assembler.emit_bytes(&NUMBER_HINTS_FIELD.to_le_bytes());
    assembler.emit_base_operation(
        COMPARE_HALF,
        RCX_REGISTER,
        RAX_REGISTER,
        USED_COUNT_OFFSET as u8,
    );
    assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, other_label);
    assembler.emit_base_operation(
        LOAD_HALF,
        RDI_REGISTER,
        RAX_REGISTER,
        ROOM_COUNT_OFFSET as u8,
    );
    assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RDI_REGISTER);
    assembler.emit_bytes(&[0x48, 0xC1, 0xE2, 0x04]); // shl rdx, 4
    assembler.emit_bytes(&[0x48, 0x8D, 0x54, 0x10, ARRAY_HEADER_SIZE as u8]); // lea rdx, [rax+rdx+32]
    assembler.emit_bytes(&[0x48, 0x3B, 0x34, 0xCA]); // cmp rsi, [rdx+rcx*8]
    assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
    // A string whose block is at that number has the first bit of its
    // hash.
    assembler.emit_bytes(&[0x48, 0x8D, 0x14, 0xFA]); // lea rdx, [rdx+rdi*8]
    assembler.emit_bytes(&[0x83, 0x3C, 0x8A, 0x00]); // cmp dword [rdx+rcx*4], 0
    assembler.emit_jump_if(SIGN_CONDITION, other_label);
    assembler.emit_bytes(&[0x48, 0xC1, 0xE1, 0x04]); // shl rcx, 4
    assembler.emit_bytes(&[0x48, 0x8D, 0x54, 0x08, ARRAY_HEADER_SIZE as u8]); // lea rdx, [rax+rcx+32]
    emit_tag_compare(assembler, RDX_REGISTER, UNSET_TAG);
    assembler.emit_jump_if(NOT_EQUAL_CONDITION, found_label);
    assembler.place_label(other_label);
}

/// Calls a search of the runtime for the array rax and what rsi and rdx
/// have: rdx = the element, and on to the first label; to the second when
/// there is none.
fn emit_search_call(
    assembler: &mut CodeAssembler,
    routine_address: u64,
    end_labels: (CodeLabel, CodeLabel),
) {
    assembler.emit_register_operation(MOV_OPCODE, RDI_REGISTER, RAX_REGISTER);
    assembler.emit_call_address(routine_address);
    emit_search_end(assembler, end_labels);
}

/// What a search of the runtime gave, as [`emit_search_call`].
fn emit_search_end(
    assembler: &mut CodeAssembler,
    (found_label, missing_label): (CodeLabel, CodeLabel),
) {
    assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RAX_REGISTER);
    assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
    assembler.emit_jump_if(EQUAL_CONDITION, missing_label);
    assembler.emit_jump(found_label);
}

/// rdx = the element at the place rsi says of the array at rax.
pub(super) fn emit_walked_place(assembler: &mut CodeAssembler) {
    const _: () = assert!(ARRAY_HEADER_SIZE == 32 && ARRAY_ITEM_SIZE == 16);
    assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RSI_REGISTER);
    assembler.emit_bytes(&[0x48, 0xC1, 0xE2, 0x04]); // shl rdx, 4
    assembler.emit_bytes(&[0x48, 0x8D, 0x54, 0x10, ARRAY_HEADER_SIZE as u8]); // lea rdx, [rax+rdx+32]
}

/// Steps the place in rsi, on to `end_label` past the last one of the array
/// at rax.
pub(super) fn emit_next_place(assembler: &mut CodeAssembler, end_label: CodeLabel) {
    assembler.emit_add_constant(RSI_REGISTER, 1, false);
    assembler.emit_base_operation(
        COMPARE_HALF,
        RSI_REGISTER,
        RAX_REGISTER,
        USED_COUNT_OFFSET as u8,
    );
    assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, end_label);
}
