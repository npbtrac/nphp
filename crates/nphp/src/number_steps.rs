//! The steps that loops of numbers are made of, in a loop of their
//! own: it has so few of them that all it needs stays in the processor's
//! registers, which the interpreter's loop has not enough of for every
//! step there is. The steps are its own too ([`NumberStep`]): half the
//! size of a [`RunInstruction`], with every choice that is known before
//! they run already made.

use super::direct_calls::{MOST_OPERANDS, NumberPlace, NumberRoutine, PackedOperand};
use super::step_slots::{LoopSlots, StepSlot};
use super::{
    ArithmeticOperator, CharacterKey, CodeInstruction, CompareTest, ComparedValue, ComparedWalk,
    ComparisonOperator, KnownKey, MAX_CHAIN_SLOTS, NO_RESULT_SLOT, NearbyValue, OffsetReadKind,
    PartOperand, PathAction, PointerUse, QuickKey, RandomSource, RunInstruction, ScriptValue,
    SmallStep, StepDirection, StoredOperand, ValueOperand, add_list_turns, add_path_number,
    add_slot_numbers, add_to_slot, append_known_part, append_number, append_number_turns,
    call_number_cells, call_number_operands, cast_to_list, change_keyed_number, change_path_at,
    change_path_quickly, compare_any_floats, compare_joined_parts, compare_joined_text,
    compare_present_cells, compare_text_values, compute_all_integers, compute_floats,
    convert_slot_value, copy_constant_into, count_slot_items, create_jump_mask, create_number_item,
    create_number_value, divide_into, find_copied_value, find_kind_bit, find_plain_key,
    find_slot_append, format_integer, give_written_item, is_jump_taken, is_whole_made_float,
    join_known_parts, join_number_into, read_character_into, read_character_of, read_digit_text,
    read_joined_item, read_known_item, read_nearby_keyed, read_nearby_known, read_nearby_value,
    read_path_at, read_path_quickly, read_slot_item, read_slot_slowly, read_whole_value,
    remove_held_text, remove_quick_number, run_item_quickly, store_keyed_number, take_remainder,
    unset_slot_value, use_slot_pointer, walk_added_run, walk_to_compared, walk_to_next,
    walk_whole_run, write_held_text, write_joined_item, write_joined_text, write_keyed_item,
    write_known_character, write_known_item, write_nearby_keyed, write_nearby_known,
};
#[cfg(not(nphp_runtime))]
use super::{INNER_PLACE_SHIFT, choose_text, pop_slot_item, push_slot_items, take_slot_array};
#[cfg(not(nphp_runtime))]
use super::{call_quick_target, compare_many_parts, find_array_number, release_call_operands};
#[cfg(not(nphp_runtime))]
use crate::array_functions::ArrayCall;
#[cfg(not(nphp_runtime))]
use crate::array_items::find_hash_seed;
use crate::php_messages::NoticeList;
use crate::random_source::measure_range;
use crate::scope_names::ScopeNames;
use crate::script_bytecode::WholeCast;
#[cfg(not(nphp_runtime))]
use crate::script_bytecode::{ClosureStep, STRICT_CALL_BIT};
#[cfg(not(nphp_runtime))]
use crate::script_value::TinyText;
use crate::value_rules::float_power::convert_whole;
use crate::value_rules::{
    CastKind, IS_FINITE_FUNCTION, IS_INFINITE_FUNCTION, IS_NAN_FUNCTION, MERSENNE_RAND_FUNCTION,
    NumberValue, ValueView, cast_value, is_integer_range, is_text_function, read_first_digits,
};
#[cfg(not(nphp_runtime))]
use crate::value_rules::{
    PICK_KEYS_FUNCTION, POP_VALUE_FUNCTION, PUSH_VALUES_FUNCTION, TAKE_INNER_FUNCTION,
};
use crate::value_types::TypeSet;
use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::OnceCell;

/// What a [`NumberStep::TestFloat`] asks about a number.
#[derive(Debug, Clone, Copy, PartialEq)]
enum FloatTest {
    NanValue,
    InfiniteSize,
    FiniteNumber,
}

/// A step of [`run_number_steps`], at the index of the [`RunInstruction`]
/// it stands for, less [`NumberProgram::first_index`]; the indexes it
/// holds are less that too. A step that joins several does what they do
/// and goes on after them, or, when it can't, leaves the loop with nothing
/// done. 24 bytes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum NumberStep {
    /// Any step that is not one of these: the interpreter's loop runs it.
    LeaveLoop,
    /// A jump out of the loop goes here, past the block's own steps
    /// ([`link_steps`]): the loop leaves at the step of that index.
    LeaveAt {
        left_index: u32,
    },
    /// [`RunInstruction::WalkShared`]: the next turn of a `foreach` by
    /// reference, or out of the loop for what is not quick.
    #[cfg(not(nphp_runtime))]
    WalkShared {
        list_slot: StepSlot,
        walked_slot: StepSlot,
        value_slot: StepSlot,
        body_index: u32,
    },
    /// [`RunInstruction::TurnPlainWalk`]: the next turn, or out of the
    /// loop, at the step that does nothing but end them: the last
    /// element has its number.
    #[cfg(not(nphp_runtime))]
    TurnPlainWalk {
        list_slot: StepSlot,
        walked_slot: StepSlot,
        plain_slot: StepSlot,
        body_index: u32,
    },
    /// [`RunInstruction::ChangeShared`], or out of the loop.
    #[cfg(not(nphp_runtime))]
    ChangeShared {
        arithmetic_operator: ArithmeticOperator,
        shared_slot: StepSlot,
        right_slot: StepSlot,
        given_slot: StepSlot,
        after_index: u32,
        right_number: i64,
    },
    /// `target = $shared`, a whole number, or out of the loop.
    #[cfg(not(nphp_runtime))]
    ReadShared {
        target_slot: StepSlot,
        shared_slot: StepSlot,
    },
    /// On when the slot holds a closure of the program's function
    /// `function_index` ([`CodeInstruction::JumpUnlessClosure`]), else to
    /// `other_index`.
    #[cfg(not(nphp_runtime))]
    LookClosure {
        checked_slot: StepSlot,
        is_named: bool,
        function_index: u32,
        other_index: u32,
    },
    /// [`NumberStep::LookClosure`], then the [`NumberStep::CopyTaken`]
    /// after it from the same closure, of a whole number.
    #[cfg(not(nphp_runtime))]
    LookThenCopy {
        checked_slot: StepSlot,
        is_named: bool,
        target_slot: StepSlot,
        value_index: u16,
        function_index: u32,
        other_index: u32,
    },
    /// What the closure in `closure_slot` has for a variable of its
    /// function, in the target ([`ClosureStep::CopyTaken`]).
    #[cfg(not(nphp_runtime))]
    CopyTaken {
        target_slot: StepSlot,
        closure_slot: StepSlot,
        value_index: u16,
    },
    /// [`ClosureStep::NameFunction`].
    #[cfg(not(nphp_runtime))]
    NameFunction {
        target_slot: StepSlot,
        function_index: u32,
    },
    /// [`ClosureStep::CreateClosure`] of the script's own function.
    #[cfg(not(nphp_runtime))]
    CreateClosure {
        target_slot: StepSlot,
        first_slot: StepSlot,
        value_count: u16,
        function_index: u32,
    },
    /// [`NumberStep::CopyTaken`] of two values, one after the other.
    #[cfg(not(nphp_runtime))]
    CopyTwoTaken {
        closure_slot: StepSlot,
        target_slots: [StepSlot; 2],
        value_indexes: [u16; 2],
    },
    /// [`NumberStep::UnsetSlot`] of several slots, as many as aren't
    /// [`NO_READ_SLOT`], then on at `next_index`. A bit of `kept_rooms` is
    /// whether the slot at that place keeps its room.
    #[cfg(not(nphp_runtime))]
    UnsetSlots {
        kept_rooms: u8,
        variable_slots: [StepSlot; MOST_UNSET_SLOTS],
        next_index: u32,
    },
    /// `target = $source`, which has no value after it
    /// ([`CodeInstruction::MoveValue`]).
    #[cfg(not(nphp_runtime))]
    MoveSlot {
        target_slot: StepSlot,
        source_slot: StepSlot,
    },
    /// [`ClosureStep::CopyIfSet`].
    #[cfg(not(nphp_runtime))]
    CopyIfSet {
        target_slot: StepSlot,
        source_slot: StepSlot,
    },
    /// `$shared = source`, both whole numbers, or out of the loop.
    #[cfg(not(nphp_runtime))]
    WriteShared {
        shared_slot: StepSlot,
        source_slot: StepSlot,
    },
    /// A [`WholeCastPlace`]: the slot's whole number into the target, and
    /// on past the cast after it; out of the loop for a slot that holds
    /// anything else, where the interpreter's loop makes the string as it
    /// is written. Only the wide loop's.
    CopyWholePast {
        target_slot: StepSlot,
        source_slot: StepSlot,
    },
    /// A step of strings, constants or several comparisons, run by a
    /// function outside the loop ([`run_aside_step`]).
    RunAside,
    /// A step that needs the interpreter for a moment
    /// ([`super::run_host_step`]).
    #[cfg(not(nphp_runtime))]
    RunHost,
    /// [`RunInstruction::CallNumber`] and
    /// [`RunInstruction::CallNumberSlots`], run by a function outside the
    /// loop ([`call_aside`]), then on after the steps they join.
    CallNumber {
        next_index: u32,
    },
    /// The same with the function's own routine ([`NumberRoutine`]), and
    /// with the copies of the call's values before it.
    CallDirect {
        number_routine: NumberRoutine,
        call_place: NumberPlace,
        next_index: u32,
    },
    /// A [`NumberStep::CallDirect`], then `$sum += <what it gave>`. The
    /// addition stays after it, for values that are not two floats or two
    /// whole numbers.
    CallThenAdd {
        number_routine: NumberRoutine,
        call_place: NumberPlace,
        next_index: u32,
        sum_slot: StepSlot,
    },
    /// A [`NumberStep::CallDirect`], then the [`NumberStep::TestFloat`] at
    /// `next_index`, on what it gave.
    CallThenTest {
        number_routine: NumberRoutine,
        call_place: NumberPlace,
        next_index: u32,
    },
    /// A [`NumberStep::CallDirect`], then the [`NumberStep::JumpPresent`]
    /// after it on what it gave (`<call> ?? <other>`): on at `next_index`
    /// with a value, and at the jump with none.
    #[cfg(not(nphp_runtime))]
    CallThenJump {
        number_routine: NumberRoutine,
        call_place: NumberPlace,
        next_index: u32,
    },
    /// The same, or a [`NumberStep::CallDirect`] alone, then the
    /// [`NumberStep::CastThenAdd`] at `next_index` of what it gave. On at
    /// the step after the call for a value that isn't counted here.
    #[cfg(not(nphp_runtime))]
    CallThenCount {
        number_routine: NumberRoutine,
        call_place: NumberPlace,
        next_index: u32,
    },
    /// A [`NumberStep::CompareNumberInto`], then the
    /// [`NumberStep::CastThenAdd`] after it of what it gave.
    #[cfg(not(nphp_runtime))]
    CompareNumberThenCount {
        true_mask: u8,
        target_slot: StepSlot,
        left_slot: StepSlot,
        right_number: i64,
    },
    /// A [`NumberStep::ModuloNumber`], then the
    /// [`NumberStep::CompareNumberThenCount`] after it of what it gave.
    #[cfg(not(nphp_runtime))]
    ModuloThenCount {
        target_slot: StepSlot,
        left_slot: StepSlot,
        divisor_number: u32,
        divisor_magic: u64,
    },
    /// The same of a [`NumberStep::CompareInto`].
    #[cfg(not(nphp_runtime))]
    CompareThenCount {
        true_mask: u8,
        target_slot: StepSlot,
        left_slot: StepSlot,
        right_slot: StepSlot,
    },
    /// Two [`NumberStep::AddNumber`], the second one's to what the first
    /// one gave.
    #[cfg(not(nphp_runtime))]
    AddNumberTwice {
        first_target: StepSlot,
        left_slot: StepSlot,
        second_target: StepSlot,
        first_number: i32,
        second_number: i32,
    },
    /// The same after a [`NumberStep::MultiplyNumber`].
    #[cfg(not(nphp_runtime))]
    MultiplyThenAddNumber {
        first_target: StepSlot,
        left_slot: StepSlot,
        second_target: StepSlot,
        first_number: i32,
        second_number: i32,
    },
    /// `target = '<text>' . $number`, the text a short one, which is here
    /// ([`TinyText::pack_text`]): with a whole number of up to four digits,
    /// the string always has the smallest block there is.
    #[cfg(not(nphp_runtime))]
    JoinTextNumber {
        target_slot: StepSlot,
        number_slot: StepSlot,
        packed_text: u64,
    },
    /// [`NumberStep::JoinTextNumber`] and the `===` or `!==` after it, for
    /// which alone the string would be made: `target` is `is_identical`
    /// when `$compared` is that string.
    #[cfg(not(nphp_runtime))]
    CompareTextNumber {
        is_identical: bool,
        target_slot: StepSlot,
        compared_slot: StepSlot,
        number_slot: StepSlot,
        packed_text: u64,
    },
    /// A string of more parts than a step holds ([`join_many_parts`]).
    #[cfg(not(nphp_runtime))]
    JoinManyParts,
    /// A temporary value that is to be a part of a string: itself, when it
    /// is a string or a whole number.
    #[cfg(not(nphp_runtime))]
    CheckPart {
        part_slot: StepSlot,
    },
    /// `target = '<text>'[$key]`, or an element of an array written in the
    /// script.
    #[cfg(not(nphp_runtime))]
    ReadConstantByte {
        target_slot: StepSlot,
        key_slot: StepSlot,
        constant_index: u32,
    },
    /// `target = (int) $source; $sum += target;`
    #[cfg(not(nphp_runtime))]
    CastThenAdd {
        target_slot: StepSlot,
        source_slot: StepSlot,
        sum_slot: StepSlot,
    },
    /// Two [`NumberStep::MultiplyNumber`] by small numbers, and on after
    /// them.
    MultiplyTwice {
        first_target: StepSlot,
        first_left: StepSlot,
        second_target: StepSlot,
        second_left: StepSlot,
        first_number: i32,
        second_number: i32,
    },
    /// `is_nan($source)` and those like it, then a jump by what it gave,
    /// which `$target` gets too.
    TestFloat {
        float_test: FloatTest,
        source_slot: StepSlot,
        target_slot: StepSlot,
        true_index: u32,
        false_index: u32,
    },
    /// Then on at `next_index`: past the steps of a call of `mt_rand`.
    /// A step that makes, reads or writes an array ([`run_item_quickly`]).
    RunItem,
    /// An array written in the script with values worked out, for a
    /// variable to keep: the steps from the copy of the array to the one
    /// that moves it, in one ([`refill_slot_array`]). The
    /// [`NumberStep::FillPlace`]s that follow are its `fill_count` values.
    RefillArray {
        kept_slot: StepSlot,
        fill_count: u16,
        constant_index: u32,
        /// The places the values go to, a bit each.
        filled_places: u64,
    },
    /// A value of [`NumberStep::RefillArray`], in its place; run alone,
    /// it is a [`NumberStep::RunItem`].
    FillPlace {
        is_moved: bool,
        place_index: u16,
        source_slot: StepSlot,
    },
    /// `$kept = [<key> => <value>, …]`, a small table with keys that are
    /// worked out: its steps from the first to the one that moves it, in
    /// one ([`refill_slot_table`]). The [`NumberStep::AddPlace`]s that
    /// follow are its `add_count` elements.
    #[cfg(not(nphp_runtime))]
    RefillTable {
        kept_slot: StepSlot,
        add_count: u16,
    },
    /// An element of [`NumberStep::RefillTable`]; run alone, it is a
    /// [`NumberStep::RunItem`].
    #[cfg(not(nphp_runtime))]
    AddPlace {
        is_moved: bool,
        key_operand: PackedOperand,
        source_operand: PackedOperand,
    },
    /// [`RunInstruction::WalkNext`]: the next turn of a `foreach` over the
    /// array in `list_slot`, which has the place to look at next in the
    /// slot after it. The element's value and its key go to their slots
    /// (`key_slot` is [`NO_READ_SLOT`] with no key), and the turn starts
    /// at `body_index`; with no element left, the loop goes on past this
    /// step.
    WalkNext {
        list_slot: StepSlot,
        value_slot: StepSlot,
        key_slot: StepSlot,
        body_index: u32,
    },
    /// Two steps in one ([`join_number_steps`]): `$target_slot +=
    /// $added_slot`, the last step of a `foreach`'s turn, then its
    /// [`NumberStep::WalkNext`].
    AddThenWalk {
        target_slot: StepSlot,
        added_slot: StepSlot,
        list_slot: StepSlot,
        value_slot: StepSlot,
        key_slot: StepSlot,
        body_index: u32,
    },
    /// Two steps in one ([`join_number_steps`]): [`NumberStep::WalkNext`],
    /// then the first step of the turn, `if ($key === '<string>')`, a
    /// [`NumberStep::JumpEqualConstant`] of the key.
    /// With `ends_walk`, the step after it is the loop's
    /// [`NumberStep::UnsetSlot`] of `list_slot`, which the walk does when
    /// no element is left. With a `total_slot` that is not
    /// [`NO_READ_SLOT`], a turn with another key only adds its value there
    /// ([`find_added_total`]), and such turns run here one after the other.
    WalkThenJumpEqual {
        ends_walk: bool,
        total_slot: StepSlot,
        list_slot: StepSlot,
        value_slot: StepSlot,
        key_slot: StepSlot,
        compared_key: ComparedKey,
        equal_index: u32,
        other_index: u32,
    },
    /// Three steps in one: [`NumberStep::AddThenWalk`], then
    /// [`NumberStep::WalkThenJumpEqual`]'s comparison.
    AddWalkJumpEqual {
        ends_walk: bool,
        target_slot: StepSlot,
        added_slot: StepSlot,
        list_slot: StepSlot,
        value_slot: StepSlot,
        key_slot: StepSlot,
        compared_key: ComparedKey,
        equal_index: u32,
        other_index: u32,
    },
    /// [`NumberStep::WalkNext`] of a `foreach` with a short turn
    /// ([`find_walk_turns`]): `$total_slot +=` the value or the key, with
    /// `$count_slot += <count_step>` before it, or with `if ($value <
    /// $limit_slot) { break; }` before it, or alone. The turns run here,
    /// one after the other, for as long as each element is a whole number
    /// of a list; the others run as the steps of the turn do.
    WalkTurns {
        list_slot: StepSlot,
        value_slot: StepSlot,
        /// [`NO_READ_SLOT`] with no key.
        key_slot: StepSlot,
        /// [`NO_READ_SLOT`] with nothing counted.
        count_slot: StepSlot,
        total_slot: StepSlot,
        /// [`NO_READ_SLOT`] with no `break`.
        limit_slot: StepSlot,
        count_step: i8,
        adds_key: bool,
        body_index: u32,
    },
    /// [`RunInstruction::ReadKnownItem`].
    ReadKnownItem {
        read_kind: OffsetReadKind,
        target_slot: StepSlot,
        container_slot: StepSlot,
        known_key: KnownKey,
    },
    /// [`RunInstruction::WriteKnownItem`].
    WriteKnownItem {
        is_moved: bool,
        /// How the step after reads this very element, into
        /// `read_target` ([`NO_READ_SLOT`] where it does not): the read is
        /// given what was written, and passed ([`join_written_read`]).
        read_kind: OffsetReadKind,
        container_slot: StepSlot,
        read_target: StepSlot,
        known_key: KnownKey,
        stored_operand: StoredOperand,
    },
    /// `target = $container[<key>][<key>]...` ([`CodeInstruction::ReadPath`]
    /// of a variable): its keys are the steps after it.
    ReadPathItem {
        read_kind: OffsetReadKind,
        key_count: u8,
        target_slot: StepSlot,
        container_slot: StepSlot,
        /// The step that adds to this very element when the read finds
        /// it (`$items[$key]['total'] ??= 0;` then `$items[$key]['total']
        /// += $number;`), or 0 for none: the two walk the path once
        /// ([`join_read_change`]).
        change_index: u32,
    },
    /// `$container[<key>][<key>]... = <stored>` and the other changes
    /// there ([`CodeInstruction::ChangePath`] with no use for its result).
    ChangePathItem {
        is_moved: bool,
        key_count: u8,
        /// As [`NumberStep::WriteKnownItem`]'s, for the path read after
        /// this one's keys.
        read_kind: OffsetReadKind,
        container_slot: StepSlot,
        read_target: StepSlot,
        path_action: PathAction,
        stored_operand: StoredOperand,
    },
    /// `$container[$key] = <stored>`, of an array
    /// ([`RunInstruction::WriteCharacter`] with a variable as its key).
    WriteSlotItem {
        is_moved: bool,
        /// As [`NumberStep::WriteKnownItem`]'s.
        read_kind: OffsetReadKind,
        container_slot: StepSlot,
        key_slot: StepSlot,
        read_target: StepSlot,
        stored_operand: StoredOperand,
    },
    /// `$container[<whole number>] = <stored>`, of an array.
    WriteNumberItem {
        is_moved: bool,
        /// As [`NumberStep::WriteKnownItem`]'s.
        read_kind: OffsetReadKind,
        container_slot: StepSlot,
        read_target: StepSlot,
        key_number: i32,
        stored_operand: StoredOperand,
    },
    /// `target = $container[$key]`, of an array or a string.
    ReadSlotItem {
        read_kind: OffsetReadKind,
        target_slot: StepSlot,
        container_slot: StepSlot,
        key_slot: StepSlot,
    },
    /// `$container[] = $source`: past its key.
    AppendSlot {
        is_moved: bool,
        container_slot: StepSlot,
        stored_operand: StoredOperand,
    },
    /// Two steps in one ([`join_number_steps`]): `$left + $right`, a
    /// temporary value, then `$container[] =` it.
    AddThenAppend {
        container_slot: StepSlot,
        target_slot: StepSlot,
        left_slot: StepSlot,
        right_slot: StepSlot,
    },
    /// `$first_target = $container[$key]`, then `$second_target =
    /// $second_left + $first_target`.
    ReadThenAdd {
        container_slot: StepSlot,
        key_slot: StepSlot,
        first_target: StepSlot,
        second_target: StepSlot,
        second_left: StepSlot,
    },
    /// [`NumberStep::ReadThenAdd`] as all of a loop's turn: `$total_slot +=
    /// $container[$key]`, and two steps further the step that adds one to
    /// the key and comes back here while it is below a limit. The turns
    /// run here, one after the other, for as long as each element is a
    /// whole number of a list.
    ReadAddTurns {
        container_slot: StepSlot,
        key_slot: StepSlot,
        first_target: StepSlot,
        total_slot: StepSlot,
    },
    /// [`NumberStep::AddThenAppend`] as all of a loop's turn: `$container[]
    /// = $other + $key`, and three steps further the step that adds one to
    /// the key and comes back here while it is below a limit. The turns
    /// run here for as long as the list has room.
    AddAppendTurns {
        container_slot: StepSlot,
        target_slot: StepSlot,
        key_slot: StepSlot,
        other_slot: StepSlot,
    },
    /// `$first_target = $container['<key>']`, then `$second_target =
    /// $second_left + $first_target`.
    ReadKnownThenAdd {
        read_kind: OffsetReadKind,
        container_slot: StepSlot,
        first_target: StepSlot,
        second_target: StepSlot,
        second_left: StepSlot,
        known_key: KnownKey,
    },
    /// `$first_target = $container[<offset>]`, then `$second_target =
    /// $second_left + $first_target`.
    ReadKeyedThenAdd {
        container_slot: StepSlot,
        first_target: StepSlot,
        second_target: StepSlot,
        second_left: StepSlot,
        offset_value: i32,
    },
    /// [`RunInstruction::CountSlot`].
    CountSlot {
        target_slot: StepSlot,
        source_slot: StepSlot,
    },
    /// Two steps in one: [`NumberStep::CountSlot`] into `first_target`,
    /// then `$second_target = $second_left + $first_target`.
    CountThenAdd {
        first_target: StepSlot,
        source_slot: StepSlot,
        second_target: StepSlot,
        second_left: StepSlot,
    },
    /// Two steps in one: a list written in the script into
    /// `$container`, then `$container[] = $source` of a whole number
    /// ([`refill_then_append`]).
    RefillAppend {
        container_slot: StepSlot,
        source_slot: StepSlot,
        constant_index: u32,
    },
    /// A default value kept from an earlier call
    /// ([`RunInstruction::FillKeptSlot`]), then on at `kept_index`; at
    /// `missing_index` where it is still to be worked out. Both are
    /// further on.
    TakeDefault {
        target_slot: StepSlot,
        cache_index: u32,
        kept_index: u32,
        missing_index: u32,
    },
    /// [`CodeInstruction::StartWalk`] of a variable's array, which the
    /// variable keeps: the array into `list_slot`, place 0 after it, then
    /// on at `next_index`, where the first turn is walked to. With a
    /// `whole_index` that is not 0, the loop is nothing but the
    /// [`NumberStep::WalkThenJumpEqual`] at `next_index` and the
    /// [`NumberStep::AddWalkJumpEqual`] at `whole_index`
    /// ([`find_whole_walk`]) up to the compared key, and runs that far
    /// here at once where it can ([`walk_whole_run`]).
    StartWalk {
        list_slot: StepSlot,
        source_slot: StepSlot,
        next_index: u32,
        whole_index: u32,
    },
    /// [`CodeInstruction::UsePointer`] of a variable, which keeps its
    /// array: `$target = next($source)` and the others.
    UsePointer {
        pointer_use: PointerUse,
        target_slot: StepSlot,
        source_slot: StepSlot,
    },
    /// `$target = $left === '<string>'`.
    IdenticalConstant {
        target_slot: StepSlot,
        left_slot: StepSlot,
        constant_index: u32,
    },
    /// Two steps in one ([`join_number_steps`]):
    /// [`NumberStep::IdenticalConstant`] into `truth_slot`, then
    /// `$total_slot += $truth_slot`, and on at `next_index`.
    AddIdentical {
        total_slot: StepSlot,
        truth_slot: StepSlot,
        left_slot: StepSlot,
        constant_index: u32,
        next_index: u32,
    },
    /// `target = count(<value>)` of a value made for it alone, which the
    /// step lets go of.
    CountMoved {
        target_slot: StepSlot,
        source_slot: StepSlot,
    },
    /// [`NumberStep::TakeCached`] into `source_slot`, then
    /// [`NumberStep::CountMoved`] of it: the constant is counted where it
    /// is kept, and the slot between them is left alone.
    CountCached {
        target_slot: StepSlot,
        source_slot: StepSlot,
        cache_index: u32,
    },
    /// `target = array_push($container, ...)` with the values in slots of
    /// their own from `argument_slot` on; [`NO_READ_SLOT`] when nothing
    /// looks at the count.
    #[cfg(not(nphp_runtime))]
    PushSlots {
        argument_count: u8,
        target_slot: StepSlot,
        container_slot: StepSlot,
        argument_slot: StepSlot,
    },
    /// `target = array_pop($container)`.
    #[cfg(not(nphp_runtime))]
    PopSlot {
        target_slot: StepSlot,
        container_slot: StepSlot,
    },
    /// The array at a place of the one a variable holds, in a slot of its
    /// own ([`TAKE_INNER_FUNCTION`]).
    #[cfg(not(nphp_runtime))]
    TakeInner {
        place_index: u8,
        target_slot: StepSlot,
        kept_slot: StepSlot,
    },
    /// `target = (array) $source`.
    CastToList {
        target_slot: StepSlot,
        source_slot: StepSlot,
    },
    /// A key of the path of the [`NumberStep::ReadPathItem`] or
    /// [`NumberStep::ChangePathItem`] before it, which reads it: never
    /// run.
    PathKey {
        quick_key: QuickKey,
    },
    RandomFrom {
        target_slot: StepSlot,
        next_index: u32,
        low_value: i64,
        range_size: u64,
    },
    /// Two steps in one ([`join_number_steps`]): a `rand()` into a
    /// temporary value, then `$container[] =` it. Where the step three
    /// further adds one to the loop's key and comes back here while it is
    /// below a number, the loop's turns run here for as long as the list
    /// has room.
    RandomThenAppend {
        container_slot: StepSlot,
        target_slot: StepSlot,
        low_value: i64,
        range_size: u64,
    },
    /// A `rand()` into `random_slot`, then `target = $left + $random`.
    RandomAdd {
        target_slot: StepSlot,
        left_slot: StepSlot,
        random_slot: StepSlot,
        low_value: i64,
        range_size: u64,
    },
    AddSlots {
        target_slot: StepSlot,
        left_slot: StepSlot,
        right_slot: StepSlot,
    },
    SubtractSlots {
        target_slot: StepSlot,
        left_slot: StepSlot,
        right_slot: StepSlot,
    },
    MultiplySlots {
        target_slot: StepSlot,
        left_slot: StepSlot,
        right_slot: StepSlot,
    },
    DivideSlots {
        target_slot: StepSlot,
        left_slot: StepSlot,
        right_slot: StepSlot,
    },
    ModuloSlots {
        target_slot: StepSlot,
        left_slot: StepSlot,
        right_slot: StepSlot,
    },
    /// Any other operator (`**`, `&`, `<<`), of two whole numbers.
    ComputeSlots {
        arithmetic_operator: ArithmeticOperator,
        target_slot: StepSlot,
        left_slot: StepSlot,
        right_slot: StepSlot,
    },
    /// Any other operator, with a number written in the script.
    ComputeNumber {
        arithmetic_operator: ArithmeticOperator,
        target_slot: StepSlot,
        left_slot: StepSlot,
        right_number: i64,
    },
    /// `target = $left + <whole number>`; a `-` adds the opposite number.
    AddNumber {
        target_slot: StepSlot,
        left_slot: StepSlot,
        right_number: i64,
    },
    MultiplyNumber {
        target_slot: StepSlot,
        left_slot: StepSlot,
        right_number: i64,
    },
    /// `target = $left / <whole number>`, or `%`, of any number.
    DivideAny {
        target_slot: StepSlot,
        left_slot: StepSlot,
        is_modulo: bool,
        right_number: i64,
    },
    /// [`RunInstruction::DivideNumber`].
    DivideNumber {
        target_slot: StepSlot,
        left_slot: StepSlot,
        divisor_number: u32,
        divisor_magic: u64,
    },
    /// [`RunInstruction::ModuloNumber`].
    ModuloNumber {
        target_slot: StepSlot,
        left_slot: StepSlot,
        divisor_number: u32,
        divisor_magic: u64,
    },
    /// `target = $first + $second...`: the steps it joins are passed.
    AddChain {
        target_slot: StepSlot,
        slot_count: u8,
        slot_items: [StepSlot; MAX_CHAIN_SLOTS],
    },
    /// `target = $left + <whole number> + <whole number>`.
    AddTwiceTo {
        target_slot: StepSlot,
        left_slot: StepSlot,
        first_number: i64,
        second_number: i64,
    },
    /// A whole number added to each of two slots, then on at `next_index`.
    AddTwice {
        first_slot: StepSlot,
        second_slot: StepSlot,
        first_number: i32,
        second_number: i32,
        next_index: u32,
    },
    /// `$name++`, `$name--`.
    StepSlot {
        variable_slot: StepSlot,
        added_number: i32,
    },
    /// `target = $left <operator> $right`, a comparison.
    CompareInto {
        true_mask: u8,
        target_slot: StepSlot,
        left_slot: StepSlot,
        right_slot: StepSlot,
    },
    /// [`RunInstruction::CompareNumberInto`].
    CompareNumberInto {
        true_mask: u8,
        target_slot: StepSlot,
        left_slot: StepSlot,
        right_number: i64,
    },
    CopyNumber {
        target_slot: StepSlot,
        next_index: u32,
        copied_number: i64,
    },
    CopySlot {
        target_slot: StepSlot,
        source_slot: StepSlot,
        next_index: u32,
    },
    /// [`RunInstruction::CopyConstant`] and
    /// [`RunInstruction::CopyConstantTo`]: at once for `true`, `false` and
    /// `null`, and when the variable has that very string already, as in
    /// every turn but the first.
    KeepConstant {
        target_slot: StepSlot,
        constant_index: u32,
        next_index: u32,
    },
    /// `target = <whole number> <operator> $right`, for an operator whose
    /// sides can't change places.
    ComputeTurned {
        arithmetic_operator: ArithmeticOperator,
        target_slot: StepSlot,
        right_slot: StepSlot,
        left_number: i64,
    },
    /// `target = $left <=> $right`.
    OrderSlots {
        target_slot: StepSlot,
        left_slot: StepSlot,
        right_slot: StepSlot,
    },
    /// `target = (<type>) $source`.
    CastSlot {
        cast_kind: CastKind,
        target_slot: StepSlot,
        source_slot: StepSlot,
    },
    /// `target = (int) $source`: at once for a number.
    CastToWhole {
        target_slot: StepSlot,
        source_slot: StepSlot,
    },
    /// `target = (float) $source`: at once for a number.
    CastToFloat {
        target_slot: StepSlot,
        source_slot: StepSlot,
    },
    /// `target = (bool) $source`: at once for a whole number, `true` and
    /// `false`.
    CastToTruth {
        target_slot: StepSlot,
        source_slot: StepSlot,
    },
    /// `target = is_int($source)` and the other tests of a type
    /// ([`list_accepted_types`]).
    TestType {
        cast_kind: CastKind,
        accepted_types: u16,
        target_slot: StepSlot,
        source_slot: StepSlot,
    },
    /// The number of a value's type, then its name in a list written in the
    /// program: `gettype($source)`. On after both.
    #[cfg(not(nphp_runtime))]
    NameType {
        target_slot: StepSlot,
        source_slot: StepSlot,
        constant_index: u32,
    },
    /// [`NumberStep::TestType`] and the jump on what it gives, which is the
    /// next step: to `true_index` or `false_index`.
    JumpType {
        cast_kind: CastKind,
        accepted_types: u16,
        target_slot: StepSlot,
        source_slot: StepSlot,
        true_index: u32,
        false_index: u32,
        /// How many steps further on to go for a value of each type, by the
        /// type's number, past other tests of the same value; 0 where the
        /// test must be made ([`join_type_tests`]).
        type_offsets: [u8; TOLD_TYPE_COUNT],
    },
    /// A [`NumberStep::JumpType`] to one of two
    /// [`NumberStep::CopyNumberThenAdd`] that differ in their number alone
    /// (`$total += is_int($value) ? 1 : 0`), with no branch on the type.
    #[cfg(not(nphp_runtime))]
    ChooseTypeThenAdd {
        cast_kind: CastKind,
        true_number: i8,
        false_number: i8,
        accepted_types: u16,
        source_slot: StepSlot,
        first_target: StepSlot,
        second_target: StepSlot,
        second_left: StepSlot,
        add_index: u32,
    },
    /// `unset($name)`.
    UnsetSlot {
        keeps_room: bool,
        variable_slot: StepSlot,
    },
    /// To `present_index` when `$checked` has a value that is not `null`,
    /// else to `missing_index`; both are further on.
    JumpPresent {
        checked_slot: StepSlot,
        present_index: u32,
        missing_index: u32,
    },
    /// To `true_index` when `$condition` counts as true, else to
    /// `false_index`; both are further on.
    JumpTrue {
        condition_slot: StepSlot,
        true_index: u32,
        false_index: u32,
    },
    /// [`NumberStep::JumpTrue`] over the one step that is the next,
    /// `$variable++` or `$variable--` (`if ($condition) { $variable++;
    /// }`): the variable takes the step or not, with no jump for the
    /// processor to guess, then on at `false_index`. As the jump alone
    /// for a variable that holds no whole number.
    StepIfTrue {
        condition_slot: StepSlot,
        variable_slot: StepSlot,
        added_number: i32,
        true_index: u32,
        false_index: u32,
    },
    /// `$condition ?: ...`: a number other than 0 is copied, then on at
    /// `true_index`, else at `false_index`; both are further on.
    CopyIfTrue {
        condition_slot: StepSlot,
        target_slot: StepSlot,
        true_index: u32,
        false_index: u32,
    },
    /// `target = <all parts>`, up to four. It stands for `step_count`
    /// steps: more than one for a string written in the script that the
    /// steps after it add to (`$text = 'a'; $text .= $b;`).
    JoinParts {
        part_count: u8,
        step_count: u8,
        target_slot: StepSlot,
        part_items: [PartOperand; JOINED_STEP_PARTS],
    },
    /// [`NumberStep::JoinParts`] of one side of the `===` or `!==` that
    /// is the next step, a temporary value nothing else reads (`$label
    /// === 'label ' . $number`): both steps at once, with no string
    /// made, when the string is short and the other side is one. The next
    /// step may be a jump too (`if (trim($name) === "item $number")`).
    JoinComparedParts {
        part_count: u8,
        target_slot: StepSlot,
        part_items: [PartOperand; JOINED_STEP_PARTS],
    },
    /// [`NumberStep::JoinParts`] of the key of the read that is the next
    /// step, a temporary value nothing else reads (`$items['key' .
    /// $number]`): both steps at once, with no string made, when the key
    /// is short.
    JoinKeyParts {
        part_count: u8,
        target_slot: StepSlot,
        part_items: [PartOperand; JOINED_STEP_PARTS],
    },
    /// `$target .= <part>`.
    AppendPart {
        target_slot: StepSlot,
        part_operand: PartOperand,
    },
    /// A string written in the script into a variable that the next step
    /// adds to: a copy of its own, which grows where it is.
    TakeConstant {
        target_slot: StepSlot,
        constant_index: u32,
    },
    /// `target = NAME`, a constant read before.
    TakeCached {
        target_slot: StepSlot,
        cache_index: u32,
    },
    /// `target = $container[<offset>]`.
    ReadCharacter {
        target_slot: StepSlot,
        container_slot: StepSlot,
        offset_value: i32,
    },
    /// To `equal_index` when `$container[<offset>]` is the byte, else to
    /// `other_index`; both are further on.
    JumpEqualCharacter {
        text_byte: u8,
        container_slot: StepSlot,
        offset_value: i32,
        equal_index: u32,
        other_index: u32,
    },
    /// [`RunInstruction::JumpCompareText`].
    CompareText,
    /// `target = !$source`.
    NotSlot {
        target_slot: StepSlot,
        source_slot: StepSlot,
    },
    /// [`RunInstruction::CheckSlotInto`].
    CheckSlot {
        becomes_float: bool,
        is_loose: bool,
        kind_mask: u8,
        target_slot: StepSlot,
        source_slot: StepSlot,
    },
    /// This and those below are two steps in one ([`join_number_steps`]):
    /// the first gives `$first_target`, then `$second_target =
    /// $second_left + $first_target`. The second stays after the first,
    /// and runs on its own when a value is not a whole number. Here the
    /// first is `$left + $right`.
    AddThenAdd {
        first_target: StepSlot,
        left_slot: StepSlot,
        right_slot: StepSlot,
        second_target: StepSlot,
        second_left: StepSlot,
    },
    MultiplyThenAdd {
        first_target: StepSlot,
        left_slot: StepSlot,
        right_slot: StepSlot,
        second_target: StepSlot,
        second_left: StepSlot,
    },
    /// The first is `$left <operator> $right`.
    ComputeThenAdd {
        arithmetic_operator: ArithmeticOperator,
        first_target: StepSlot,
        left_slot: StepSlot,
        right_slot: StepSlot,
        second_target: StepSlot,
        second_left: StepSlot,
    },
    AddNumberThenAdd {
        first_target: StepSlot,
        left_slot: StepSlot,
        second_target: StepSlot,
        second_left: StepSlot,
        right_number: i64,
    },
    MultiplyNumberThenAdd {
        first_target: StepSlot,
        left_slot: StepSlot,
        second_target: StepSlot,
        second_left: StepSlot,
        right_number: i64,
    },
    ComputeNumberThenAdd {
        arithmetic_operator: ArithmeticOperator,
        first_target: StepSlot,
        left_slot: StepSlot,
        second_target: StepSlot,
        second_left: StepSlot,
        right_number: i64,
    },
    /// The three above, with a check between the two steps that what the
    /// first gives is a whole number ([`NumberStep::CheckSlot`] in place):
    /// it is one, where this step does both. On its own, so that no other
    /// step reads how many steps it is.
    CheckedThenAdd {
        arithmetic_operator: ArithmeticOperator,
        first_target: StepSlot,
        left_slot: StepSlot,
        second_target: StepSlot,
        second_left: StepSlot,
        right_number: i64,
    },
    /// The first is a comparison with a number, which counts as 1 or 0.
    CompareThenAdd {
        true_mask: u8,
        first_target: StepSlot,
        left_slot: StepSlot,
        second_target: StepSlot,
        second_left: StepSlot,
        right_number: i64,
    },
    /// The same comparison, then `$second_target = $first_target +
    /// <number>`.
    CompareThenAddNumber {
        true_mask: u8,
        first_target: StepSlot,
        left_slot: StepSlot,
        second_target: StepSlot,
        added_number: i32,
        right_number: i64,
    },
    /// [`NumberStep::CopySlot`] of an array into `own_slot`, which the two
    /// steps after it change (`$own[$key] = $stored`) and move to
    /// `kept_slot`, as where a function that gives back its changed
    /// parameter is called: the changed copy is written over the array
    /// `kept_slot` holds ([`write_changed_copy`]), then on past the three
    /// steps; as the copy alone where it can't be.
    CopyChanged {
        own_slot: StepSlot,
        source_slot: StepSlot,
        kept_slot: StepSlot,
        /// [`NO_READ_SLOT`] for the whole number `key_number`.
        key_slot: StepSlot,
        stored_slot: StepSlot,
        key_number: i32,
    },
    /// The first is a copy, which goes on at the addition: at `add_index`.
    CopyThenAdd {
        first_target: StepSlot,
        source_slot: StepSlot,
        second_target: StepSlot,
        second_left: StepSlot,
        add_index: u32,
    },
    CopyNumberThenAdd {
        first_target: StepSlot,
        second_target: StepSlot,
        second_left: StepSlot,
        add_index: u32,
        copied_number: i64,
    },
    /// `$variable++`, then a [`NumberStep::RandomFrom`], and on after it.
    StepThenRandom {
        variable_slot: StepSlot,
        target_slot: StepSlot,
        low_value: i64,
        range_size: u64,
    },
    /// Two [`NumberStep::RandomFrom`] whose numbers are small, and on after
    /// them.
    RandomTwice {
        first_target: StepSlot,
        second_target: StepSlot,
        first_low: i32,
        second_low: i32,
        first_range: u32,
        second_range: u32,
    },
    /// `$total += $left < $right ? $below : $other`: a
    /// [`NumberStep::JumpBelowSlot`] and the [`NumberStep::CopyThenAdd`] of
    /// each side, which add to the same place. The number is chosen with
    /// no jump, as which one it is can't be guessed.
    ChooseThenAdd {
        left_slot: StepSlot,
        right_slot: StepSlot,
        below_source: StepSlot,
        other_source: StepSlot,
        first_target: StepSlot,
        second_target: StepSlot,
        second_left: StepSlot,
        add_index: u32,
    },
    /// [`NumberStep::AddNumber`] or [`NumberStep::StepSlot`], then a jump
    /// further on: the end of a branch.
    AddNumberThenGo {
        target_slot: StepSlot,
        left_slot: StepSlot,
        next_index: u32,
        right_number: i64,
    },
    /// Two comparisons of the same variable, one after the other: a
    /// `switch` or a `match`. The first number's index is before the
    /// second's.
    JumpEqualTwice {
        left_slot: StepSlot,
        first_number: i16,
        second_number: i16,
        first_index: u32,
        second_index: u32,
        other_index: u32,
    },
    CopyTwoSlots {
        first_target: StepSlot,
        first_source: StepSlot,
        second_target: StepSlot,
        second_source: StepSlot,
    },
    /// `$target = $target + $added`, where it is: [`NumberStep::AddSlots`]
    /// for a sum kept in a variable.
    AddToSlot {
        target_slot: StepSlot,
        added_slot: StepSlot,
    },
    /// `$name++`, `$name--` or a small number added, then the
    /// [`NumberStep::JumpEqualNumber`] of that variable after it: `if
    /// (++$name == 2)`.
    StepThenJumpEqual {
        added_number: i8,
        variable_slot: StepSlot,
        equal_index: u32,
        other_index: u32,
        right_number: i64,
    },
    /// The same with a [`NumberStep::JumpBelowNumber`].
    StepThenJumpBelow {
        added_number: i8,
        variable_slot: StepSlot,
        below_index: u32,
        other_index: u32,
        right_number: i64,
    },
    /// The same with a [`NumberStep::JumpBelowSlot`] whose left side is the
    /// variable: the end of a `do ... while ($name < $limit)`.
    StepThenJumpSlot {
        added_number: i8,
        variable_slot: StepSlot,
        limit_slot: StepSlot,
        below_index: u32,
        other_index: u32,
    },
    /// A [`NumberStep::AddTwice`], then the [`NumberStep::JumpBelowNumber`]
    /// of its second variable at `jump_index`: a turn of `while ($count >
    /// 0) { $total++; $count--; }`.
    AddTwiceThenJumpBelow {
        first_number: i8,
        second_number: i8,
        first_slot: StepSlot,
        second_slot: StepSlot,
        right_number: i32,
        jump_index: u32,
        below_index: u32,
        other_index: u32,
    },
    /// The same with a [`NumberStep::JumpBelowSlot`] whose left side is the
    /// second variable: a turn of `for (...; $index < $limit; $index++) {
    /// $total++; }`.
    AddTwiceThenJumpSlot {
        first_number: i8,
        second_number: i8,
        first_slot: StepSlot,
        second_slot: StepSlot,
        limit_slot: StepSlot,
        jump_index: u32,
        below_index: u32,
        other_index: u32,
    },
    GoTo {
        next_index: u32,
    },
    /// To `below_index` when `$left < <whole number>`, else `other_index`.
    /// `is_shifted` when the script has `<=` or `>` and the number before
    /// it: the same for whole numbers, and not for 5.5.
    JumpBelowNumber {
        left_slot: StepSlot,
        is_shifted: bool,
        below_index: u32,
        other_index: u32,
        right_number: i64,
    },
    /// To `equal_index` when `$left` is `<number>`, else `other_index`:
    /// `===` and `!==` with `is_identical`, for which a string is never
    /// the number.
    JumpEqualNumber {
        is_identical: bool,
        left_slot: StepSlot,
        equal_index: u32,
        other_index: u32,
        right_number: i64,
    },
    /// To `below_index` when `$left < $right`, else `other_index`.
    JumpBelowSlot {
        left_slot: StepSlot,
        right_slot: StepSlot,
        below_index: u32,
        other_index: u32,
    },
    /// To `equal_index` when `$left == $right`, or `===` (`is_identical`),
    /// else `other_index`: the same for two whole numbers.
    JumpEqualSlot {
        is_identical: bool,
        left_slot: StepSlot,
        right_slot: StepSlot,
        equal_index: u32,
        other_index: u32,
    },
    /// The same with a value written in the script that is no whole number
    /// (`$found === null`, `$label == 'n5'`).
    JumpEqualConstant {
        is_identical: bool,
        left_slot: StepSlot,
        constant_index: u32,
        equal_index: u32,
        other_index: u32,
    },
    /// To `equal_index` when `$left % <divisor>` is the number, else to
    /// `other_index`; both are further on, so it needs no look at the
    /// time. The remainder is read by nothing else.
    JumpEqualRemainder {
        right_number: u8,
        left_slot: StepSlot,
        divisor_number: u32,
        divisor_magic: u64,
        equal_index: u32,
        other_index: u32,
    },
    /// A [`NumberStep::CopyNumber`], then a [`NumberStep::JumpEqualSlot`]
    /// of two other slots that goes further on: the start of a loop's
    /// turn (`$column = 0;`, then an `if`).
    CopyThenJumpEqual {
        target_slot: StepSlot,
        left_slot: StepSlot,
        right_slot: StepSlot,
        copied_number: i64,
        equal_index: u32,
        other_index: u32,
    },
    /// `target = $left + <float>`; a `-` adds the opposite float, which
    /// gives the same bits. Its values are a float's bits, or a whole
    /// number, taken as a float.
    AddFloat {
        target_slot: StepSlot,
        left_slot: StepSlot,
        float_bits: u64,
    },
    /// `target = <float> - $left`.
    TakeFromFloat {
        target_slot: StepSlot,
        left_slot: StepSlot,
        float_bits: u64,
    },
    MultiplyFloat {
        target_slot: StepSlot,
        left_slot: StepSlot,
        float_bits: u64,
    },
    /// `target = $left / <float>`, or `<float> / $left`.
    DivideFloat {
        is_turned: bool,
        target_slot: StepSlot,
        left_slot: StepSlot,
        float_bits: u64,
    },
    /// The end of a loop: `$name++`, then to `turn_index` when it is below
    /// the limit, else `end_index`.
    TurnBelowNumber {
        variable_slot: StepSlot,
        turn_index: u32,
        end_index: u32,
        limit_value: i64,
    },
    TurnBelowSlot {
        variable_slot: StepSlot,
        limit_slot: StepSlot,
        turn_index: u32,
        end_index: u32,
    },
    /// `$step++`, then a [`NumberStep::TurnBelowNumber`].
    StepThenTurn {
        step_slot: StepSlot,
        variable_slot: StepSlot,
        turn_index: u32,
        end_index: u32,
        limit_value: i64,
    },
}

const _: () = assert!(size_of::<NumberStep>() == 24);

/// The most slots one [`NumberStep::UnsetSlots`] ends.
#[cfg(not(nphp_runtime))]
const MOST_UNSET_SLOTS: usize = 4;

/// The most steps before a [`RunInstruction::CallNumberSlots`] that copy
/// its values.
const MOST_COPIES: usize = MOST_OPERANDS;

/// A whole number's bit in [`TypeSet::find_kind_mask`].
const WHOLE_KIND_BIT: u8 = 1 << 2;

/// What the first step of a `foreach`'s turn compares the key with
/// (`if ($key === ...)`), in 4 bytes: a constant of the script, a string,
/// or a whole number of 31 bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ComparedKey(u32);

impl ComparedKey {
    /// Set for a whole number, which the other bits are.
    const NUMBER_FLAG: u32 = 1 << 31;

    /// A constant of the script; `None` past the indexes this has room for.
    fn create_constant(constant_index: u32) -> Option<Self> {
        (constant_index & Self::NUMBER_FLAG == 0).then_some(Self(constant_index))
    }

    /// A whole number; `None` for one this has no room for.
    fn create_number(key_number: i64) -> Option<Self> {
        u32::try_from(key_number)
            .ok()
            .filter(|key_number| key_number & Self::NUMBER_FLAG == 0)
            .map(|key_number| Self(key_number | Self::NUMBER_FLAG))
    }

    /// The whole number, or the index of the constant.
    #[inline(always)]
    fn find_value(self) -> Result<i64, u32> {
        if self.0 & Self::NUMBER_FLAG != 0 {
            Ok(i64::from(self.0 & !Self::NUMBER_FLAG))
        } else {
            Err(self.0)
        }
    }
}

/// The `read_target` of a step that writes an element the step after
/// does not read.
const NO_READ_SLOT: StepSlot = StepSlot::NO_SLOT;

/// How many parts [`NumberStep::JoinParts`] has room for.
const JOINED_STEP_PARTS: usize = 4;

/// The copies there are of the loop of numbers ([`choose_loop`]).
#[cfg(not(nphp_runtime))]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum StepLoop {
    /// With few steps.
    #[default]
    FewSteps,
    /// With all but those on closures.
    WideLoop,
    /// With all.
    #[cfg(not(nphp_runtime))]
    ClosureLoop,
}

/// The [`NumberStep`]s of a block, from the first step its loops of whole
/// numbers turn to, up to the last step they have.
#[derive(Debug, Default)]
struct NumberProgram {
    first_index: u32,
    /// The loop it runs in ([`choose_loop`]).
    #[cfg(not(nphp_runtime))]
    step_loop: StepLoop,
    /// As [`link_steps`] gives them.
    number_steps: Box<[NumberStep]>,
}

/// The steps as the loop runs them, which asks neither whether there is a
/// next step nor whether a jump stays among them:
///
/// - The last one leaves the loop.
/// - A jump ([`find_jumps`]) has no longer the index it goes to but the
///   bytes from its own step to that one ([`StepPlace::find_jump`]).
/// - One that goes out of the steps goes to a [`NumberStep::LeaveAt`]
///   after them.
fn link_steps(number_steps: Box<[NumberStep]>) -> Box<[NumberStep]> {
    let step_count = number_steps.len();
    // Most loops have one end, and no other way out.
    let mut linked_steps = Vec::with_capacity(step_count + 2);
    linked_steps.extend(number_steps);
    if !matches!(linked_steps.last(), Some(NumberStep::LeaveLoop)) {
        linked_steps.push(NumberStep::LeaveLoop);
    }
    for step_index in 0..step_count {
        let mut number_step = linked_steps[step_index];
        for jump_index in find_jumps(&mut number_step).into_iter().flatten() {
            let place_index = if (*jump_index as usize) < step_count {
                *jump_index as usize
            } else {
                let leave_step = NumberStep::LeaveAt {
                    left_index: *jump_index,
                };
                let known_place = linked_steps
                    .iter()
                    .skip(step_count)
                    .position(|linked_step| *linked_step == leave_step);
                known_place.map_or_else(
                    || {
                        linked_steps.push(leave_step);
                        linked_steps.len() - 1
                    },
                    |known_place| step_count + known_place,
                )
            };
            let step_distance = place_index as i32 - step_index as i32;
            *jump_index = (step_distance * size_of::<NumberStep>() as i32).cast_unsigned();
        }
        linked_steps[step_index] = number_step;
    }
    linked_steps.into_boxed_slice()
}

/// Where the step may go on besides the one after it.
fn find_jumps(number_step: &mut NumberStep) -> [Option<&mut u32>; 3] {
    match number_step {
        NumberStep::WalkNext { body_index, .. }
        | NumberStep::AddThenWalk { body_index, .. }
        | NumberStep::WalkTurns { body_index, .. } => [Some(body_index), None, None],
        #[cfg(not(nphp_runtime))]
        NumberStep::WalkShared { body_index, .. }
        | NumberStep::TurnPlainWalk { body_index, .. } => [Some(body_index), None, None],
        #[cfg(not(nphp_runtime))]
        NumberStep::ChangeShared { after_index, .. } => [Some(after_index), None, None],
        #[cfg(not(nphp_runtime))]
        NumberStep::LookClosure { other_index, .. }
        | NumberStep::LookThenCopy { other_index, .. } => [Some(other_index), None, None],
        #[cfg(not(nphp_runtime))]
        NumberStep::UnsetSlots { next_index, .. } => [Some(next_index), None, None],
        NumberStep::CallNumber { next_index, .. }
        | NumberStep::CallDirect { next_index, .. }
        | NumberStep::CallThenAdd { next_index, .. }
        | NumberStep::CallThenTest { next_index, .. }
        | NumberStep::AddIdentical { next_index, .. }
        | NumberStep::RandomFrom { next_index, .. }
        | NumberStep::AddTwice { next_index, .. }
        | NumberStep::CopyNumber { next_index, .. }
        | NumberStep::CopySlot { next_index, .. }
        | NumberStep::KeepConstant { next_index, .. }
        | NumberStep::AddNumberThenGo { next_index, .. }
        | NumberStep::GoTo { next_index, .. } => [Some(next_index), None, None],
        #[cfg(not(nphp_runtime))]
        NumberStep::CallThenJump { next_index, .. }
        | NumberStep::CallThenCount { next_index, .. } => [Some(next_index), None, None],
        NumberStep::TestFloat {
            true_index,
            false_index,
            ..
        }
        | NumberStep::JumpType {
            true_index,
            false_index,
            ..
        }
        | NumberStep::JumpTrue {
            true_index,
            false_index,
            ..
        }
        | NumberStep::StepIfTrue {
            true_index,
            false_index,
            ..
        }
        | NumberStep::CopyIfTrue {
            true_index,
            false_index,
            ..
        } => [Some(true_index), Some(false_index), None],
        NumberStep::WalkThenJumpEqual {
            equal_index,
            other_index,
            ..
        }
        | NumberStep::AddWalkJumpEqual {
            equal_index,
            other_index,
            ..
        }
        | NumberStep::JumpEqualCharacter {
            equal_index,
            other_index,
            ..
        }
        | NumberStep::StepThenJumpEqual {
            equal_index,
            other_index,
            ..
        }
        | NumberStep::JumpEqualNumber {
            equal_index,
            other_index,
            ..
        }
        | NumberStep::JumpEqualSlot {
            equal_index,
            other_index,
            ..
        }
        | NumberStep::JumpEqualConstant {
            equal_index,
            other_index,
            ..
        }
        | NumberStep::JumpEqualRemainder {
            equal_index,
            other_index,
            ..
        }
        | NumberStep::CopyThenJumpEqual {
            equal_index,
            other_index,
            ..
        } => [Some(equal_index), Some(other_index), None],
        NumberStep::TakeDefault {
            kept_index,
            missing_index,
            ..
        } => [Some(kept_index), Some(missing_index), None],
        NumberStep::JumpPresent {
            present_index,
            missing_index,
            ..
        } => [Some(present_index), Some(missing_index), None],
        NumberStep::CopyThenAdd { add_index, .. }
        | NumberStep::CopyNumberThenAdd { add_index, .. }
        | NumberStep::ChooseThenAdd { add_index, .. } => [Some(add_index), None, None],
        #[cfg(not(nphp_runtime))]
        NumberStep::ChooseTypeThenAdd { add_index, .. } => [Some(add_index), None, None],
        NumberStep::JumpEqualTwice {
            first_index,
            second_index,
            other_index,
            ..
        } => [Some(first_index), Some(second_index), Some(other_index)],
        NumberStep::StepThenJumpBelow {
            below_index,
            other_index,
            ..
        }
        | NumberStep::StepThenJumpSlot {
            below_index,
            other_index,
            ..
        }
        | NumberStep::JumpBelowNumber {
            below_index,
            other_index,
            ..
        }
        | NumberStep::JumpBelowSlot {
            below_index,
            other_index,
            ..
        } => [Some(below_index), Some(other_index), None],
        NumberStep::AddTwiceThenJumpBelow {
            jump_index,
            below_index,
            other_index,
            ..
        }
        | NumberStep::AddTwiceThenJumpSlot {
            jump_index,
            below_index,
            other_index,
            ..
        } => [Some(jump_index), Some(below_index), Some(other_index)],
        NumberStep::TurnBelowNumber {
            turn_index,
            end_index,
            ..
        }
        | NumberStep::TurnBelowSlot {
            turn_index,
            end_index,
            ..
        }
        | NumberStep::StepThenTurn {
            turn_index,
            end_index,
            ..
        } => [Some(turn_index), Some(end_index), None],
        // Zero where the step leads to no other.
        NumberStep::ReadPathItem { change_index, .. } => [
            Some(change_index).filter(|change_index| **change_index != 0),
            None,
            None,
        ],
        NumberStep::StartWalk {
            next_index,
            whole_index,
            ..
        } => [
            Some(next_index),
            Some(whole_index).filter(|whole_index| **whole_index != 0),
            None,
        ],
        _ => [None, None, None],
    }
}

/// A jump to the third step before the one that has it ([`link_steps`]).
const BACK_THREE_STEPS: u32 = (-3 * size_of::<NumberStep>() as i32).cast_unsigned();

/// Where the loop of numbers is in its steps ([`link_steps`]): at one of
/// them. Going on from it asks nothing: each function that does says what
/// it takes for granted, which builds with debug assertions check.
#[derive(Clone, Copy)]
struct StepPlace<'run> {
    step_pointer: *const NumberStep,
    #[cfg(debug_assertions)]
    all_steps: &'run [NumberStep],
    step_life: core::marker::PhantomData<&'run NumberStep>,
}

impl<'run> StepPlace<'run> {
    /// `None` for an index that is none of the steps'.
    #[inline(always)]
    fn create_place(number_steps: &'run [NumberStep], step_index: usize) -> Option<Self> {
        if step_index < number_steps.len() {
            Some(StepPlace {
                step_pointer: number_steps.as_ptr().wrapping_add(step_index),
                #[cfg(debug_assertions)]
                all_steps: number_steps,
                step_life: core::marker::PhantomData,
            })
        } else {
            None
        }
    }

    #[inline(always)]
    fn read_step(self) -> &'run NumberStep {
        // Safety: a place is at one of the steps, which are there as long
        // as the loop runs.
        unsafe { &*self.step_pointer }
    }

    /// Its index in the list it was made of.
    #[inline(always)]
    fn find_index(self, number_steps: &'run [NumberStep]) -> usize {
        (self.step_pointer.addr() - number_steps.as_ptr().addr()) / size_of::<NumberStep>()
    }

    /// The place that many bytes on, or back.
    ///
    /// # Safety
    ///
    /// One of the steps is there.
    #[inline(always)]
    unsafe fn move_place(self, byte_count: isize) -> Self {
        // Safety: the caller's.
        let step_pointer = unsafe { self.step_pointer.byte_offset(byte_count) };
        #[cfg(debug_assertions)]
        assert!(
            self.all_steps
                .iter()
                .any(|number_step| core::ptr::eq(number_step, step_pointer)),
            "a place of a step"
        );
        StepPlace {
            step_pointer,
            ..self
        }
    }

    /// The place that many steps on.
    ///
    /// # Safety
    ///
    /// They are among the block's own steps: the one after them is one
    /// too, or the one that leaves the loop.
    #[inline(always)]
    unsafe fn find_later(self, step_count: usize) -> Self {
        // Safety: the caller's.
        unsafe { self.move_place((step_count * size_of::<NumberStep>()) as isize) }
    }

    /// The place a jump of this step goes to.
    ///
    /// # Safety
    ///
    /// The jump is one of this step's ([`find_jumps`]).
    #[inline(always)]
    unsafe fn find_jump(self, jump_bytes: u32) -> Self {
        #[cfg(debug_assertions)]
        assert!(
            find_jumps(&mut self.read_step().clone())
                .into_iter()
                .flatten()
                .any(|known_bytes| *known_bytes == jump_bytes),
            "a jump of the step's own"
        );
        // Safety: [`link_steps`] gave it the place of a step.
        unsafe { self.move_place(jump_bytes.cast_signed() as isize) }
    }

    /// The steps after this one that hold what it works with, as many as it
    /// says: the keys of a path, the elements of an array it makes.
    #[inline(always)]
    fn read_parts(self, part_count: usize) -> &'run [NumberStep] {
        #[cfg(debug_assertions)]
        assert!(
            self.find_index(self.all_steps) + part_count < self.all_steps.len(),
            "the parts of a step"
        );
        // Safety: the bytecode compiler writes them there, before anything
        // else, and the step is made with their number.
        unsafe { core::slice::from_raw_parts(self.step_pointer.add(1), part_count) }
    }
}

/// The [`NumberProgram`] of each block, made when a loop of whole numbers
/// first turns in it: a program with none has no more than this.
#[derive(Debug)]
pub(super) struct NumberProgramList {
    block_count: usize,
    /// In the order of their blocks, then of their steps.
    whole_cast_places: Box<[WholeCastPlace]>,
    /// The tests of a type that only the jump after them reads, by block
    /// and step, in that order.
    #[cfg(not(nphp_runtime))]
    lone_test_places: Box<[(u32, u32)]>,
    program_items: OnceCell<Box<[OnceCell<NumberProgram>]>>,
}

/// Where a block has `(int)` of a string made just before from a whole
/// number, which nothing else reads (`(int) (string) $whole`,
/// `(int) ($whole . ' pieces')`): the step that makes the string, the
/// slot of the number and the slot the cast after it writes. The loop of
/// numbers gives the number itself there, with no string made
/// ([`NumberStep::CopyWholePast`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct WholeCastPlace {
    block_index: u32,
    step_index: u32,
    target_slot: StepSlot,
    whole_slot: StepSlot,
}

impl WholeCastPlace {
    /// `None` for slots or an index a step of the loop of numbers has no
    /// room for.
    pub(super) fn create_place(
        block_index: usize,
        step_index: usize,
        whole_cast: WholeCast,
    ) -> Option<WholeCastPlace> {
        let [target_slot, whole_slot] =
            find_slots([whole_cast.target_slot, whole_cast.whole_slot])?;
        Some(WholeCastPlace {
            block_index: u32::try_from(block_index).ok()?,
            step_index: u32::try_from(step_index).ok()?,
            target_slot,
            whole_slot,
        })
    }
}

impl NumberProgramList {
    pub(super) fn create_list(
        block_count: usize,
        whole_cast_places: Box<[WholeCastPlace]>,
        #[cfg(not(nphp_runtime))] lone_test_places: Box<[(u32, u32)]>,
    ) -> NumberProgramList {
        NumberProgramList {
            block_count,
            whole_cast_places,
            #[cfg(not(nphp_runtime))]
            lone_test_places,
            program_items: OnceCell::new(),
        }
    }

    /// Lets the programs go: their blocks' steps changed, or are gone.
    pub(super) fn clear_programs(&mut self) {
        self.program_items.take();
    }

    /// About how many bytes the program of a block takes, once made.
    pub(super) fn measure_program(step_items: &[RunInstruction]) -> usize {
        find_number_range(step_items).map_or(0, |number_range| {
            // With the one that ends them ([`link_steps`]).
            size_of::<OnceCell<NumberProgram>>()
                + (number_range.len() + 1) * size_of::<NumberStep>()
        })
    }

    #[inline(always)]
    fn find_program(&self, block_index: usize, aside_source: &AsideSource<'_>) -> &NumberProgram {
        if let Some(program_items) = self.program_items.get()
            && let Some(number_program) = program_items.get(block_index).and_then(OnceCell::get)
        {
            return number_program;
        }
        self.add_program(block_index, aside_source)
    }

    #[cold]
    #[inline(never)]
    fn add_program(&self, block_index: usize, aside_source: &AsideSource<'_>) -> &NumberProgram {
        let &AsideSource {
            step_items,
            constant_values,
            switch_items,
            ..
        } = aside_source;
        let program_items = self
            .program_items
            .get_or_init(|| (0..self.block_count).map(|_| OnceCell::new()).collect());
        program_items[block_index].get_or_init(|| {
            let number_range = find_number_range(step_items).unwrap_or_default();
            let first_index = number_range.start as u32;
            let mut number_steps = number_range
                .map(|step_index| {
                    find_switch_step(step_items, step_index, first_index, switch_items)
                        .unwrap_or_else(|| create_number_step(step_items, step_index, first_index))
                })
                .collect::<Box<[NumberStep]>>();
            for whole_place in &*self.whole_cast_places {
                // With the cast after it among the steps.
                if whole_place.block_index as usize == block_index
                    && let Some(place_index) = whole_place.step_index.checked_sub(first_index)
                    && (place_index as usize) + 1 < number_steps.len()
                {
                    number_steps[place_index as usize] = NumberStep::CopyWholePast {
                        target_slot: whole_place.target_slot,
                        source_slot: whole_place.whole_slot,
                    };
                }
            }
            #[cfg(not(nphp_runtime))]
            let (step_loop, mut number_steps) = choose_loop(
                number_steps,
                &step_items[first_index as usize..],
                constant_values,
            );
            #[cfg(not(nphp_runtime))]
            join_type_tests(&mut number_steps, |step_index| {
                self.lone_test_places
                    .binary_search(&(block_index as u32, first_index + step_index as u32))
                    .is_ok()
            });
            // Code from `eval` in a compiled program has the wide loop alone.
            #[cfg(nphp_runtime)]
            let number_steps = join_number_steps(number_steps, constant_values);
            NumberProgram {
                first_index,
                #[cfg(not(nphp_runtime))]
                step_loop,
                number_steps: link_steps(number_steps),
            }
        })
    }
}

/// The steps from the first one a marked loop, or one with a marked call,
/// turns to ([`mark_number_loops`]) to the last such loop's end; `None`
/// with no such loop.
fn find_number_range(step_items: &[RunInstruction]) -> Option<core::ops::Range<usize>> {
    let mut number_range: Option<core::ops::Range<usize>> = None;
    let mut add_range = |range_start: usize, range_end: usize| {
        number_range = Some(match &number_range {
            Some(known_range) => known_range.start.min(range_start)..known_range.end.max(range_end),
            None => range_start..range_end,
        });
    };
    // From the last step on: a loop's end comes before what is in it.
    let (mut outer_start, mut outer_end) = (usize::MAX, 0);
    for (step_index, run_instruction) in step_items.iter().enumerate().rev() {
        if let Some((target_index, last_index, turns_numbers)) =
            read_loop_end(run_instruction, step_index)
        {
            let loop_end = (step_index + 1).max((last_index as usize + 1).min(step_items.len()));
            if turns_numbers {
                add_range(target_index as usize, loop_end);
            }
            if step_index < outer_start {
                (outer_start, outer_end) = (target_index as usize, loop_end);
            }
            outer_start = outer_start.min(target_index as usize);
        }
        // A call that turns back there ([`mark_found_calls`]) too.
        if let RunInstruction::RandomFrom {
            turns_numbers: true,
            ..
        }
        | RunInstruction::CopyThenCallFound {
            turns_numbers: true,
            ..
        }
        | RunInstruction::CallFoundSlots {
            turns_numbers: true,
            ..
        }
        | RunInstruction::CallNamedSlots {
            turns_numbers: true,
            ..
        }
        | RunInstruction::PrintText {
            turns_numbers: true,
            ..
        } = run_instruction
        {
            add_range(step_index, outer_end);
        }
        if let RunInstruction::JumpThenTurn { target_index } = run_instruction {
            add_range(*target_index as usize, outer_end);
        }
    }
    number_range
}

/// Of a loop's end that may go to the loop of numbers: the step a turn
/// starts at, the comparison it joins, and whether it goes there.
fn read_loop_end(run_instruction: &RunInstruction, step_index: usize) -> Option<(u32, u32, bool)> {
    match *run_instruction {
        RunInstruction::IncrementJumpIfBelow {
            target_index,
            compare_index: last_index,
            turns_numbers,
            ..
        }
        | RunInstruction::IncrementJumpSlots {
            target_index,
            compare_index: last_index,
            turns_numbers,
            ..
        }
        | RunInstruction::StepThenLoop {
            target_index,
            compare_index: last_index,
            turns_numbers,
            ..
        } => Some((target_index, last_index, turns_numbers)),
        // It says where the run goes on after the loop. That step is not
        // one of the loop's: it may need steps after it, which are not
        // there when the steps end with it.
        RunInstruction::AddTwiceLoop {
            target_index,
            end_index,
            turns_numbers,
            ..
        } => Some((target_index, end_index - 1, turns_numbers)),
        // A `foreach` ends where it looks for its next element.
        #[cfg(not(nphp_runtime))]
        RunInstruction::WalkShared {
            target_index,
            turns_numbers,
            ..
        }
        | RunInstruction::TurnPlainWalk {
            target_index,
            turns_numbers,
            ..
        } => Some((target_index, step_index as u32, turns_numbers)),
        RunInstruction::WalkNext {
            target_index,
            turns_numbers,
            ..
        } => Some((target_index, step_index as u32, turns_numbers)),
        _ => None,
    }
}

/// A slot's number, when it fits a [`NumberStep`].
fn find_slots<const SLOT_COUNT: usize>(
    slot_items: [u32; SLOT_COUNT],
) -> Option<[StepSlot; SLOT_COUNT]> {
    let mut small_slots = [StepSlot::NO_SLOT; SLOT_COUNT];
    for (small_slot, slot_index) in small_slots.iter_mut().zip(slot_items) {
        *small_slot = StepSlot::create_slot(slot_index)?;
    }
    Some(small_slots)
}

/// The step of its own that `array_push` or `array_pop` of a slot has.
#[cfg(not(nphp_runtime))]
fn create_list_change(item_step: CodeInstruction) -> Option<NumberStep> {
    let CodeInstruction::ChangeArray {
        target_slot,
        changed_slot,
        argument_slot,
        argument_count,
        function_place,
        call_bits,
    } = item_step
    else {
        return None;
    };
    if find_array_number(function_place) == TAKE_INNER_FUNCTION {
        let [target_slot, kept_slot] = find_slots([changed_slot, argument_slot])?;
        return Some(NumberStep::TakeInner {
            place_index: call_bits >> INNER_PLACE_SHIFT,
            target_slot,
            kept_slot,
        });
    }
    if call_bits != 0 {
        return None;
    }
    let [container_slot] = find_slots([changed_slot])?;
    let target_slot = if target_slot == NO_RESULT_SLOT {
        NO_READ_SLOT
    } else {
        find_slots([target_slot])?[0]
    };
    match find_array_number(function_place) {
        PUSH_VALUES_FUNCTION if argument_count != 0 => Some(NumberStep::PushSlots {
            argument_count: u8::try_from(argument_count).ok()?,
            target_slot,
            container_slot,
            argument_slot: find_slots([argument_slot])?[0],
        }),
        POP_VALUE_FUNCTION
            if argument_count == 0
                && target_slot != NO_READ_SLOT
                && target_slot != container_slot =>
        {
            Some(NumberStep::PopSlot {
                target_slot,
                container_slot,
            })
        }
        _ => None,
    }
}

/// Where a look at a function's switch goes, when that can't change any
/// more: a function that is on stays on, and no other of its name can be
/// switched on then.
fn find_switch_step(
    step_items: &[RunInstruction],
    step_index: usize,
    first_index: u32,
    switch_items: &[bool],
) -> Option<NumberStep> {
    let mut look_index = step_index;
    let on_index = loop {
        match *step_items.get(look_index)? {
            RunInstruction::GeneralStep(CodeInstruction::JumpUnlessDeclared {
                function_index,
                ..
            })
            | RunInstruction::GeneralStep(CodeInstruction::CheckDeclared { function_index })
                if *switch_items.get(function_index as usize)? =>
            {
                break look_index as u32 + 1;
            }
            // On to the look at the next function of the name.
            RunInstruction::GeneralStep(CodeInstruction::JumpUnlessDeclared {
                target_index,
                ..
            }) => {
                look_index = target_index as usize;
            }
            _ => return None,
        }
    };
    Some(NumberStep::GoTo {
        next_index: on_index.wrapping_sub(first_index),
    })
}

/// The [`NumberStep`] of the step at `step_index`, whose indexes are less
/// `first_index`.
fn create_number_step(
    step_items: &[RunInstruction],
    step_index: usize,
    first_index: u32,
) -> NumberStep {
    match find_number_step(step_items, step_index, first_index) {
        Some(number_step) => number_step,
        None if step_items.get(step_index).is_some_and(is_aside_step) => NumberStep::RunAside,
        #[cfg(not(nphp_runtime))]
        None if step_items.get(step_index).is_some_and(super::is_host_step) => NumberStep::RunHost,
        None => NumberStep::LeaveLoop,
    }
}

/// The call of a function on numbers that starts at a step: with the first
/// of the copies of its values, or with the step that gives it its
/// function when the values are in their slots already. `None` for any
/// other step, and for a function with no routine of its own.
fn find_direct_call(
    step_items: &[RunInstruction],
    step_index: usize,
    next_index: u32,
) -> Option<NumberStep> {
    let (copied_count, argument_slot, argument_count, function_index, target_slot) =
        match *step_items.get(step_index)? {
            RunInstruction::CallNumber {
                target_slot,
                function_index,
                argument_count,
                value_operands,
                ..
            } => {
                // A number of `mt_rand` between two written in the script.
                if let (
                    MERSENNE_RAND_FUNCTION,
                    2,
                    [
                        ValueOperand::ConstantValue(low_value),
                        ValueOperand::ConstantValue(high_value),
                    ],
                ) = (-i64::from(function_index), argument_count, value_operands)
                    && low_value <= high_value
                {
                    return Some(NumberStep::RandomFrom {
                        target_slot: find_slots([target_slot])?[0],
                        next_index: next_index.wrapping_add(3),
                        low_value,
                        range_size: measure_range(low_value, high_value),
                    });
                }
                let number_routine =
                    NumberRoutine::find_call(-i64::from(function_index), argument_count.into())?;
                let mut operand_items = [PackedOperand::default(); MOST_OPERANDS];
                for (packed_operand, value_operand) in operand_items
                    .iter_mut()
                    .zip(value_operands)
                    .take(argument_count.into())
                {
                    *packed_operand = PackedOperand::pack_operand(value_operand)?;
                }
                return Some(NumberStep::CallDirect {
                    number_routine,
                    call_place: NumberPlace {
                        target_slot: find_slots([target_slot])?[0],
                        operand_items,
                    },
                    next_index: next_index.wrapping_add(u32::from(argument_count) + 1),
                });
            }
            #[cfg(not(nphp_runtime))]
            RunInstruction::CallArray {
                target_slot,
                function_place,
                argument_count,
                call_bits,
                argument_items,
            } => {
                let mut operand_items = [PackedOperand::default(); MOST_OPERANDS];
                for argument_index in 0..usize::from(argument_count) {
                    let argument_operand = argument_items.get(argument_index)?.find_operand()?;
                    let packed_operand = PackedOperand::pack_operand(argument_operand)?;
                    // A number needs no letting go of.
                    let is_moved = call_bits >> argument_index & 1 != 0
                        && packed_operand.find_slot().is_some_and(|moved_slot| {
                            !holds_number(&step_items[..step_index], moved_slot)
                        });
                    *operand_items.get_mut(argument_index)? = if is_moved {
                        packed_operand.mark_moved()
                    } else {
                        packed_operand
                    };
                }
                let target_slot = find_slots([target_slot])?[0];
                let number_routine = NumberRoutine::find_array_call(
                    find_array_number(function_place),
                    argument_count.into(),
                    (target_slot, &operand_items),
                )?;
                return Some(NumberStep::CallDirect {
                    number_routine,
                    call_place: NumberPlace {
                        target_slot,
                        operand_items,
                    },
                    next_index,
                });
            }
            _ => (0..=MOST_COPIES).find_map(|copy_distance| {
                match *step_items.get(step_index + copy_distance)? {
                    RunInstruction::CallNumberSlots {
                        target_slot,
                        argument_slot,
                        argument_count,
                        function_index,
                        copy_count,
                        ..
                    } if copy_distance == 0 || usize::from(copy_count) == copy_distance => Some((
                        copy_distance as u32,
                        argument_slot,
                        argument_count,
                        function_index,
                        target_slot,
                    )),
                    _ => None,
                }
            })?,
        };
    let number_routine = NumberRoutine::find_call(-i64::from(function_index), argument_count)?;
    let mut operand_items = [PackedOperand::default(); MOST_OPERANDS];
    for argument_index in 0..argument_count {
        let value_operand = if argument_index + copied_count < argument_count {
            ValueOperand::SlotValue(argument_slot + argument_index)
        } else {
            let copy_index = argument_index + copied_count - argument_count;
            find_copied_value(step_items, step_index + copy_index as usize)?.1
        };
        operand_items[argument_index as usize] = PackedOperand::pack_operand(value_operand)?;
    }
    Some(NumberStep::CallDirect {
        number_routine,
        call_place: NumberPlace {
            target_slot: find_slots([target_slot])?[0],
            operand_items,
        },
        next_index: next_index.wrapping_add(copied_count + 1),
    })
}

/// Whether one of the last few steps gives a slot a number, and none after
/// it writes the slot.
#[cfg(not(nphp_runtime))]
fn holds_number(earlier_steps: &[RunInstruction], number_slot: StepSlot) -> bool {
    let number_slot = u32::from(number_slot);
    earlier_steps
        .iter()
        .rev()
        .take(MOST_OPERANDS)
        .map_while(|run_instruction| match *run_instruction {
            RunInstruction::AddConstant { target_slot, .. }
            | RunInstruction::ArithmeticConstant { target_slot, .. }
            | RunInstruction::ModuloNumber { target_slot, .. } => Some(target_slot),
            _ => None,
        })
        .any(|target_slot| target_slot == number_slot)
}

/// The [`NumberStep::RefillTable`] of the steps from `first_index` that add
/// the elements of an array with keys, in `made_slot`, up to the step that
/// moves it to a variable. `None` for any other steps.
#[cfg(not(nphp_runtime))]
fn find_table_refill(
    step_items: &[RunInstruction],
    first_index: usize,
    made_slot: u32,
) -> Option<NumberStep> {
    let mut move_index = first_index;
    loop {
        match *step_items.get(move_index)? {
            RunInstruction::ItemStep(
                add_step @ CodeInstruction::AddElement { target_slot, .. },
            ) if target_slot == made_slot => {
                pack_added_place(add_step)?;
            }
            RunInstruction::ItemStep(CodeInstruction::MoveValue {
                target_slot,
                source_slot,
            }) if source_slot == made_slot && target_slot != made_slot => {
                return Some(NumberStep::RefillTable {
                    kept_slot: find_slots([target_slot])?[0],
                    add_count: u16::try_from(move_index - first_index)
                        .ok()
                        .filter(|add_count| (1..=MOST_ADDED_PLACES).contains(add_count))?,
                });
            }
            _ => return None,
        }
        move_index += 1;
    }
}

/// The most elements of a [`NumberStep::RefillTable`]: those of the
/// smallest table.
#[cfg(not(nphp_runtime))]
const MOST_ADDED_PLACES: u16 = 4;

/// The [`NumberStep::AddPlace`] of a step that adds an element with a key.
#[cfg(not(nphp_runtime))]
fn pack_added_place(add_step: CodeInstruction) -> Option<NumberStep> {
    let CodeInstruction::AddElement {
        source_operand,
        key_operand: Some(key_operand),
        is_moved,
        ..
    } = add_step
    else {
        return None;
    };
    Some(NumberStep::AddPlace {
        is_moved,
        key_operand: PackedOperand::pack_operand(key_operand)?,
        source_operand: PackedOperand::pack_operand(source_operand)?,
    })
}

/// [`NumberStep::RefillTable`]: writes the elements of the `add_steps` over
/// those of the small table `kept_slot` holds, when nothing else uses it,
/// so that no array is made and none freed. `false`, with nothing done, for
/// any other case.
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn refill_slot_table(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    kept_slot: StepSlot,
    add_steps: &[NumberStep],
) -> bool {
    // Out of its slot while the others are read: one that is this very
    // variable has no value then, and nothing is done.
    let Some(kept_cell) = slot_cells.get_mut(usize::from(kept_slot)) else {
        return false;
    };
    if !matches!(kept_cell, ScriptValue::ArrayItems(_)) {
        return false;
    }
    let ScriptValue::ArrayItems(mut kept_array) = kept_cell.take_value() else {
        unreachable!("an array, as above");
    };
    let hash_seed = find_hash_seed();
    let mut has_moved = false;
    let is_refilled = kept_array.refill_table(add_steps.len(), |element_index| {
        let NumberStep::AddPlace {
            is_moved,
            key_operand,
            source_operand,
        } = add_steps[element_index]
        else {
            return None;
        };
        has_moved |= is_moved;
        Some((
            key_operand.find_table_key(slot_cells, constant_values, hash_seed)?,
            source_operand.split_plain(slot_cells, constant_values)?,
        ))
    });
    // The slot holds no value: nothing of it to let go of.
    core::mem::forget(core::mem::replace(
        &mut slot_cells[usize::from(kept_slot)],
        ScriptValue::ArrayItems(kept_array),
    ));
    if is_refilled && has_moved {
        for add_step in add_steps {
            // A whole number stays, as where one element is added.
            if let NumberStep::AddPlace {
                is_moved: true,
                source_operand,
                ..
            } = *add_step
                && let Some(moved_slot) = source_operand.find_slot()
                && let Some(moved_cell) = slot_cells.get_mut(usize::from(moved_slot))
                && !matches!(moved_cell, ScriptValue::IntegerNumber(_))
            {
                moved_cell.put_unset();
            }
        }
    }
    is_refilled
}

/// The most places [`NumberStep::RefillArray`] has a bit for.
const MOST_REFILLED_PLACES: u32 = 64;

/// The [`NumberStep::RefillArray`] of the steps from `first_index` that
/// fill the copy of an array written in the script, in `written_slot`:
/// each a value of a slot in a place, up to the step that moves the array
/// to a variable none of them reads. `None` for any other steps.
fn find_array_refill(
    step_items: &[RunInstruction],
    first_index: usize,
    (written_slot, constant_index): (u32, u32),
) -> Option<NumberStep> {
    let mut filled_places = 0u64;
    let mut move_index = first_index;
    let kept_slot = loop {
        match *step_items.get(move_index)? {
            RunInstruction::ItemStep(CodeInstruction::SetPlace {
                target_slot,
                source_operand: ValueOperand::SlotValue(source_slot),
                place_index,
                ..
            }) if target_slot == written_slot
                && source_slot != written_slot
                && place_index < MOST_REFILLED_PLACES
                && find_slots([source_slot]).is_some() =>
            {
                filled_places |= 1 << place_index;
            }
            RunInstruction::ItemStep(CodeInstruction::MoveValue {
                target_slot,
                source_slot,
            }) if source_slot == written_slot && target_slot != written_slot => break target_slot,
            _ => return None,
        }
        move_index += 1;
    };
    // A value of the variable itself would be read from the array that
    // is being written.
    let reads_kept = step_items[first_index..move_index].iter().any(|fill_step| {
        matches!(
            fill_step,
            RunInstruction::ItemStep(CodeInstruction::SetPlace {
                source_operand: ValueOperand::SlotValue(source_slot),
                ..
            }) if *source_slot == kept_slot
        )
    });
    if reads_kept {
        return None;
    }
    Some(NumberStep::RefillArray {
        kept_slot: find_slots([kept_slot])?[0],
        fill_count: u16::try_from(move_index - first_index).ok()?,
        constant_index,
        filled_places,
    })
}

/// [`NumberStep::RefillArray`]: writes the values of the `fill_steps`
/// over those of the array `kept_slot` holds, when it is the array an
/// earlier turn made of the same one written in the script
/// (`written_value`) and nothing else uses it, so that no array is made
/// and none freed. `false`, with nothing done, for any other case.
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn refill_slot_array(
    slot_cells: &mut [ScriptValue],
    written_value: &ScriptValue,
    (kept_slot, filled_places): (StepSlot, u64),
    fill_steps: &[NumberStep],
) -> bool {
    let ScriptValue::ArrayItems(written_array) = written_value else {
        return false;
    };
    let written_view = written_array.find_view();
    let place_count = written_view.count_places() as u32;
    // A place the array has not would be written past its end.
    if place_count > MOST_REFILLED_PLACES
        || (place_count < MOST_REFILLED_PLACES && filled_places >> place_count != 0)
    {
        return false;
    }
    // A variable with no value gives PHP's warning.
    for fill_step in fill_steps {
        let NumberStep::FillPlace { source_slot, .. } = *fill_step else {
            return false;
        };
        if let None | Some(ScriptValue::NoValue) = slot_cells.get(usize::from(source_slot)) {
            return false;
        }
    }
    // Out of its slot while the others are read: none of them is this one.
    let Some(kept_cell) = slot_cells.get_mut(usize::from(kept_slot)) else {
        return false;
    };
    let ScriptValue::ArrayItems(_) = kept_cell else {
        return false;
    };
    let ScriptValue::ArrayItems(mut kept_array) = kept_cell.take_value() else {
        unreachable!("an array, as above");
    };
    let is_refilled = match kept_array.find_refilled_items(written_view) {
        Some(kept_items) => {
            // The values written in the script: what the variable holds
            // may have had them changed since.
            let mut written_places = !filled_places;
            if place_count < MOST_REFILLED_PLACES {
                written_places &= (1 << place_count) - 1;
            }
            while written_places != 0 {
                let place_index = written_places.trailing_zeros() as usize;
                written_places &= written_places - 1;
                if let Some(written_item) = written_view.find_place_value(place_index) {
                    write_value_over(&mut kept_items[place_index], written_item);
                }
            }
            for fill_step in fill_steps {
                let NumberStep::FillPlace {
                    is_moved,
                    place_index,
                    source_slot,
                } = *fill_step
                else {
                    continue;
                };
                let source_cell = &mut slot_cells[usize::from(source_slot)];
                let filled_item = &mut kept_items[usize::from(place_index)];
                if is_moved && !matches!(source_cell, ScriptValue::IntegerNumber(_)) {
                    // A string made for the place changes places with
                    // the short one an earlier turn left there, which
                    // waits in the temporary slot for the next string
                    // made there, as where an element is written
                    // (`swap_moved_text`).
                    if let (ScriptValue::TextString(held_text), ScriptValue::TextString(_)) =
                        (&*filled_item, &*source_cell)
                        && held_text.is_short_text()
                    {
                        core::mem::swap(filled_item, source_cell);
                    } else {
                        filled_item.write_over(source_cell.take_value());
                    }
                } else {
                    write_value_over(filled_item, source_cell);
                }
            }
            true
        }
        None => false,
    };
    // The slot holds no value: nothing of it to let go of.
    core::mem::forget(core::mem::replace(
        &mut slot_cells[usize::from(kept_slot)],
        ScriptValue::ArrayItems(kept_array),
    ));
    is_refilled
}

/// The step for a copy of `$source` into `own_slot` that the two steps
/// after it change at one key and move to another variable, which is
/// none of those the three read: [`NumberStep::CopyChanged`].
fn find_changed_copy(
    step_items: &[RunInstruction],
    step_index: usize,
    (own_slot, source_slot): (StepSlot, StepSlot),
) -> Option<NumberStep> {
    let (
        &RunInstruction::WriteCharacter {
            container_slot,
            character_key,
            stored_operand: StoredOperand::SlotValue(stored_slot),
            is_moved: false,
            ..
        },
        &RunInstruction::ItemStep(CodeInstruction::MoveValue {
            target_slot: kept_slot,
            source_slot: moved_slot,
        }),
    ) = (
        step_items.get(step_index + 1)?,
        step_items.get(step_index + 2)?,
    )
    else {
        return None;
    };
    let (key_slot, key_number) = match character_key {
        CharacterKey::SlotKey(key_slot) => {
            let [key_slot] = find_slots([key_slot])?;
            (key_slot != NO_READ_SLOT).then_some((key_slot, 0))?
        }
        CharacterKey::NumberKey(key_number) => (NO_READ_SLOT, i32::try_from(key_number).ok()?),
    };
    let [kept_slot, stored_slot] = find_slots([kept_slot, stored_slot])?;
    let is_apart = container_slot == u32::from(own_slot)
        && moved_slot == u32::from(own_slot)
        && ![own_slot, source_slot, key_slot, stored_slot].contains(&kept_slot)
        && ![source_slot, key_slot, stored_slot].contains(&own_slot);
    is_apart.then_some(NumberStep::CopyChanged {
        own_slot,
        source_slot,
        kept_slot,
        key_slot,
        stored_slot,
        key_number,
    })
}

/// `$kept = <$source with $stored at $key>`, written over the array
/// `$kept` holds: when nothing else uses that array and it has the keys
/// of `$source` at the same places and no other (as after an earlier
/// turn of the same statement), and `$key` is one of them. No block is
/// asked for and none given back. `false`, with nothing done, for
/// anything else: the copy, the write and the move then run as they are.
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn write_changed_copy(
    slot_cells: &mut [ScriptValue],
    [kept_slot, source_slot, key_slot, stored_slot]: [StepSlot; 4],
    key_number: i32,
) -> bool {
    // Out of its slot while the others are read: none of them is this one.
    let Some(kept_cell) = slot_cells.get_mut(usize::from(kept_slot)) else {
        return false;
    };
    let ScriptValue::ArrayItems(_) = kept_cell else {
        return false;
    };
    let ScriptValue::ArrayItems(mut kept_array) = kept_cell.take_value() else {
        unreachable!("an array, as above");
    };
    let is_written = (|| {
        let (Some(ScriptValue::ArrayItems(source_array)), Some(stored_cell)) = (
            slot_cells.get(usize::from(source_slot)),
            slot_cells.get(usize::from(stored_slot)),
        ) else {
            return false;
        };
        let array_key = if key_slot == NO_READ_SLOT {
            Some(crate::array_blocks::ArrayKey::WholeNumber(i64::from(
                key_number,
            )))
        } else {
            slot_cells
                .get(usize::from(key_slot))
                .and_then(find_plain_key)
        };
        // A variable with no value gives PHP's warning.
        if matches!(stored_cell, ScriptValue::NoValue) {
            return false;
        }
        let source_view = source_array.find_view();
        // A key the array has not is a new element, and one that is not a
        // whole number or a plain string may give a message.
        let Some(changed_place) =
            array_key.and_then(|array_key| source_view.find_key_place(array_key))
        else {
            return false;
        };
        let Some(kept_items) = kept_array.find_refilled_items(source_view) else {
            return false;
        };
        // As many places in both, each with a value.
        for (kept_item, source_item) in kept_items.iter_mut().zip(source_view.read_place_items()) {
            write_value_over(kept_item, source_item);
        }
        if let Some(changed_item) = kept_items.get_mut(changed_place) {
            write_value_over(changed_item, stored_cell);
        }
        true
    })();
    slot_cells[usize::from(kept_slot)].put_array(kept_array);
    is_written
}

/// Code from `eval` in a compiled program copies and changes the long
/// way.
#[cfg(nphp_runtime)]
fn write_changed_copy(
    _slot_cells: &mut [ScriptValue],
    _slot_items: [StepSlot; 4],
    _key_number: i32,
) -> bool {
    false
}

/// A copy of `new_value` over `held_value`: a whole number over a whole
/// number with nothing to let go of.
#[cfg(not(nphp_runtime))]
#[inline(always)]
fn write_value_over(held_value: &mut ScriptValue, new_value: &ScriptValue) {
    match (held_value, new_value) {
        (ScriptValue::IntegerNumber(held_number), &ScriptValue::IntegerNumber(new_number)) => {
            *held_number = new_number;
        }
        // The string an earlier turn left there.
        (ScriptValue::TextString(held_text), ScriptValue::TextString(new_text))
            if held_text.is_same_block(new_text) => {}
        (held_value, new_value) => *held_value = new_value.clone(),
    }
}

/// Code from `eval` in a compiled program makes its arrays the long way.
#[cfg(nphp_runtime)]
fn refill_slot_array(
    _slot_cells: &mut [ScriptValue],
    _written_value: &ScriptValue,
    _refilled_places: (StepSlot, u64),
    _fill_steps: &[NumberStep],
) -> bool {
    false
}

/// The index of the step after one of arrays, past the keys it reads.
fn find_item_end(run_instruction: &RunInstruction, step_index: usize) -> usize {
    let key_count = match *run_instruction {
        RunInstruction::ItemStep(
            CodeInstruction::ReadPath { key_count, .. }
            | CodeInstruction::ChangePath { key_count, .. },
        ) => key_count as usize,
        _ => 0,
    };
    step_index + 1 + key_count
}

/// Whether [`run_aside_step`] knows a step.
fn is_aside_step(run_instruction: &RunInstruction) -> bool {
    #[cfg(not(nphp_runtime))]
    if let RunInstruction::ChooseText { .. } | RunInstruction::ReadOwnGlobal { .. } =
        run_instruction
    {
        return true;
    }
    #[cfg(not(nphp_runtime))]
    if let RunInstruction::CallArray { function_place, .. } = *run_instruction {
        let function_number = find_array_number(function_place);
        return function_number != PICK_KEYS_FUNCTION
            && (crate::value_rules::is_part_function(function_number)
                || !is_text_function(function_number));
    }
    matches!(
        run_instruction,
        RunInstruction::CopyConstant { .. }
            | RunInstruction::CopyConstantTo { .. }
            | RunInstruction::JoinParts { .. }
            | RunInstruction::WriteCharacter { .. }
            | RunInstruction::NotSlot { .. }
            | RunInstruction::AddConstant { .. }
            | RunInstruction::ArithmeticConstant { .. }
            | RunInstruction::JumpJoinedText { .. }
            | RunInstruction::JumpTwice { .. }
            | RunInstruction::AddGlobalJoined { .. }
            | RunInstruction::GeneralStep(CodeInstruction::KeepDefault { .. })
            | RunInstruction::GeneralStep(CodeInstruction::JumpUnlessDeclared { .. })
            | RunInstruction::GeneralStep(CodeInstruction::CheckDeclared { .. })
            | RunInstruction::GeneralStep(CodeInstruction::JumpUnlessArray { .. })
            | RunInstruction::GeneralStep(CodeInstruction::CompareValues {
                left_operand: ValueOperand::SlotValue(_),
                right_operand: ValueOperand::ConstantItem(_),
                ..
            })
            | RunInstruction::JumpLoopEnd {
                is_turning: false,
                ..
            }
            | RunInstruction::CopyIfMissing { .. }
    )
}

/// [`create_number_step`], or `None` for a step this loop has not.
fn find_number_step(
    step_items: &[RunInstruction],
    step_index: usize,
    first_index: u32,
) -> Option<NumberStep> {
    // An index before the first step wraps, to one past them all.
    let find_index = |target_index: u32| target_index.wrapping_sub(first_index);
    let next_index = find_index(step_index as u32 + 1);
    if let Some(number_step) = find_direct_call(step_items, step_index, next_index) {
        return Some(number_step);
    }
    if let Some(quick_key) = step_items.get(step_index).and_then(QuickKey::create_key) {
        return Some(NumberStep::PathKey { quick_key });
    }
    Some(match *step_items.get(step_index)? {
        // On after the copies, the function's number and the call.
        RunInstruction::CallNumber { argument_count, .. } => NumberStep::CallNumber {
            next_index: next_index.wrapping_add(u32::from(argument_count) + 1),
        },
        RunInstruction::CallNumberSlots { .. } => NumberStep::CallNumber {
            next_index: next_index.wrapping_add(1),
        },
        #[cfg(not(nphp_runtime))]
        RunInstruction::ItemStep(CodeInstruction::MoveValue {
            target_slot,
            source_slot,
        }) if let Some([target_slot, source_slot]) = find_slots([target_slot, source_slot]) => {
            NumberStep::MoveSlot {
                target_slot,
                source_slot,
            }
        }
        RunInstruction::ItemStep(_) => {
            if let Some((container_slot, stored_operand, is_moved)) =
                find_slot_append(step_items, step_index)
                && let Some([container_slot]) = find_slots([container_slot])
            {
                return Some(NumberStep::AppendSlot {
                    is_moved,
                    container_slot,
                    stored_operand,
                });
            }
            #[cfg(not(nphp_runtime))]
            if let Some(&RunInstruction::ItemStep(item_step)) = step_items.get(step_index) {
                let table_step = match item_step {
                    CodeInstruction::ChangeArray { .. } => create_list_change(item_step),
                    CodeInstruction::StartArray {
                        target_slot,
                        has_keys: true,
                        ..
                    } => find_table_refill(step_items, step_index + 1, target_slot),
                    _ => pack_added_place(item_step),
                };
                if table_step.is_some() {
                    return table_step;
                }
            }
            if let Some(RunInstruction::ItemStep(CodeInstruction::SetPlace {
                source_operand: ValueOperand::SlotValue(source_slot),
                place_index,
                is_moved,
                ..
            })) = step_items.get(step_index)
                && let Some([source_slot]) = find_slots([*source_slot])
                && let Ok(place_index) = u16::try_from(*place_index)
            {
                return Some(NumberStep::FillPlace {
                    is_moved: *is_moved,
                    place_index,
                    source_slot,
                });
            }
            if let Some(RunInstruction::ItemStep(CodeInstruction::UsePointer {
                target_slot,
                source_operand: ValueOperand::SlotValue(source_slot),
                pointer_use,
                is_moved: false,
            })) = step_items.get(step_index)
                && let Some([target_slot, source_slot]) = find_slots([*target_slot, *source_slot])
            {
                return Some(NumberStep::UsePointer {
                    pointer_use: *pointer_use,
                    target_slot,
                    source_slot,
                });
            }
            if let Some(RunInstruction::ItemStep(CodeInstruction::StartWalk {
                list_slot,
                source_operand: ValueOperand::SlotValue(source_slot),
                is_moved: false,
            })) = step_items.get(step_index)
                && let Some([list_slot, _, source_slot]) =
                    find_slots([*list_slot, list_slot.checked_add(1)?, *source_slot])
            {
                return Some(NumberStep::StartWalk {
                    list_slot,
                    source_slot,
                    next_index,
                    whole_index: 0,
                });
            }
            if let Some(RunInstruction::ItemStep(CodeInstruction::CountItems {
                target_slot,
                source_operand: ValueOperand::SlotValue(source_slot),
                is_moved: true,
                ..
            })) = step_items.get(step_index)
                && let Some([target_slot, source_slot]) = find_slots([*target_slot, *source_slot])
            {
                return Some(NumberStep::CountMoved {
                    target_slot,
                    source_slot,
                });
            }
            if let Some(RunInstruction::ItemStep(CodeInstruction::CastValue {
                cast_kind: CastKind::ArrayItems,
                target_slot,
                source_operand: ValueOperand::SlotValue(source_slot),
            })) = step_items.get(step_index)
                && let Some([target_slot, source_slot]) = find_slots([*target_slot, *source_slot])
            {
                return Some(NumberStep::CastToList {
                    target_slot,
                    source_slot,
                });
            }
            // `(int)` is a step for arrays in the interpreter's own loop
            // (it runs there with no general step); here it is the cast
            // of the loop of numbers, which knows a float too.
            if let Some(RunInstruction::ItemStep(CodeInstruction::CastValue {
                cast_kind: CastKind::IntegerNumber,
                target_slot,
                source_operand: ValueOperand::SlotValue(source_slot),
            })) = step_items.get(step_index)
                && let Some([target_slot, source_slot]) = find_slots([*target_slot, *source_slot])
            {
                return Some(NumberStep::CastSlot {
                    cast_kind: CastKind::IntegerNumber,
                    target_slot,
                    source_slot,
                });
            }
            #[cfg(not(nphp_runtime))]
            if let Some(RunInstruction::ItemStep(CodeInstruction::ReadOffset {
                target_slot,
                container_operand: ValueOperand::ConstantItem(constant_index),
                key_operand: ValueOperand::SlotValue(key_slot),
                read_kind: OffsetReadKind::PlainRead,
                ..
            })) = step_items.get(step_index)
                && let Some([target_slot, key_slot]) = find_slots([*target_slot, *key_slot])
            {
                return Some(NumberStep::ReadConstantByte {
                    target_slot,
                    key_slot,
                    constant_index: *constant_index,
                });
            }
            match step_items.get(step_index) {
                Some(&RunInstruction::ItemStep(CodeInstruction::ReadPath {
                    target_slot,
                    container_operand: ValueOperand::SlotValue(container_slot),
                    read_kind,
                    key_count,
                })) if let Some([target_slot, container_slot]) =
                    find_slots([target_slot, container_slot])
                    && let Ok(key_count) = u8::try_from(key_count) =>
                {
                    NumberStep::ReadPathItem {
                        read_kind,
                        key_count,
                        target_slot,
                        container_slot,
                        change_index: 0,
                    }
                }
                Some(&RunInstruction::ItemStep(CodeInstruction::ChangePath {
                    result_slot: NO_RESULT_SLOT,
                    container_slot,
                    stored_operand,
                    path_action,
                    key_count,
                    is_moved,
                })) if let Some([container_slot]) = find_slots([container_slot])
                    && let Ok(key_count) = u8::try_from(key_count) =>
                {
                    NumberStep::ChangePathItem {
                        is_moved,
                        key_count,
                        read_kind: OffsetReadKind::PlainRead,
                        container_slot,
                        read_target: NO_READ_SLOT,
                        path_action,
                        stored_operand,
                    }
                }
                _ => NumberStep::RunItem,
            }
        }
        RunInstruction::ReadKnownItem {
            target_slot,
            container_slot,
            known_key,
            read_kind,
        } => {
            let [target_slot, container_slot] = find_slots([target_slot, container_slot])?;
            NumberStep::ReadKnownItem {
                read_kind,
                target_slot,
                container_slot,
                known_key,
            }
        }
        RunInstruction::WriteKnownItem {
            container_slot,
            known_key,
            stored_operand,
            is_moved,
        } => NumberStep::WriteKnownItem {
            is_moved,
            read_kind: OffsetReadKind::PlainRead,
            container_slot: find_slots([container_slot])?[0],
            read_target: NO_READ_SLOT,
            known_key,
            stored_operand,
        },
        RunInstruction::WriteCharacter {
            container_slot,
            character_key,
            stored_operand,
            is_moved,
            ..
        } => {
            let [container_slot] = find_slots([container_slot])?;
            match character_key {
                CharacterKey::SlotKey(key_slot) => NumberStep::WriteSlotItem {
                    is_moved,
                    read_kind: OffsetReadKind::PlainRead,
                    container_slot,
                    key_slot: find_slots([key_slot])?[0],
                    read_target: NO_READ_SLOT,
                    stored_operand,
                },
                CharacterKey::NumberKey(key_number) => NumberStep::WriteNumberItem {
                    is_moved,
                    read_kind: OffsetReadKind::PlainRead,
                    container_slot,
                    read_target: NO_READ_SLOT,
                    key_number: i32::try_from(key_number).ok()?,
                    stored_operand,
                },
            }
        }
        RunInstruction::ReadCharacterSlot {
            target_slot,
            container_slot,
            offset_slot,
            read_kind,
            ..
        } => {
            let [target_slot, container_slot, key_slot] =
                find_slots([target_slot, container_slot, offset_slot])?;
            NumberStep::ReadSlotItem {
                read_kind,
                target_slot,
                container_slot,
                key_slot,
            }
        }
        RunInstruction::CountSlot {
            target_slot,
            source_slot,
        } => {
            let [target_slot, source_slot] = find_slots([target_slot, source_slot])?;
            NumberStep::CountSlot {
                target_slot,
                source_slot,
            }
        }
        // An array written in the script, and the values that are worked
        // out, in their places.
        RunInstruction::CopyConstant {
            target_slot,
            constant_index,
        } if let Some(RunInstruction::ItemStep(CodeInstruction::SetPlace {
            target_slot: filled_slot,
            ..
        })) = step_items.get(step_index + 1)
            && *filled_slot == target_slot =>
        {
            find_array_refill(step_items, step_index + 1, (target_slot, constant_index))
                .unwrap_or(NumberStep::RunItem)
        }
        // A string that the next step adds to.
        RunInstruction::CopyConstant {
            target_slot,
            constant_index,
        } if let Some(RunInstruction::GeneralStep(CodeInstruction::JoinValues {
            target_slot: next_target,
            left_operand: ValueOperand::SlotValue(next_left),
            ..
        })) = step_items.get(step_index + 1)
            && [*next_target, *next_left] == [target_slot; 2] =>
        {
            NumberStep::TakeConstant {
                target_slot: find_slots([target_slot])?[0],
                constant_index,
            }
        }
        RunInstruction::GeneralStep(CodeInstruction::JoinValues {
            target_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand,
        }) if left_slot == target_slot => NumberStep::AppendPart {
            target_slot: find_slots([target_slot])?[0],
            part_operand: PartOperand::create_part(right_operand)?,
        },
        RunInstruction::JumpCompareText {
            comparison_operator,
            jump_when,
            left_slot,
            constant_index,
            target_index,
        } => create_value_jump(
            CompareTest {
                comparison_operator,
                jump_mask: create_jump_mask(comparison_operator, jump_when),
            },
            left_slot,
            ComparedValue::ConstantText(constant_index),
            [find_index(target_index), next_index],
        )
        .or((target_index as usize > step_index).then_some(NumberStep::CompareText))?,
        RunInstruction::NotSlot {
            target_slot,
            source_slot,
        } => {
            let [target_slot, source_slot] = find_slots([target_slot, source_slot])?;
            NumberStep::NotSlot {
                target_slot,
                source_slot,
            }
        }
        // One of the slots, in place: the others have their own steps after
        // it.
        RunInstruction::CheckSlots {
            first_slot,
            is_loose,
            kind_masks: [kind_mask, ..],
            ..
        } => {
            let [checked_slot] = find_slots([first_slot])?;
            NumberStep::CheckSlot {
                becomes_float: is_whole_made_float(TypeSet::find_mask_types(kind_mask)),
                is_loose,
                kind_mask,
                target_slot: checked_slot,
                source_slot: checked_slot,
            }
        }
        RunInstruction::CheckSlotInto {
            target_slot,
            source_slot,
            kind_mask,
            becomes_float,
            is_loose,
            ..
        } => {
            let [target_slot, source_slot] = find_slots([target_slot, source_slot])?;
            NumberStep::CheckSlot {
                becomes_float,
                is_loose,
                kind_mask,
                target_slot,
                source_slot,
            }
        }
        RunInstruction::JoinTextSlot {
            target_slot,
            constant_index,
            right_slot,
        } => create_join_step(
            target_slot,
            &[
                PartOperand::create_part(ValueOperand::ConstantItem(constant_index))?,
                PartOperand::create_part(ValueOperand::SlotValue(right_slot))?,
            ],
            step_items.get(step_index + 1),
        )?,
        RunInstruction::JoinTwoParts {
            target_slot,
            left_part,
            right_part,
        } => create_join_step(
            target_slot,
            &[left_part, right_part],
            step_items.get(step_index + 1),
        )?,
        RunInstruction::JoinParts {
            target_slot,
            ref part_items,
            part_count,
            ..
        } if usize::from(part_count) <= JOINED_STEP_PARTS => create_join_step(
            target_slot,
            &part_items[..usize::from(part_count)],
            step_items.get(step_index + 1),
        )?,
        RunInstruction::ReadCharacterAt {
            target_slot,
            container_slot,
            offset_value,
            ..
        } => {
            let [target_slot, container_slot] = find_slots([target_slot, container_slot])?;
            NumberStep::ReadCharacter {
                target_slot,
                container_slot,
                offset_value: i32::try_from(offset_value).ok()?,
            }
        }
        // Not equal: past the comparison it joins, as the next.
        RunInstruction::JumpIfCharacter {
            container_slot,
            character_key: CharacterKey::NumberKey(offset_value),
            text_byte,
            jumps_on_equal,
            target_index,
            ..
        } if target_index as usize > step_index => {
            let (taken_index, other_index) = (find_index(target_index), next_index + 1);
            let (equal_index, other_index) = if jumps_on_equal {
                (taken_index, other_index)
            } else {
                (other_index, taken_index)
            };
            NumberStep::JumpEqualCharacter {
                text_byte,
                container_slot: find_slots([container_slot])?[0],
                offset_value: i32::try_from(offset_value).ok()?,
                equal_index,
                other_index,
            }
        }
        RunInstruction::CopyConstant {
            target_slot,
            constant_index,
        } => {
            let [target_slot] = find_slots([target_slot])?;
            NumberStep::KeepConstant {
                target_slot,
                constant_index,
                next_index,
            }
        }
        // The sides change places where the answer is the same.
        RunInstruction::TurnedArithmetic {
            arithmetic_operator,
            target_slot,
            left_number,
            right_slot,
        } => {
            let [target_slot, right_slot] = find_slots([target_slot, right_slot])?;
            match arithmetic_operator {
                ArithmeticOperator::MultiplyOperator
                | ArithmeticOperator::BitAndOperator
                | ArithmeticOperator::BitOrOperator
                | ArithmeticOperator::BitXorOperator => create_constant_step(
                    arithmetic_operator,
                    [target_slot, right_slot],
                    left_number,
                )?,
                _ => NumberStep::ComputeTurned {
                    arithmetic_operator,
                    target_slot,
                    right_slot,
                    left_number,
                },
            }
        }
        RunInstruction::OrderSlots {
            target_slot,
            left_slot,
            right_slot,
        } => {
            let [target_slot, left_slot, right_slot] =
                find_slots([target_slot, left_slot, right_slot])?;
            NumberStep::OrderSlots {
                target_slot,
                left_slot,
                right_slot,
            }
        }
        RunInstruction::GeneralStep(CodeInstruction::CastValue {
            cast_kind,
            target_slot,
            source_operand: ValueOperand::SlotValue(source_slot),
        }) => {
            let [target_slot, source_slot] = find_slots([target_slot, source_slot])?;
            NumberStep::CastSlot {
                cast_kind,
                target_slot,
                source_slot,
            }
        }
        RunInstruction::GeneralStep(CodeInstruction::CompareValues {
            comparison_operator: ComparisonOperator::IsIdentical,
            target_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::ConstantItem(constant_index),
        }) => {
            let [target_slot, left_slot] = find_slots([target_slot, left_slot])?;
            NumberStep::IdenticalConstant {
                target_slot,
                left_slot,
                constant_index,
            }
        }
        RunInstruction::GeneralStep(CodeInstruction::UnsetSlot {
            variable_slot,
            keeps_room,
        }) => NumberStep::UnsetSlot {
            keeps_room,
            variable_slot: find_slots([variable_slot])?[0],
        },
        // The copy it does when there is no value is the next step too.
        RunInstruction::CopyIfMissing {
            checked_slot,
            present_index,
            ..
        } if present_index as usize > step_index => NumberStep::JumpPresent {
            checked_slot: find_slots([checked_slot])?[0],
            present_index: find_index(present_index),
            missing_index: next_index,
        },
        RunInstruction::ReadCached {
            target_slot,
            cache_index,
            ..
        } => NumberStep::TakeCached {
            target_slot: find_slots([target_slot])?[0],
            cache_index,
        },
        RunInstruction::FillKeptSlot {
            parameter_slot,
            cache_index,
            is_left_out: true,
            target_index,
        } if target_index as usize > step_index => NumberStep::TakeDefault {
            target_slot: find_slots([parameter_slot])?[0],
            cache_index,
            kept_index: find_index(target_index),
            missing_index: next_index,
        },
        RunInstruction::JumpIfPresent {
            checked_slot,
            jump_when,
            target_index,
        } if target_index as usize > step_index => {
            let taken_index = find_index(target_index);
            let (present_index, missing_index) = if jump_when {
                (taken_index, next_index)
            } else {
                (next_index, taken_index)
            };
            NumberStep::JumpPresent {
                checked_slot: find_slots([checked_slot])?[0],
                present_index,
                missing_index,
            }
        }
        RunInstruction::JumpIfSlot {
            condition_slot,
            jump_when,
            target_index,
        } if target_index as usize > step_index => {
            let taken_index = find_index(target_index);
            let (true_index, false_index) = if jump_when {
                (taken_index, next_index)
            } else {
                (next_index, taken_index)
            };
            NumberStep::JumpTrue {
                condition_slot: find_slots([condition_slot])?[0],
                true_index,
                false_index,
            }
        }
        RunInstruction::CopyIfTrue {
            condition_slot,
            target_slot,
            true_index,
            false_index,
        } if (true_index.min(false_index)) as usize > step_index => {
            let [condition_slot, target_slot] = find_slots([condition_slot, target_slot])?;
            NumberStep::CopyIfTrue {
                condition_slot,
                target_slot,
                true_index: find_index(true_index),
                false_index: find_index(false_index),
            }
        }
        // The first test of the two: the second stays after it.
        RunInstruction::JumpTwice {
            first_test,
            is_either,
            first_left,
            first_right,
            target_index,
            ..
        } if target_index as usize > step_index => create_value_jump(
            first_test,
            first_left,
            first_right,
            [
                if is_either {
                    next_index + 1
                } else {
                    find_index(target_index)
                },
                next_index,
            ],
        )?,
        RunInstruction::CopyConstantTo {
            target_slot,
            constant_index,
            next_index,
        } => {
            let [target_slot] = find_slots([target_slot])?;
            NumberStep::KeepConstant {
                target_slot,
                constant_index,
                next_index: find_index(next_index),
            }
        }
        RunInstruction::RandomFrom {
            target_slot,
            low_value,
            range_size,
            ..
        } => {
            let [target_slot] = find_slots([target_slot])?;
            NumberStep::RandomFrom {
                target_slot,
                next_index,
                low_value,
                range_size,
            }
        }
        RunInstruction::RandomAdd {
            target_slot,
            left_slot,
            random_slot,
            low_value,
            range_size,
        } => {
            let [target_slot, left_slot, random_slot] =
                find_slots([target_slot, left_slot, random_slot])?;
            NumberStep::RandomAdd {
                target_slot,
                left_slot,
                random_slot,
                low_value,
                range_size,
            }
        }
        RunInstruction::AddSlots {
            target_slot,
            left_slot,
            right_slot,
        } => create_slot_step(
            ArithmeticOperator::AddOperator,
            find_slots([target_slot, left_slot, right_slot])?,
        ),
        RunInstruction::ArithmeticSlots {
            arithmetic_operator,
            target_slot,
            left_slot,
            right_slot,
        } => create_slot_step(
            arithmetic_operator,
            find_slots([target_slot, left_slot, right_slot])?,
        ),
        RunInstruction::AddConstant {
            target_slot,
            left_slot,
            right_number,
            ..
        } => create_constant_step(
            ArithmeticOperator::AddOperator,
            find_slots([target_slot, left_slot])?,
            right_number,
        )?,
        RunInstruction::ArithmeticConstant {
            arithmetic_operator,
            target_slot,
            left_slot,
            right_number,
        } => create_constant_step(
            arithmetic_operator,
            find_slots([target_slot, left_slot])?,
            right_number,
        )?,
        RunInstruction::FloatConstant {
            arithmetic_operator,
            is_turned,
            target_slot,
            left_slot,
            float_bits,
        } => create_float_step(
            (arithmetic_operator, is_turned),
            find_slots([target_slot, left_slot])?,
            float_bits,
        )?,
        // The first of the two, here and below: the second stays after it.
        RunInstruction::FloatConstantTwice {
            first_operator,
            is_first_turned,
            left_slot,
            first_bits,
            ..
        } => create_float_step(
            (first_operator, is_first_turned),
            find_slots([find_left_slot(step_items.get(step_index + 1)?)?, left_slot])?,
            first_bits,
        )?,
        RunInstruction::FloatSlotsThen {
            first_operator,
            left_slot,
            right_slot,
            ..
        } => create_slot_step(
            first_operator,
            find_slots([
                find_left_slot(step_items.get(step_index + 1)?)?,
                left_slot,
                right_slot,
            ])?,
        ),
        RunInstruction::ArithmeticTwice {
            first_operator,
            left_slot,
            first_number,
            ..
        } => {
            let middle_slot = find_left_slot(step_items.get(step_index + 1)?)?;
            create_constant_step(
                first_operator,
                find_slots([middle_slot, left_slot])?,
                first_number,
            )?
        }
        RunInstruction::AddTwiceTo {
            left_slot,
            target_slot,
            first_number,
            second_number,
        } => {
            let [target_slot, left_slot] = find_slots([target_slot, left_slot])?;
            NumberStep::AddTwiceTo {
                target_slot,
                left_slot,
                first_number,
                second_number,
            }
        }
        RunInstruction::DivideNumber {
            target_slot,
            left_slot,
            divisor_number,
            divisor_magic,
        } => {
            let [target_slot, left_slot] = find_slots([target_slot, left_slot])?;
            NumberStep::DivideNumber {
                target_slot,
                left_slot,
                divisor_number,
                divisor_magic,
            }
        }
        // An `if` on a remainder that nothing else reads.
        RunInstruction::ModuloCompareJump {
            left_slot,
            divisor_number,
            divisor_magic,
            jump_mask,
            right_number,
            target_index,
            keeps_remainder: false,
            ..
        } if matches!(jump_mask & 0b111, 0b010 | 0b101)
            && target_index as usize > step_index
            && let Ok(right_number) = u8::try_from(right_number) =>
        {
            let (taken_index, other_index) = (find_index(target_index), next_index + 1);
            let (equal_index, other_index) = match jump_mask & 0b111 {
                0b010 => (taken_index, other_index),
                _ => (other_index, taken_index),
            };
            NumberStep::JumpEqualRemainder {
                right_number,
                left_slot: find_slots([left_slot])?[0],
                divisor_number,
                divisor_magic,
                equal_index,
                other_index,
            }
        }
        // Those that join it with what is after it: that stays there, and
        // a remainder written to a temporary value is read by nothing else.
        RunInstruction::ModuloNumber {
            target_slot,
            left_slot,
            divisor_number,
            divisor_magic,
        }
        | RunInstruction::ModuloCompareJump {
            target_slot,
            left_slot,
            divisor_number,
            divisor_magic,
            ..
        }
        | RunInstruction::ModuloTwiceJump {
            target_slot,
            left_slot,
            divisor_number,
            divisor_magic,
            ..
        }
        | RunInstruction::ModuloCopyJump {
            target_slot,
            left_slot,
            divisor_number,
            divisor_magic,
            ..
        } => {
            let [target_slot, left_slot] = find_slots([target_slot, left_slot])?;
            NumberStep::ModuloNumber {
                target_slot,
                left_slot,
                divisor_number,
                divisor_magic,
            }
        }
        RunInstruction::AddChain {
            target_slot,
            slot_items,
            slot_count,
            ..
        } => NumberStep::AddChain {
            target_slot: find_slots([target_slot])?[0],
            slot_count,
            slot_items: find_slots(slot_items)?,
        },
        RunInstruction::AddTwice {
            first_slot,
            first_number,
            second_slot,
            second_number,
        } => {
            let [first_slot, second_slot] = find_slots([first_slot, second_slot])?;
            NumberStep::AddTwice {
                first_slot,
                second_slot,
                first_number,
                second_number,
                next_index: next_index.wrapping_add(1),
            }
        }
        // The two additions, then the loop's test as a step of its own.
        RunInstruction::AddTwiceLoop {
            first_slot,
            first_number,
            second_slot,
            second_number,
            end_index,
            ..
        } => {
            let [first_slot, second_slot] = find_slots([first_slot, second_slot])?;
            NumberStep::AddTwice {
                first_slot,
                second_slot,
                first_number,
                second_number,
                next_index: find_index(end_index - 1),
            }
        }
        RunInstruction::StepAlone {
            step_direction,
            variable_slot,
        } => NumberStep::StepSlot {
            variable_slot: find_slots([variable_slot])?[0],
            added_number: match step_direction {
                StepDirection::StepUp => 1,
                StepDirection::StepDown => -1,
            },
        },
        RunInstruction::CompareSlotsInto {
            true_mask,
            target_slot,
            left_slot,
            right_slot,
            ..
        } => {
            let [target_slot, left_slot, right_slot] =
                find_slots([target_slot, left_slot, right_slot])?;
            NumberStep::CompareInto {
                true_mask,
                target_slot,
                left_slot,
                right_slot,
            }
        }
        RunInstruction::CompareNumberInto {
            true_mask,
            target_slot,
            left_slot,
            right_number,
            ..
        } => {
            let [target_slot, left_slot] = find_slots([target_slot, left_slot])?;
            NumberStep::CompareNumberInto {
                true_mask,
                target_slot,
                left_slot,
                right_number,
            }
        }
        RunInstruction::CopyNumber {
            target_slot,
            copied_number,
            next_index,
        } if next_index as usize > step_index => {
            let [target_slot] = find_slots([target_slot])?;
            let compare_index = find_index(next_index);
            // Only a copy looks at the step after it: no step looks far.
            match step_items.get(next_index as usize) {
                Some(
                    RunInstruction::JumpCompareSlots { .. }
                    | RunInstruction::JumpLoopEnd { .. }
                    | RunInstruction::EnterLoop { .. },
                ) if let Some(NumberStep::JumpEqualSlot {
                    left_slot,
                    right_slot,
                    equal_index,
                    other_index,
                    ..
                }) = find_number_step(step_items, next_index as usize, first_index)
                    && ![left_slot, right_slot].contains(&target_slot)
                    && equal_index > compare_index
                    && other_index > compare_index =>
                {
                    NumberStep::CopyThenJumpEqual {
                        target_slot,
                        left_slot,
                        right_slot,
                        copied_number,
                        equal_index,
                        other_index,
                    }
                }
                _ => NumberStep::CopyNumber {
                    target_slot,
                    next_index: compare_index,
                    copied_number,
                },
            }
        }
        RunInstruction::CopySlot {
            target_slot,
            source_slot,
        } => {
            let [target_slot, source_slot] = find_slots([target_slot, source_slot])?;
            if let Some(changed_step) =
                find_changed_copy(step_items, step_index, (target_slot, source_slot))
            {
                return Some(changed_step);
            }
            NumberStep::CopySlot {
                target_slot,
                source_slot,
                next_index,
            }
        }
        RunInstruction::CopySlotJump {
            target_slot,
            source_slot,
            target_index,
        } if target_index as usize > step_index => {
            let [target_slot, source_slot] = find_slots([target_slot, source_slot])?;
            NumberStep::CopySlot {
                target_slot,
                source_slot,
                next_index: find_index(target_index),
            }
        }
        RunInstruction::CopyTwoSlots {
            first_target,
            first_source,
            second_target,
            second_source,
        } => {
            let [first_target, first_source, second_target, second_source] =
                find_slots([first_target, first_source, second_target, second_source])?;
            NumberStep::CopyTwoSlots {
                first_target,
                first_source,
                second_target,
                second_source,
            }
        }
        RunInstruction::JumpAlways { target_index }
        | RunInstruction::JumpThenTurn { target_index } => NumberStep::GoTo {
            next_index: find_index(target_index),
        },
        RunInstruction::WalkNext {
            list_slot,
            value_slot,
            key_slot,
            target_index,
            ..
        } => {
            // The place to look at next is in the slot after the array's.
            let [list_slot, _, value_slot] =
                find_slots([list_slot, list_slot.checked_add(1)?, value_slot])?;
            NumberStep::WalkNext {
                list_slot,
                value_slot,
                key_slot: if key_slot == NO_RESULT_SLOT {
                    NO_READ_SLOT
                } else {
                    find_slots([key_slot]).filter(|&[key_slot]| key_slot != NO_READ_SLOT)?[0]
                },
                body_index: find_index(target_index),
            }
        }
        #[cfg(not(nphp_runtime))]
        RunInstruction::WalkShared {
            list_slot,
            walked_slot,
            value_slot,
            key_slot: NO_RESULT_SLOT,
            target_index,
            ..
        } => {
            // The loop's record is in the slot after the list's.
            let [list_slot, _, walked_slot, value_slot] = find_slots([
                list_slot,
                list_slot.checked_add(1)?,
                walked_slot,
                value_slot,
            ])?;
            NumberStep::WalkShared {
                list_slot,
                walked_slot,
                value_slot,
                body_index: find_index(target_index),
            }
        }
        #[cfg(not(nphp_runtime))]
        RunInstruction::TurnPlainWalk {
            list_slot,
            walked_slot,
            plain_slot,
            target_index,
            ..
        } => {
            let [list_slot, walked_slot, plain_slot] =
                find_slots([list_slot, walked_slot, plain_slot])?;
            NumberStep::TurnPlainWalk {
                list_slot,
                walked_slot,
                plain_slot,
                body_index: find_index(target_index),
            }
        }
        #[cfg(not(nphp_runtime))]
        RunInstruction::ChangeShared {
            arithmetic_operator,
            shared_slot,
            right_slot,
            right_number,
            given_slot,
            after_index,
            ..
        } => NumberStep::ChangeShared {
            arithmetic_operator,
            given_slot: if given_slot == NO_RESULT_SLOT {
                NO_READ_SLOT
            } else {
                find_slots([given_slot]).filter(|&[given_slot]| given_slot != NO_READ_SLOT)?[0]
            },
            shared_slot: find_slots([shared_slot])?[0],
            right_slot: if right_slot == NO_RESULT_SLOT {
                NO_READ_SLOT
            } else {
                find_slots([right_slot]).filter(|&[right_slot]| right_slot != NO_READ_SLOT)?[0]
            },
            after_index: find_index(after_index),
            right_number,
        },
        #[cfg(not(nphp_runtime))]
        RunInstruction::GeneralStep(CodeInstruction::ReadShared {
            target_slot,
            variable_slot,
            ..
        }) => {
            let [target_slot, shared_slot] = find_slots([target_slot, variable_slot])?;
            NumberStep::ReadShared {
                target_slot,
                shared_slot,
            }
        }
        #[cfg(not(nphp_runtime))]
        RunInstruction::GeneralStep(CodeInstruction::WriteShared {
            variable_slot,
            source_operand: ValueOperand::SlotValue(source_slot),
        }) => {
            let [shared_slot, source_slot] = find_slots([variable_slot, source_slot])?;
            NumberStep::WriteShared {
                shared_slot,
                source_slot,
            }
        }
        #[cfg(not(nphp_runtime))]
        RunInstruction::GeneralStep(CodeInstruction::JumpUnlessClosure {
            checked_slot,
            function_index,
            is_named,
            target_index,
        })
        | RunInstruction::LookThenTurn {
            checked_slot,
            function_index,
            is_named,
            target_index,
        } if target_index as usize > step_index => NumberStep::LookClosure {
            checked_slot: find_slots([checked_slot])?[0],
            is_named,
            function_index,
            other_index: find_index(target_index),
        },
        #[cfg(not(nphp_runtime))]
        RunInstruction::GeneralStep(CodeInstruction::UseClosure {
            target_slot,
            closure_step,
        }) => {
            let target_slot = find_slots([target_slot])?[0];
            match closure_step {
                ClosureStep::CopyTaken {
                    closure_slot,
                    value_index,
                } => NumberStep::CopyTaken {
                    target_slot,
                    closure_slot: find_slots([closure_slot])?[0],
                    value_index: u16::try_from(value_index).ok()?,
                },
                ClosureStep::CreateClosure {
                    function_index,
                    first_slot,
                    value_count,
                    is_arriving: false,
                } => NumberStep::CreateClosure {
                    target_slot,
                    first_slot: find_slots([first_slot])?[0],
                    value_count: u16::try_from(value_count).ok()?,
                    function_index,
                },
                ClosureStep::NameFunction { function_index } => NumberStep::NameFunction {
                    target_slot,
                    function_index,
                },
                ClosureStep::CopyIfSet { source_slot } => NumberStep::CopyIfSet {
                    target_slot,
                    source_slot: find_slots([source_slot])?[0],
                },
                _ => return None,
            }
        }
        RunInstruction::SkipStep => NumberStep::GoTo { next_index },
        RunInstruction::JumpIfBelow {
            variable_slot,
            limit_value,
            target_index,
        } => NumberStep::JumpBelowNumber {
            left_slot: find_slots([variable_slot])?[0],
            // It may be either: the instruction doesn't say.
            is_shifted: true,
            below_index: find_index(target_index),
            other_index: next_index,
            right_number: limit_value,
        },
        RunInstruction::JumpCompareNumber {
            comparison_operator,
            jump_mask,
            variable_slot,
            right_number,
            target_index,
            ..
        } => create_number_jump(
            (
                jump_mask,
                matches!(
                    comparison_operator,
                    ComparisonOperator::IsIdentical | ComparisonOperator::NotIdentical
                ),
            ),
            find_slots([variable_slot])?[0],
            right_number,
            [find_index(target_index), next_index],
        )?,
        RunInstruction::JumpCompareSlots {
            comparison_operator,
            jump_mask,
            left_slot,
            right_slot,
            target_index,
            ..
        } => create_value_jump(
            CompareTest {
                comparison_operator,
                jump_mask,
            },
            left_slot,
            ComparedValue::SlotValue(right_slot),
            [find_index(target_index), next_index],
        )?,
        RunInstruction::EnterLoop {
            compare_test,
            left_slot,
            right_value,
            test_index,
        } => create_value_jump(
            compare_test,
            left_slot,
            right_value,
            [next_index, find_index(test_index + 1)],
        )?,
        // What the `if` or its `else` does runs as steps of its own.
        RunInstruction::JumpLoopEnd {
            compare_test,
            is_turning: false,
            left_slot,
            right_value,
            then_step,
            else_step,
            else_index,
            loop_end_index,
        } => create_value_jump(
            compare_test,
            left_slot,
            right_value,
            [
                find_index(match else_step {
                    SmallStep::NoStep => loop_end_index,
                    _ => else_index,
                }),
                match then_step {
                    SmallStep::NoStep => find_index(loop_end_index),
                    _ => next_index,
                },
            ],
        )?,
        RunInstruction::IncrementJumpIfBelow {
            variable_slot,
            limit_value,
            target_index,
            compare_index,
            ..
        } => NumberStep::TurnBelowNumber {
            variable_slot: find_slots([variable_slot])?[0],
            turn_index: find_index(target_index),
            end_index: find_index(compare_index + 1),
            limit_value,
        },
        RunInstruction::IncrementJumpSlots {
            variable_slot,
            limit_slot,
            target_index,
            compare_index,
            ..
        } if variable_slot != limit_slot => {
            let [variable_slot, limit_slot] = find_slots([variable_slot, limit_slot])?;
            NumberStep::TurnBelowSlot {
                variable_slot,
                limit_slot,
                turn_index: find_index(target_index),
                end_index: find_index(compare_index + 1),
            }
        }
        RunInstruction::StepThenLoop {
            step_slot,
            variable_slot,
            limit_value,
            target_index,
            compare_index,
            ..
        } if step_slot != variable_slot => {
            let [step_slot, variable_slot] = find_slots([step_slot, variable_slot])?;
            NumberStep::StepThenTurn {
                step_slot,
                variable_slot,
                turn_index: find_index(target_index),
                end_index: find_index(compare_index + 1),
                limit_value,
            }
        }
        _ => return None,
    })
}

/// How many jumps to a jump [`skip_jumps`] follows: a script can write a
/// ring of them.
const FOLLOWED_JUMPS: usize = 4;

/// One step in this many joined with the next, or a jump saved, makes the
/// loop that has the joined steps the faster one.
#[cfg(not(nphp_runtime))]
const JOINED_STEP_SHARE: usize = 8;

/// One step on a closure in this many makes the loop that has code for them
/// the faster one: in a longer loop with few of them they run out of the
/// loop ([`run_closure_aside`]), and the other steps take no longer.
#[cfg(not(nphp_runtime))]
const CLOSURE_STEP_SHARE: usize = 64;

/// The loop of numbers is there three times. The one with few steps keeps
/// all it needs in the processor's registers; the wide one has the steps on
/// other values too, and those that join two ([`join_number_steps`]), at a
/// few instructions more for each step. The third has the steps on closures
/// as well: with them in the wide one, the processor's registers were given
/// out in another way there, and every script took up to a tenth longer.
/// Gives the loop a program runs in, with its steps as that loop has them.
#[cfg(not(nphp_runtime))]
fn choose_loop(
    mut number_steps: Box<[NumberStep]>,
    step_items: &[RunInstruction],
    constant_values: &[ScriptValue],
) -> (StepLoop, Box<[NumberStep]>) {
    let closure_count = number_steps
        .iter()
        .filter(|number_step| is_closure_step(number_step))
        .count();
    if closure_count != 0 && CLOSURE_STEP_SHARE * closure_count >= number_steps.len() {
        let mut joined_steps = join_number_steps(number_steps, constant_values);
        // From the first on: the step after one is still as it was made.
        for step_index in 0..joined_steps.len() {
            if let Some(joined_step) = join_slot_ends(&joined_steps, step_index)
                .or_else(|| join_taken_copy(&joined_steps, step_index))
            {
                joined_steps[step_index] = joined_step;
            }
        }
        return (StepLoop::ClosureLoop, joined_steps);
    }
    for number_step in &mut number_steps {
        if closure_count != 0 && is_closure_step(number_step) {
            *number_step = NumberStep::RunAside;
        }
        replace_shared_steps(number_step);
    }
    let joined_steps = join_number_steps(number_steps.clone(), constant_values);
    // The piece for `eval` has the wide one alone, which holds less.
    if cfg!(nphp_runtime) {
        return (StepLoop::WideLoop, joined_steps);
    }
    let joined_count = joined_steps
        .iter()
        .zip(&number_steps)
        .filter(|(joined_step, number_step)| joined_step != number_step)
        .count();
    let is_wide = JOINED_STEP_SHARE * joined_count >= number_steps.len()
        || number_steps
            .iter()
            .zip(step_items)
            .any(|(number_step, run_instruction)| {
                is_wide_step(number_step) && !is_either_step(run_instruction)
            });
    if is_wide || has_counted_truths(&number_steps) {
        #[cfg(not(nphp_runtime))]
        let joined_steps = shorten_joins(joined_steps, step_items, constant_values);
        return (StepLoop::WideLoop, joined_steps);
    }
    for number_step in &mut number_steps {
        if is_wide_step(number_step) && !matches!(number_step, NumberStep::JoinParts { .. }) {
            *number_step = NumberStep::RunAside;
        }
    }
    (StepLoop::FewSteps, number_steps)
}

/// The steps of the wide loop that join strings, those there is a shorter
/// way for made it. Every index stays what it was, and so does the step
/// after one that does the work of two.
#[cfg(not(nphp_runtime))]
fn shorten_joins(
    mut number_steps: Box<[NumberStep]>,
    step_items: &[RunInstruction],
    constant_values: &[ScriptValue],
) -> Box<[NumberStep]> {
    // A text written in the script, then a variable.
    let find_text_number = |part_items: &[PartOperand]| {
        let &[text_part, number_part] = part_items else {
            return None;
        };
        if text_part.find_slot().is_some() {
            return None;
        }
        let Some(ScriptValue::TextString(step_text)) =
            constant_values.get(text_part.find_constant_index())
        else {
            return None;
        };
        let packed_text = TinyText::pack_text(step_text.find_bytes())?;
        let [number_slot] = find_slots([number_part.find_slot()?])?;
        Some((packed_text, number_slot))
    };
    for step_index in 0..number_steps.len() {
        let next_step = number_steps.get(step_index + 1);
        let shorter_step = match number_steps[step_index] {
            NumberStep::JoinParts {
                part_count: 2,
                step_count: 1,
                target_slot,
                ref part_items,
            } => find_text_number(&part_items[..2]).map(|(packed_text, number_slot)| {
                NumberStep::JoinTextNumber {
                    target_slot,
                    number_slot,
                    packed_text,
                }
            }),
            NumberStep::JoinComparedParts {
                part_count: 2,
                target_slot: joined_slot,
                ref part_items,
            } => match (find_text_number(&part_items[..2]), next_step) {
                (
                    Some((packed_text, number_slot)),
                    Some(&NumberStep::CompareInto {
                        true_mask,
                        target_slot,
                        left_slot,
                        right_slot,
                    }),
                ) => Some(NumberStep::CompareTextNumber {
                    is_identical: true_mask & 0b010 != 0,
                    target_slot,
                    compared_slot: if left_slot == joined_slot {
                        right_slot
                    } else {
                        left_slot
                    },
                    number_slot,
                    packed_text,
                }),
                _ => None,
            },
            NumberStep::RunAside
                if matches!(
                    step_items.get(step_index),
                    Some(RunInstruction::JoinParts { .. })
                ) =>
            {
                Some(NumberStep::JoinManyParts)
            }
            NumberStep::CastSlot {
                cast_kind: CastKind::JoinedPart,
                target_slot,
                source_slot,
            } if target_slot == source_slot => Some(NumberStep::CheckPart {
                part_slot: source_slot,
            }),
            _ => None,
        };
        if let Some(shorter_step) = shorter_step {
            number_steps[step_index] = shorter_step;
        }
    }
    number_steps
}

/// Whether a step calculates with what the comparison just before it gave:
/// only the wide loop reads a boolean as 1 or 0.
#[cfg(not(nphp_runtime))]
fn has_counted_truths(number_steps: &[NumberStep]) -> bool {
    number_steps.array_windows().any(|[first_step, next_step]| {
        let (NumberStep::CompareNumberInto {
            target_slot: truth_slot,
            ..
        }
        | NumberStep::CompareInto {
            target_slot: truth_slot,
            ..
        }) = first_step
        else {
            return false;
        };
        match next_step {
            NumberStep::AddSlots {
                left_slot,
                right_slot,
                ..
            }
            | NumberStep::SubtractSlots {
                left_slot,
                right_slot,
                ..
            }
            | NumberStep::MultiplySlots {
                left_slot,
                right_slot,
                ..
            } => left_slot == truth_slot || right_slot == truth_slot,
            NumberStep::AddNumber { left_slot, .. }
            | NumberStep::MultiplyNumber { left_slot, .. } => left_slot == truth_slot,
            NumberStep::ComputeTurned { right_slot, .. } => right_slot == truth_slot,
            _ => false,
        }
    })
}

/// Whether a step the wide loop has code for runs well enough outside the
/// other one ([`run_aside_step`]).
fn is_either_step(run_instruction: &RunInstruction) -> bool {
    matches!(
        run_instruction,
        RunInstruction::JoinTextSlot { .. }
            | RunInstruction::JumpCompareText { .. }
            | RunInstruction::NotSlot { .. }
    )
}

/// Whether a step adds one to `$key` and comes back to the step at
/// `turn_start` while the key is below a limit that the turn doesn't
/// change: a number, or another variable.
fn is_turn_step(turn_step: Option<&NumberStep>, turn_start: usize, key_slot: StepSlot) -> bool {
    match turn_step {
        Some(&NumberStep::TurnBelowNumber {
            variable_slot,
            turn_index,
            ..
        }) => variable_slot == key_slot && turn_index as usize == turn_start,
        Some(&NumberStep::TurnBelowSlot {
            variable_slot,
            limit_slot,
            turn_index,
            ..
        }) => {
            variable_slot == key_slot && limit_slot != key_slot && turn_index as usize == turn_start
        }
        _ => false,
    }
}

/// The limit of the step that ends a loop's turn ([`is_turn_step`]), and
/// the index after the loop: `None` when the limit is no whole number, or
/// the step another one.
#[inline(always)]
fn read_turn_limit<'run>(
    turn_place: StepPlace<'run>,
    slot_cells: &[ScriptValue],
) -> Option<(i64, StepPlace<'run>)> {
    let (limit_value, end_index) = match *turn_place.read_step() {
        NumberStep::TurnBelowNumber {
            limit_value,
            end_index,
            ..
        } => (limit_value, end_index),
        NumberStep::TurnBelowSlot {
            limit_slot,
            end_index,
            ..
        } => match slot_cells.get(usize::from(limit_slot)) {
            Some(&ScriptValue::IntegerNumber(limit_value)) => (limit_value, end_index),
            _ => return None,
        },
        _ => return None,
    };
    // Safety: one of that step's.
    Some((limit_value, unsafe { turn_place.find_jump(end_index) }))
}

/// Whether only the loop with closures has a step, among those of one
/// [`RunInstruction`].
#[cfg(not(nphp_runtime))]
fn is_closure_step(number_step: &NumberStep) -> bool {
    matches!(
        number_step,
        NumberStep::LookClosure { .. }
            | NumberStep::CopyTaken { .. }
            | NumberStep::CreateClosure { .. }
            | NumberStep::NameFunction { .. }
            | NumberStep::CopyIfSet { .. }
    )
}

/// A step on any values that only the loop with closures has, for a program
/// with no closure: done by the code of its instruction.
#[cfg(not(nphp_runtime))]
fn replace_shared_steps(number_step: &mut NumberStep) {
    match number_step {
        NumberStep::MoveSlot { .. } => *number_step = NumberStep::RunItem,
        NumberStep::ChangeShared { given_slot, .. } if *given_slot != NO_READ_SLOT => {
            *number_step = NumberStep::RunAside;
        }
        _ => {}
    }
}

/// Whether only the wide loops have a step, among those of one
/// [`RunInstruction`].
fn is_wide_step(number_step: &NumberStep) -> bool {
    #[cfg(not(nphp_runtime))]
    if let NumberStep::WalkShared { .. }
    | NumberStep::TurnPlainWalk { .. }
    | NumberStep::ChangeShared { .. }
    | NumberStep::ReadShared { .. }
    | NumberStep::WriteShared { .. }
    | NumberStep::RefillTable { .. }
    | NumberStep::PushSlots { .. }
    | NumberStep::PopSlot { .. }
    | NumberStep::TakeInner { .. }
    | NumberStep::AddPlace { .. }
    | NumberStep::NameType { .. }
    | NumberStep::ChooseTypeThenAdd { .. }
    | NumberStep::ReadConstantByte { .. } = number_step
    {
        return true;
    }
    matches!(
        number_step,
        NumberStep::CompareText
            | NumberStep::RunItem
            | NumberStep::RefillArray { .. }
            | NumberStep::CopyChanged { .. }
            | NumberStep::FillPlace { .. }
            | NumberStep::AppendSlot { .. }
            | NumberStep::RandomThenAppend { .. }
            | NumberStep::WalkNext { .. }
            | NumberStep::WalkTurns { .. }
            | NumberStep::WalkThenJumpEqual { .. }
            | NumberStep::AddWalkJumpEqual { .. }
            | NumberStep::StartWalk { .. }
            | NumberStep::UsePointer { .. }
            | NumberStep::IdenticalConstant { .. }
            | NumberStep::AddIdentical { .. }
            | NumberStep::ReadKnownItem { .. }
            | NumberStep::WriteKnownItem { .. }
            | NumberStep::ReadPathItem { .. }
            | NumberStep::ChangePathItem { .. }
            | NumberStep::WriteSlotItem { .. }
            | NumberStep::WriteNumberItem { .. }
            | NumberStep::ReadSlotItem { .. }
            | NumberStep::CountSlot { .. }
            | NumberStep::CountMoved { .. }
            | NumberStep::CountCached { .. }
            | NumberStep::TakeDefault { .. }
            | NumberStep::CastToList { .. }
            | NumberStep::PathKey { .. }
            | NumberStep::CopyWholePast { .. }
            | NumberStep::NotSlot { .. }
            | NumberStep::JoinParts { .. }
            | NumberStep::JoinKeyParts { .. }
            | NumberStep::JoinComparedParts { .. }
            | NumberStep::AppendPart { .. }
            | NumberStep::TakeConstant { .. }
            | NumberStep::TakeCached { .. }
            | NumberStep::ReadCharacter { .. }
            | NumberStep::JumpEqualCharacter { .. }
            | NumberStep::ComputeTurned { .. }
            | NumberStep::OrderSlots { .. }
            | NumberStep::CastSlot { .. }
            | NumberStep::TestType { .. }
            | NumberStep::JumpType { .. }
            | NumberStep::UnsetSlot { .. }
            | NumberStep::JumpPresent { .. }
            | NumberStep::JumpTrue { .. }
            | NumberStep::CopyIfTrue { .. }
    )
}

/// Joins steps that come one after the other in one, where there is one
/// for them. Every index stays what it was: the second step stays too.
fn join_number_steps(
    mut number_steps: Box<[NumberStep]>,
    constant_values: &[ScriptValue],
) -> Box<[NumberStep]> {
    for step_index in 0..number_steps.len() {
        skip_jumps(&mut number_steps, step_index, constant_values);
    }
    // From the first on: the step after one is still as it was made.
    for step_index in 0..number_steps.len() {
        if let Some(joined_step) = join_step_pair(&number_steps, step_index) {
            number_steps[step_index] = joined_step;
        }
    }
    // What is made of joined steps, once those are made.
    for step_index in 0..number_steps.len() {
        if let Some(chosen_step) = join_choice(&number_steps, step_index) {
            number_steps[step_index] = chosen_step;
        }
        if let Some(found_total) = find_added_total(&number_steps, step_index)
            && let NumberStep::WalkThenJumpEqual { total_slot, .. } = &mut number_steps[step_index]
        {
            *total_slot = found_total;
        }
        if let Some(found_index) = find_whole_walk(&number_steps, step_index)
            && let NumberStep::StartWalk { whole_index, .. } = &mut number_steps[step_index]
        {
            *whole_index = found_index;
        }
    }
    number_steps
}

/// How many of the types' numbers [`NumberStep::JumpType`] has a place for:
/// all but a closure's, the highest.
const TOLD_TYPE_COUNT: usize = 8;

/// Tests of a type that nothing but their jump reads, one after the other on
/// one value (`if (is_int($value)) ... elseif (is_string($value))`), are one
/// look at its type: each goes for every type right to where the last of them
/// would.
#[cfg(not(nphp_runtime))]
fn join_type_tests(number_steps: &mut [NumberStep], is_lone_test: impl Fn(usize) -> bool) {
    use crate::script_value::type_bits::{MISSING_BIT, SHARED_BIT, TEXT_BIT};
    // Where a value of a type goes from a test, when its type says it.
    let find_next = |number_step: &NumberStep, type_index: usize| match *number_step {
        NumberStep::JumpType {
            accepted_types,
            source_slot,
            true_index,
            false_index,
            ..
        } => {
            let type_bit = 1 << type_index;
            let is_told = type_bit & (MISSING_BIT | SHARED_BIT) == 0
                && (type_bit != TEXT_BIT || accepted_types & READS_TEXT_BIT == 0);
            is_told.then_some((
                source_slot,
                match accepted_types & type_bit != 0 {
                    true => true_index as usize,
                    false => false_index as usize,
                },
            ))
        }
        _ => None,
    };
    for step_index in 0..number_steps.len() {
        if !matches!(number_steps[step_index], NumberStep::JumpType { .. })
            || !is_lone_test(step_index)
        {
            continue;
        }
        let type_offsets = core::array::from_fn(|type_index| {
            let Some((tested_slot, mut next_index)) =
                find_next(&number_steps[step_index], type_index)
            else {
                return 0;
            };
            while is_lone_test(next_index)
                && let Some((source_slot, further_index)) = number_steps
                    .get(next_index)
                    .and_then(|number_step| find_next(number_step, type_index))
                && source_slot == tested_slot
                && further_index > next_index
            {
                next_index = further_index;
            }
            // Past the steps there is nothing to go to: the test itself then
            // leaves the loop, by its jump.
            if next_index >= number_steps.len() {
                return 0;
            }
            next_index
                .checked_sub(step_index)
                .and_then(|step_count| u8::try_from(step_count).ok())
                .unwrap_or(0)
        });
        if let NumberStep::JumpType {
            type_offsets: told_offsets,
            ..
        } = &mut number_steps[step_index]
        {
            *told_offsets = type_offsets;
        }
    }
    for step_index in 0..number_steps.len() {
        if is_lone_test(step_index)
            && let Some(joined_step) = join_type_choice(number_steps, step_index)
        {
            number_steps[step_index] = joined_step;
        }
    }
}

/// The [`NumberStep::ChooseTypeThenAdd`] that starts at a test of a type
/// which only its jump reads.
#[cfg(not(nphp_runtime))]
fn join_type_choice(number_steps: &[NumberStep], step_index: usize) -> Option<NumberStep> {
    let NumberStep::JumpType {
        cast_kind,
        accepted_types,
        source_slot,
        true_index,
        false_index,
        ..
    } = *number_steps.get(step_index)?
    else {
        return None;
    };
    // Further on only: a step back looks at the time.
    let read_copy = |copy_index: u32| match number_steps.get(copy_index as usize) {
        Some(&NumberStep::CopyNumberThenAdd {
            first_target,
            second_target,
            second_left,
            add_index,
            copied_number,
        }) if copy_index as usize > step_index && add_index > copy_index => Some((
            i8::try_from(copied_number).ok()?,
            (first_target, second_target, second_left, add_index),
        )),
        _ => None,
    };
    let (true_number, true_place) = read_copy(true_index)?;
    let (false_number, false_place) = read_copy(false_index)?;
    let (first_target, second_target, second_left, add_index) =
        (true_place == false_place).then_some(true_place)?;
    Some(NumberStep::ChooseTypeThenAdd {
        cast_kind,
        true_number,
        false_number,
        accepted_types,
        source_slot,
        first_target,
        second_target,
        second_left,
        add_index,
    })
}

/// The [`NumberStep::ChooseThenAdd`] that starts at a step.
fn join_choice(number_steps: &[NumberStep], step_index: usize) -> Option<NumberStep> {
    let NumberStep::JumpBelowSlot {
        left_slot,
        right_slot,
        below_index,
        other_index,
    } = *number_steps.get(step_index)?
    else {
        return None;
    };
    // Further on only: a step back looks at the time.
    let read_copy = |copy_index: u32| match number_steps.get(copy_index as usize) {
        Some(&NumberStep::CopyThenAdd {
            first_target,
            source_slot,
            second_target,
            second_left,
            add_index,
        }) if copy_index as usize > step_index && add_index > copy_index => Some((
            source_slot,
            (first_target, second_target, second_left, add_index),
        )),
        _ => None,
    };
    let (below_source, below_place) = read_copy(below_index)?;
    let (other_source, other_place) = read_copy(other_index)?;
    let (first_target, second_target, second_left, add_index) =
        (below_place == other_place).then_some(below_place)?;
    Some(NumberStep::ChooseThenAdd {
        left_slot,
        right_slot,
        below_source,
        other_source,
        first_target,
        second_target,
        second_left,
        add_index,
    })
}

/// The total of a loop whose [`NumberStep::WalkThenJumpEqual`] is at
/// `step_index`, where a turn with another key is `$total += $value` and
/// nothing else: the step it goes on at is the sum joined with the walk to
/// the next element ([`NumberStep::AddWalkJumpEqual`]), which does the
/// same as this one and comes back to itself. The total is none of the
/// slots the walk writes.
fn find_added_total(number_steps: &[NumberStep], step_index: usize) -> Option<StepSlot> {
    let NumberStep::WalkThenJumpEqual {
        ends_walk,
        list_slot,
        value_slot,
        key_slot,
        compared_key,
        equal_index,
        other_index,
        ..
    } = *number_steps.get(step_index)?
    else {
        return None;
    };
    let NumberStep::AddWalkJumpEqual {
        ends_walk: added_ends,
        target_slot,
        added_slot,
        list_slot: added_list,
        value_slot: added_value,
        key_slot: added_key,
        compared_key: added_compared,
        equal_index: added_equal,
        other_index: added_other,
    } = *number_steps.get(other_index as usize)?
    else {
        return None;
    };
    let is_added = added_ends == ends_walk
        && [added_equal, added_other] == [equal_index, other_index]
        && added_compared == compared_key
        && [added_list, added_value, added_key] == [list_slot, value_slot, key_slot]
        && added_slot == value_slot
        && ![value_slot, key_slot, list_slot, list_slot.find_next()].contains(&target_slot);
    is_added.then_some(target_slot)
}

/// Where the [`NumberStep::AddWalkJumpEqual`] of the loop a
/// [`NumberStep::StartWalk`] at `step_index` starts is, for a loop that is
/// `foreach ($source as $key => $value) { if ($key === <compared>) { ... }
/// $total += $value; }` whose turns with another key do nothing else
/// ([`find_added_total`]), and that lets go of the array at its end; the
/// total is none of the slots the loop writes.
fn find_whole_walk(number_steps: &[NumberStep], step_index: usize) -> Option<u32> {
    let NumberStep::StartWalk {
        list_slot,
        source_slot,
        next_index,
        ..
    } = *number_steps.get(step_index)?
    else {
        return None;
    };
    let total_slot = find_added_total(number_steps, next_index as usize)?;
    let NumberStep::WalkThenJumpEqual {
        ends_walk: true,
        list_slot: walked_slot,
        value_slot,
        key_slot,
        other_index,
        ..
    } = *number_steps.get(next_index as usize)?
    else {
        return None;
    };
    let list_slots = [list_slot, list_slot.find_next()];
    let is_whole = other_index != 0
        && walked_slot == list_slot
        && value_slot != key_slot
        && total_slot != source_slot
        && !list_slots.contains(&value_slot)
        && !list_slots.contains(&key_slot);
    is_whole.then_some(other_index)
}

/// A step that writes an element with the read of that very element
/// after it (`$items[$key] = $value;` then `$items[$key]`): the write as
/// it is, with where the read puts what it finds. `None` where the step
/// after reads anything else, or where what the read gives could be
/// another value than the one written: the array itself stored in it, or
/// a target that is one of the write's slots.
fn join_written_read(number_steps: &[NumberStep], step_index: usize) -> Option<NumberStep> {
    let mut written_step = *number_steps.get(step_index)?;
    let (container_slot, stored_operand, key_count) = match written_step {
        NumberStep::WriteKnownItem {
            container_slot,
            stored_operand,
            ..
        }
        | NumberStep::WriteSlotItem {
            container_slot,
            stored_operand,
            ..
        }
        | NumberStep::WriteNumberItem {
            container_slot,
            stored_operand,
            ..
        } => (container_slot, stored_operand, 0),
        NumberStep::ChangePathItem {
            key_count,
            container_slot,
            path_action: PathAction::StoreValue,
            stored_operand,
            ..
        } => (container_slot, stored_operand, usize::from(key_count)),
        _ => return None,
    };
    let read_index = step_index + 1 + key_count;
    let (found_target, found_kind) = match (written_step, *number_steps.get(read_index)?) {
        (
            NumberStep::WriteKnownItem { known_key, .. },
            NumberStep::ReadKnownItem {
                read_kind,
                target_slot,
                container_slot: read_container,
                known_key: read_key,
            },
        ) if read_container == container_slot && read_key == known_key => (target_slot, read_kind),
        (
            NumberStep::WriteSlotItem { key_slot, .. },
            NumberStep::ReadSlotItem {
                read_kind,
                target_slot,
                container_slot: read_container,
                key_slot: read_key,
            },
        ) if read_container == container_slot
            && read_key == key_slot
            && target_slot != key_slot =>
        {
            (target_slot, read_kind)
        }
        (
            NumberStep::ChangePathItem { .. },
            NumberStep::ReadPathItem {
                read_kind,
                key_count: read_count,
                target_slot,
                container_slot: read_container,
                ..
            },
        ) if read_container == container_slot && usize::from(read_count) == key_count => {
            let written_keys = number_steps.get(step_index + 1..read_index)?;
            let read_keys = number_steps.get(read_index + 1..read_index + 1 + key_count)?;
            let is_same_path = written_keys.iter().zip(read_keys).all(|key_pair| {
                matches!(
                    key_pair,
                    (
                        NumberStep::PathKey { quick_key },
                        NumberStep::PathKey { quick_key: read_key },
                    ) if quick_key == read_key && quick_key.names_element(target_slot)
                )
            });
            if !is_same_path {
                return None;
            }
            (target_slot, read_kind)
        }
        _ => return None,
    };
    let stored_slot = match stored_operand {
        StoredOperand::SlotValue(stored_slot) => StepSlot::create_slot(stored_slot),
        StoredOperand::ConstantItem(_) => None,
    };
    if found_target == NO_READ_SLOT
        || found_target == container_slot
        || stored_slot == Some(container_slot)
        || stored_slot == Some(found_target)
    {
        return None;
    }
    match &mut written_step {
        NumberStep::WriteKnownItem {
            read_target,
            read_kind,
            ..
        }
        | NumberStep::WriteSlotItem {
            read_target,
            read_kind,
            ..
        }
        | NumberStep::WriteNumberItem {
            read_target,
            read_kind,
            ..
        }
        | NumberStep::ChangePathItem {
            read_target,
            read_kind,
            ..
        } => {
            *read_target = found_target;
            *read_kind = found_kind;
        }
        _ => return None,
    }
    Some(written_step)
}

/// A read for `??` whose element, when it is there, is added to by the
/// step the read leads to (`$items[$key]['total'] ??= 0;` then
/// `$items[$key]['total'] += $number;`): the read with where that step
/// is. `None` for any other read, and where the number added is the
/// read's own target.
fn join_read_change(number_steps: &[NumberStep], step_index: usize) -> Option<NumberStep> {
    let NumberStep::ReadPathItem {
        read_kind: OffsetReadKind::FallbackCheck,
        key_count,
        target_slot,
        container_slot,
        change_index: 0,
    } = *number_steps.get(step_index)?
    else {
        return None;
    };
    let key_end = step_index + 1 + usize::from(key_count);
    let NumberStep::JumpPresent {
        checked_slot,
        present_index,
        ..
    } = *number_steps.get(key_end)?
    else {
        return None;
    };
    let change_index = present_index as usize;
    let NumberStep::ChangePathItem {
        key_count: changed_count,
        container_slot: changed_container,
        path_action: PathAction::ComputeNumber(ArithmeticOperator::AddOperator),
        stored_operand,
        ..
    } = *number_steps.get(change_index)?
    else {
        return None;
    };
    let read_keys = number_steps.get(step_index + 1..key_end)?;
    let changed_keys =
        number_steps.get(change_index + 1..change_index + 1 + usize::from(changed_count))?;
    let is_same_path = read_keys.len() == changed_keys.len()
        && read_keys.iter().zip(changed_keys).all(|key_pair| {
            matches!(
                key_pair,
                (
                    NumberStep::PathKey { quick_key },
                    NumberStep::PathKey { quick_key: changed_key },
                ) if quick_key == changed_key && quick_key.names_element(target_slot)
            )
        });
    if checked_slot != target_slot
        || changed_container != container_slot
        || target_slot == container_slot
        || stored_operand == StoredOperand::SlotValue(u32::from(target_slot))
        || change_index <= key_end
        || !is_same_path
    {
        return None;
    }
    Some(NumberStep::ReadPathItem {
        read_kind: OffsetReadKind::FallbackCheck,
        key_count,
        target_slot,
        container_slot,
        change_index: present_index,
    })
}

/// Where a step goes on at a jump to somewhere else, it goes there itself.
/// A copy only goes further on: it has no look at the time.
fn skip_jumps(number_steps: &mut [NumberStep], step_index: usize, constant_values: &[ScriptValue]) {
    let mut joined_step = number_steps[step_index];
    let follow_jumps = |target_index: u32, goes_back: bool| {
        let mut found_index = target_index;
        for _ in 0..FOLLOWED_JUMPS {
            match number_steps.get(found_index as usize) {
                Some(&NumberStep::GoTo { next_index }) if goes_back || next_index > found_index => {
                    found_index = next_index;
                }
                _ => break,
            }
        }
        found_index
    };
    match &mut joined_step {
        NumberStep::CopyNumber { next_index, .. }
        | NumberStep::CopySlot { next_index, .. }
        | NumberStep::CallDirect { next_index, .. }
        | NumberStep::StartWalk { next_index, .. } => {
            *next_index = follow_jumps(*next_index, false);
        }
        NumberStep::KeepConstant {
            target_slot,
            constant_index,
            next_index,
        } => {
            *next_index = follow_jumps(*next_index, false);
            if let Some(known_index) = find_known_jump(
                number_steps.get(*next_index as usize),
                (*target_slot, *constant_index),
                constant_values,
            ) && known_index > *next_index
            {
                *next_index = follow_jumps(known_index, false);
            }
        }
        NumberStep::JumpBelowNumber {
            below_index: first_index,
            other_index,
            ..
        }
        | NumberStep::JumpEqualNumber {
            equal_index: first_index,
            other_index,
            ..
        }
        | NumberStep::JumpBelowSlot {
            below_index: first_index,
            other_index,
            ..
        }
        | NumberStep::JumpEqualSlot {
            equal_index: first_index,
            other_index,
            ..
        }
        | NumberStep::JumpEqualConstant {
            equal_index: first_index,
            other_index,
            ..
        } => {
            *first_index = follow_jumps(*first_index, true);
            *other_index = follow_jumps(*other_index, true);
        }
        _ => return,
    }
    number_steps[step_index] = joined_step;
}

/// What a function asks about its one number; `None` for any other one.
fn find_float_test(number_routine: NumberRoutine) -> Option<FloatTest> {
    [
        (IS_NAN_FUNCTION, FloatTest::NanValue),
        (IS_INFINITE_FUNCTION, FloatTest::InfiniteSize),
        (IS_FINITE_FUNCTION, FloatTest::FiniteNumber),
    ]
    .into_iter()
    .find(|&(function_number, _)| {
        NumberRoutine::find_call(function_number, 1) == Some(number_routine)
    })
    .map(|(_, float_test)| float_test)
}

/// Where a comparison with a value written in the script goes on, right
/// after its slot was given another such value, which says how it ends:
/// `null`, `true`, `false` and strings only.
fn find_known_jump(
    jump_step: Option<&NumberStep>,
    (target_slot, constant_index): (StepSlot, u32),
    constant_values: &[ScriptValue],
) -> Option<u32> {
    let &NumberStep::JumpEqualConstant {
        is_identical,
        left_slot,
        constant_index: compared_index,
        equal_index,
        other_index,
    } = jump_step?
    else {
        return None;
    };
    let find_plain = |value_index: u32| {
        constant_values
            .get(value_index as usize)
            .filter(|constant_value| {
                matches!(
                    constant_value,
                    ScriptValue::NullValue
                        | ScriptValue::BooleanValue(_)
                        | ScriptValue::TextString(_)
                )
            })
    };
    let is_equal = compare_any_cells(
        if is_identical {
            ComparisonOperator::IsIdentical
        } else {
            ComparisonOperator::IsEqual
        },
        find_plain(constant_index).filter(|_| left_slot == target_slot)?,
        find_plain(compared_index)?,
    )?;
    Some(if is_equal { equal_index } else { other_index })
}

/// A `foreach`'s [`NumberStep::WalkNext`] as [`NumberStep::WalkTurns`]:
/// `None` unless its turn is `$total += $value;` or `$total += $key;`,
/// alone or after `$count++;`, `$count--;` or `if ($value < $limit) {
/// break; }`, with the total, the count and the limit each a variable of
/// its own.
fn find_walk_turns(number_steps: &[NumberStep], step_index: usize) -> Option<NumberStep> {
    let NumberStep::WalkNext {
        list_slot,
        value_slot,
        key_slot,
        body_index,
    } = *number_steps.get(step_index)?
    else {
        return None;
    };
    let body_start = body_index as usize;
    let (count_slot, count_step, limit_slot, sum_index) = match *number_steps.get(body_start)? {
        NumberStep::StepSlot {
            variable_slot,
            added_number,
        } => (
            variable_slot,
            i8::try_from(added_number).ok()?,
            NO_READ_SLOT,
            body_start + 1,
        ),
        // The `break` goes where the loop's end does.
        NumberStep::JumpBelowSlot {
            left_slot,
            right_slot,
            below_index,
            other_index,
        } if left_slot == value_slot && below_index as usize == step_index + 1 => {
            (NO_READ_SLOT, 0, right_slot, other_index as usize)
        }
        _ => (NO_READ_SLOT, 0, NO_READ_SLOT, body_start),
    };
    (sum_index + 1 == step_index).then_some(())?;
    let NumberStep::AddThenWalk {
        target_slot: total_slot,
        added_slot,
        list_slot: sum_list,
        value_slot: sum_value,
        key_slot: sum_key,
        body_index: sum_body,
    } = *number_steps.get(sum_index)?
    else {
        return None;
    };
    ([sum_list, sum_value, sum_key] == [list_slot, value_slot, key_slot] && sum_body == body_index)
        .then_some(())?;
    let adds_key = added_slot == key_slot;
    (adds_key || added_slot == value_slot).then_some(())?;
    // What the walk writes is none of what the turn counts with.
    let walk_slots = [list_slot, list_slot.find_next(), value_slot, key_slot];
    let is_apart = !walk_slots.contains(&total_slot)
        && (count_slot == NO_READ_SLOT
            || (count_slot != total_slot && !walk_slots.contains(&count_slot)))
        && (limit_slot == NO_READ_SLOT
            || (limit_slot != total_slot && !walk_slots.contains(&limit_slot)));
    is_apart.then_some(NumberStep::WalkTurns {
        list_slot,
        value_slot,
        key_slot,
        count_slot,
        total_slot,
        limit_slot,
        count_step,
        adds_key,
        body_index,
    })
}

/// The turns of a loop that is `$container[] = rand(...)` and the step
/// that adds one to its variable while it is below `limit_value`
/// ([`NumberStep::RandomThenAppend`]), for as long as the list has room:
/// the source of random numbers after them, and the number picked that
/// did not go in, which the append alone takes; `None` when the loop
/// ended. The variable is written as the turns leave it.
#[inline(never)]
fn append_random_turns(
    slot_cells: &mut [ScriptValue],
    mut step_source: RandomSource,
    [container_slot, variable_slot]: [StepSlot; 2],
    (low_value, range_size): (i64, u64),
    limit_value: i64,
) -> (RandomSource, Option<i64>) {
    let mut picked_number = step_source.pick_from(low_value, range_size);
    let Some(&ScriptValue::IntegerNumber(first_key)) = slot_cells.get(usize::from(variable_slot))
    else {
        return (step_source, Some(picked_number));
    };
    if first_key >= limit_value {
        return (step_source, Some(picked_number));
    }
    let mut key_number = first_key;
    let is_ended = loop {
        if !append_number(slot_cells, container_slot, picked_number) {
            break false;
        }
        key_number += 1;
        if key_number >= limit_value {
            break true;
        }
        picked_number = step_source.pick_from(low_value, range_size);
    };
    if let Some(ScriptValue::IntegerNumber(slot_number)) =
        slot_cells.get_mut(usize::from(variable_slot))
    {
        *slot_number = key_number;
    }
    (step_source, (!is_ended).then_some(picked_number))
}

/// [`NumberStep::StartWalk`]: `false`, with nothing done, for a value that
/// is no array, which warns.
#[inline(never)]
fn start_slot_walk(
    slot_cells: &mut [ScriptValue],
    list_slot: StepSlot,
    source_slot: StepSlot,
) -> bool {
    let list_index = usize::from(list_slot);
    let Some(ScriptValue::ArrayItems(source_array)) = slot_cells.get(usize::from(source_slot))
    else {
        return false;
    };
    let walked_array = source_array.clone();
    let Some([list_cell, place_cell]) = slot_cells.get_mut(list_index..list_index + 2) else {
        return false;
    };
    list_cell.put_array(walked_array);
    place_cell.put_whole(0);
    true
}

/// Whether `$left === '<string>'`, for a string and for a whole number,
/// which is none; `None` for the values [`run_aside_step`] compares.
#[inline(always)]
fn find_identical_text(left_cell: &ScriptValue, right_cell: &ScriptValue) -> Option<bool> {
    let ScriptValue::TextString(right_text) = right_cell else {
        return None;
    };
    match left_cell {
        ScriptValue::TextString(left_text) => Some(left_text.is_same_text(right_text)),
        ScriptValue::IntegerNumber(_) => Some(false),
        _ => None,
    }
}

/// The turns [`NumberStep::WalkTurns`] runs at once, from the list's next
/// place on, for as long as each element is a whole number and the total
/// stays one; every slot is left as the turns' own steps leave it. `true`
/// when the last of them left the loop by its `break`; with not one turn
/// run, nothing is changed.
#[inline(never)]
fn run_walk_turns(slot_cells: &mut [ScriptValue], walk_step: &NumberStep) -> bool {
    let NumberStep::WalkTurns {
        list_slot,
        value_slot,
        key_slot,
        count_slot,
        total_slot,
        limit_slot,
        count_step,
        adds_key,
        ..
    } = *walk_step
    else {
        return false;
    };
    let place_slot = usize::from(list_slot) + 1;
    let (
        Some(ScriptValue::ArrayItems(walked_array)),
        Some(&ScriptValue::IntegerNumber(next_place)),
        Some(&ScriptValue::IntegerNumber(first_total)),
    ) = (
        slot_cells.get(usize::from(list_slot)),
        slot_cells.get(place_slot),
        slot_cells.get(usize::from(total_slot)),
    )
    else {
        return false;
    };
    let (Some(list_items), Ok(first_place)) = (
        walked_array.find_view().read_list_items(),
        usize::try_from(next_place),
    ) else {
        return false;
    };
    let limit_number = if limit_slot == NO_READ_SLOT {
        None
    } else if let Some(&ScriptValue::IntegerNumber(limit_number)) =
        slot_cells.get(usize::from(limit_slot))
    {
        Some(limit_number)
    } else {
        return false;
    };
    // The count after every turn there can be: a whole number, or none
    // of the turns run here.
    if count_slot != NO_READ_SLOT {
        let Some(&ScriptValue::IntegerNumber(count_number)) =
            slot_cells.get(usize::from(count_slot))
        else {
            return false;
        };
        let most_steps = i64::from(count_step).checked_mul(list_items.len() as i64);
        if most_steps
            .and_then(|most_steps| count_number.checked_add(most_steps))
            .is_none()
        {
            return false;
        }
    }
    let mut place_index = first_place;
    let mut total_number = first_total;
    let mut last_number = 0;
    let mut is_left = false;
    while let Some(list_item) = list_items.get(place_index)
        && let Some(item_number) = list_item.read_whole()
    {
        if let Some(limit_number) = limit_number
            && item_number < limit_number
        {
            // The element is walked to, and the loop left.
            last_number = item_number;
            place_index += 1;
            is_left = true;
            break;
        }
        let added_number = if adds_key {
            place_index as i64
        } else {
            item_number
        };
        let Some(new_total) = total_number.checked_add(added_number) else {
            break;
        };
        total_number = new_total;
        last_number = item_number;
        place_index += 1;
    }
    let turn_count = place_index - first_place;
    if turn_count == 0 {
        return false;
    }
    let mut write_number = |slot_index: usize, new_number: i64| match slot_cells.get_mut(slot_index)
    {
        Some(ScriptValue::IntegerNumber(slot_number)) => *slot_number = new_number,
        Some(slot_cell) => replace_with_whole(slot_cell, new_number),
        None => {}
    };
    write_number(place_slot, place_index as i64);
    write_number(usize::from(value_slot), last_number);
    if key_slot != NO_READ_SLOT {
        write_number(usize::from(key_slot), place_index as i64 - 1);
    }
    write_number(usize::from(total_slot), total_number);
    if count_slot != NO_READ_SLOT
        && let Some(ScriptValue::IntegerNumber(count_number)) =
            slot_cells.get_mut(usize::from(count_slot))
    {
        // As many steps as turns: checked above for the most there are.
        *count_number += i64::from(count_step) * turn_count as i64;
    }
    is_left
}

/// The step at `step_index` joined with the one it goes on at; `None`
/// where they stay two.
fn join_step_pair(number_steps: &[NumberStep], step_index: usize) -> Option<NumberStep> {
    // `$second_target = $second_left + $first_target`, at an index.
    let find_addition =
        |add_index: usize, first_target: StepSlot| match *number_steps.get(add_index)? {
            NumberStep::AddSlots {
                target_slot,
                left_slot,
                right_slot,
            } if (left_slot == first_target) != (right_slot == first_target) => Some((
                target_slot,
                if right_slot == first_target {
                    left_slot
                } else {
                    right_slot
                },
            )),
            _ => None,
        };
    let next_index = step_index + 1;
    // An operation with a number, then a check that what it gives is a
    // whole number, then its addition.
    let find_checked = |arithmetic_operator: ArithmeticOperator,
                        [first_target, left_slot]: [StepSlot; 2],
                        right_number: i64| {
        let has_check = matches!(
            number_steps.get(next_index),
            Some(&NumberStep::CheckSlot { becomes_float: false, kind_mask, target_slot, source_slot, .. })
                if kind_mask & WHOLE_KIND_BIT != 0
                    && target_slot == first_target
                    && source_slot == first_target
        );
        let (second_target, second_left) =
            find_addition(next_index + 1, first_target).filter(|_| has_check)?;
        Some(NumberStep::CheckedThenAdd {
            arithmetic_operator,
            first_target,
            left_slot,
            second_target,
            second_left,
            right_number,
        })
    };
    // `target = (int) $source; $sum += target;` at an index: the target and
    // the sum.
    #[cfg(not(nphp_runtime))]
    let find_count =
        |cast_index: usize, counted_slot: StepSlot| match *number_steps.get(cast_index)? {
            NumberStep::CastToWhole {
                target_slot,
                source_slot,
            } if source_slot == counted_slot && target_slot != counted_slot => {
                find_addition(cast_index + 1, target_slot)
                    .filter(|(sum_slot, left_slot)| {
                        sum_slot == left_slot && ![target_slot, counted_slot].contains(sum_slot)
                    })
                    .map(|(sum_slot, _)| (target_slot, sum_slot))
            }
            _ => None,
        };
    // A small number added next to what the step gives, when no other step
    // is better joined with the addition: its target, and both numbers.
    #[cfg(not(nphp_runtime))]
    let find_added_number = |first_target: StepSlot, first_number: i64| match number_steps
        .get(next_index)?
    {
        &NumberStep::AddNumber {
            target_slot,
            left_slot,
            right_number,
        } if left_slot == first_target && find_addition(next_index + 1, target_slot).is_none() => {
            Some((
                target_slot,
                i32::try_from(first_number).ok()?,
                i32::try_from(right_number).ok()?,
            ))
        }
        _ => None,
    };
    // Where a jump further on goes.
    let find_jump = |jump_index: usize| match *number_steps.get(jump_index)? {
        NumberStep::GoTo { next_index } if next_index as usize > jump_index => Some(next_index),
        _ => None,
    };
    // A turn of a `foreach` that starts with `if ($key === '<string>')`:
    // the string, and where the comparison goes on.
    let find_key_jump =
        |body_index: u32, key_slot: StepSlot| match *number_steps.get(body_index as usize)? {
            NumberStep::JumpEqualConstant {
                is_identical: true,
                left_slot,
                constant_index,
                equal_index,
                other_index,
            } if left_slot == key_slot && key_slot != NO_READ_SLOT => Some((
                ComparedKey::create_constant(constant_index)?,
                equal_index,
                other_index,
            )),
            NumberStep::JumpEqualNumber {
                is_identical: true,
                left_slot,
                equal_index,
                other_index,
                right_number,
            } if left_slot == key_slot && key_slot != NO_READ_SLOT => Some((
                ComparedKey::create_number(right_number)?,
                equal_index,
                other_index,
            )),
            _ => None,
        };
    // Whether the step at an index is the one that lets go of the array a
    // `foreach` walked.
    let is_walk_end = |end_index: usize, list_slot: StepSlot| {
        matches!(
            number_steps.get(end_index),
            Some(&NumberStep::UnsetSlot {
                keeps_room: false,
                variable_slot,
            }) if variable_slot == list_slot
        )
    };
    // The comparison of `$variable` at an index, and where it goes, with
    // the added number as a joined step keeps it.
    let find_step_jump = |jump_index: usize, variable_slot: StepSlot, added_number: i64| {
        let added_number = i8::try_from(added_number).ok()?;
        match *number_steps.get(jump_index)? {
            NumberStep::JumpEqualNumber {
                left_slot,
                equal_index,
                other_index,
                right_number,
                ..
            } if left_slot == variable_slot => Some(NumberStep::StepThenJumpEqual {
                added_number,
                variable_slot,
                equal_index,
                other_index,
                right_number,
            }),
            NumberStep::JumpBelowNumber {
                left_slot,
                below_index,
                other_index,
                right_number,
                ..
            } if left_slot == variable_slot => Some(NumberStep::StepThenJumpBelow {
                added_number,
                variable_slot,
                below_index,
                other_index,
                right_number,
            }),
            NumberStep::JumpBelowSlot {
                left_slot,
                right_slot,
                below_index,
                other_index,
            } if left_slot == variable_slot && right_slot != variable_slot => {
                Some(NumberStep::StepThenJumpSlot {
                    added_number,
                    variable_slot,
                    limit_slot: right_slot,
                    below_index,
                    other_index,
                })
            }
            _ => None,
        }
    };
    Some(match number_steps[step_index] {
        // Nothing else reads the number.
        #[cfg(not(nphp_runtime))]
        NumberStep::CastSlot {
            cast_kind: CastKind::TypeNumber,
            target_slot: type_slot,
            source_slot,
        } => match number_steps.get(next_index) {
            Some(&NumberStep::ReadConstantByte {
                target_slot,
                key_slot,
                constant_index,
            }) if key_slot == type_slot => NumberStep::NameType {
                target_slot,
                source_slot,
                constant_index,
            },
            _ => return None,
        },
        #[cfg(not(nphp_runtime))]
        NumberStep::CompareInto {
            true_mask,
            target_slot,
            left_slot,
            right_slot,
        } => {
            find_count(next_index, target_slot)?;
            NumberStep::CompareThenCount {
                true_mask,
                target_slot,
                left_slot,
                right_slot,
            }
        }
        #[cfg(not(nphp_runtime))]
        NumberStep::ModuloNumber {
            target_slot,
            left_slot,
            divisor_number,
            divisor_magic,
        } if let Some(&NumberStep::CompareNumberInto {
            target_slot: truth_slot,
            left_slot: compared_slot,
            ..
        }) = number_steps.get(next_index)
            && compared_slot == target_slot
            && find_count(next_index + 1, truth_slot).is_some() =>
        {
            NumberStep::ModuloThenCount {
                target_slot,
                left_slot,
                divisor_number,
                divisor_magic,
            }
        }
        #[cfg(not(nphp_runtime))]
        NumberStep::CastToWhole { source_slot, .. } => {
            let (target_slot, sum_slot) = find_count(step_index, source_slot)?;
            NumberStep::CastThenAdd {
                target_slot,
                source_slot,
                sum_slot,
            }
        }
        NumberStep::CallDirect {
            number_routine,
            call_place,
            next_index: after_index,
        } => {
            let target_slot = call_place.target_slot;
            #[cfg(not(nphp_runtime))]
            match number_steps.get(next_index) {
                Some(NumberStep::CastToWhole { .. } | NumberStep::GoTo { .. })
                    if find_count(after_index as usize, target_slot).is_some() =>
                {
                    return Some(NumberStep::CallThenCount {
                        number_routine,
                        call_place,
                        next_index: after_index,
                    });
                }
                Some(&NumberStep::JumpPresent {
                    checked_slot,
                    present_index,
                    ..
                }) if after_index as usize == next_index
                    && checked_slot == target_slot
                    && present_index > after_index =>
                {
                    return Some(
                        if find_count(present_index as usize, target_slot).is_some() {
                            NumberStep::CallThenCount {
                                number_routine,
                                call_place,
                                next_index: present_index,
                            }
                        } else {
                            NumberStep::CallThenJump {
                                number_routine,
                                call_place,
                                next_index: present_index,
                            }
                        },
                    );
                }
                _ => {}
            }
            if let Some((sum_slot, left_slot)) = find_addition(after_index as usize, target_slot) {
                (sum_slot == left_slot).then_some(())?;
                NumberStep::CallThenAdd {
                    number_routine,
                    call_place,
                    next_index: after_index,
                    sum_slot,
                }
            } else if let NumberStep::JumpTrue {
                condition_slot,
                true_index,
                false_index,
            } = *number_steps.get(after_index as usize)?
                && condition_slot == target_slot
            {
                NumberStep::TestFloat {
                    float_test: find_float_test(number_routine)?,
                    source_slot: call_place.operand_items[0].find_slot()?,
                    target_slot,
                    true_index,
                    false_index,
                }
            } else if let NumberStep::CallDirect {
                number_routine: test_routine,
                call_place: test_place,
                ..
            } = *number_steps.get(after_index as usize)?
                && test_place.operand_items[0].find_slot() == Some(target_slot)
                && find_float_test(test_routine).is_some()
            {
                NumberStep::CallThenTest {
                    number_routine,
                    call_place,
                    next_index: after_index,
                }
            } else {
                return None;
            }
        }
        NumberStep::AddSlots {
            target_slot,
            left_slot,
            right_slot,
        } => {
            if let Some(&NumberStep::AppendSlot {
                is_moved: true,
                container_slot,
                stored_operand: StoredOperand::SlotValue(source_slot),
            }) = number_steps.get(next_index)
                && source_slot == u32::from(target_slot)
            {
                for (key_slot, other_slot) in [(left_slot, right_slot), (right_slot, left_slot)] {
                    if is_turn_step(number_steps.get(step_index + 3), step_index, key_slot)
                        && key_slot != other_slot
                        && ![key_slot, other_slot, container_slot].contains(&target_slot)
                        && ![key_slot, other_slot].contains(&container_slot)
                    {
                        return Some(NumberStep::AddAppendTurns {
                            container_slot,
                            target_slot,
                            key_slot,
                            other_slot,
                        });
                    }
                }
                return Some(NumberStep::AddThenAppend {
                    container_slot,
                    target_slot,
                    left_slot,
                    right_slot,
                });
            }
            if let Some((second_target, second_left)) = find_addition(next_index, target_slot) {
                NumberStep::AddThenAdd {
                    first_target: target_slot,
                    left_slot,
                    right_slot,
                    second_target,
                    second_left,
                }
            } else {
                (target_slot == left_slot && target_slot != right_slot).then_some(())?;
                if let Some(&NumberStep::WalkNext {
                    list_slot,
                    value_slot,
                    key_slot,
                    body_index,
                }) = number_steps.get(next_index)
                    // The sum is none of the slots the walk reads.
                    && target_slot != list_slot
                    && target_slot != list_slot.find_next()
                {
                    if let Some((compared_key, equal_index, other_index)) =
                        find_key_jump(body_index, key_slot)
                    {
                        return Some(NumberStep::AddWalkJumpEqual {
                            ends_walk: is_walk_end(step_index + 2, list_slot),
                            target_slot,
                            added_slot: right_slot,
                            list_slot,
                            value_slot,
                            key_slot,
                            compared_key,
                            equal_index,
                            other_index,
                        });
                    }
                    return Some(NumberStep::AddThenWalk {
                        target_slot,
                        added_slot: right_slot,
                        list_slot,
                        value_slot,
                        key_slot,
                        body_index,
                    });
                }
                NumberStep::AddToSlot {
                    target_slot,
                    added_slot: right_slot,
                }
            }
        }
        NumberStep::AddTwice {
            first_slot,
            second_slot,
            first_number,
            second_number,
            next_index: jump_index,
        } if first_slot != second_slot => {
            let (first_number, second_number) = (
                i8::try_from(first_number).ok()?,
                i8::try_from(second_number).ok()?,
            );
            match *number_steps.get(jump_index as usize)? {
                NumberStep::JumpBelowNumber {
                    left_slot,
                    below_index,
                    other_index,
                    right_number,
                    ..
                } if left_slot == second_slot => NumberStep::AddTwiceThenJumpBelow {
                    first_number,
                    second_number,
                    first_slot,
                    second_slot,
                    right_number: i32::try_from(right_number).ok()?,
                    jump_index,
                    below_index,
                    other_index,
                },
                NumberStep::JumpBelowSlot {
                    left_slot,
                    right_slot,
                    below_index,
                    other_index,
                } if left_slot == second_slot
                    && right_slot != first_slot
                    && right_slot != second_slot =>
                {
                    NumberStep::AddTwiceThenJumpSlot {
                        first_number,
                        second_number,
                        first_slot,
                        second_slot,
                        limit_slot: right_slot,
                        jump_index,
                        below_index,
                        other_index,
                    }
                }
                _ => return None,
            }
        }
        NumberStep::KeepConstant {
            target_slot,
            constant_index,
            next_index: append_index,
        } => match *number_steps.get(next_index)? {
            NumberStep::AppendSlot {
                container_slot,
                stored_operand: StoredOperand::SlotValue(source_slot),
                ..
            } if append_index as usize == next_index
                && container_slot == target_slot
                && source_slot != u32::from(target_slot) =>
            {
                NumberStep::RefillAppend {
                    container_slot,
                    source_slot: find_slots([source_slot])?[0],
                    constant_index,
                }
            }
            _ => return None,
        },
        NumberStep::CountSlot {
            target_slot: first_target,
            source_slot,
        } => {
            let (second_target, second_left) = find_addition(next_index, first_target)?;
            NumberStep::CountThenAdd {
                first_target,
                source_slot,
                second_target,
                second_left,
            }
        }
        NumberStep::TakeCached {
            target_slot: taken_slot,
            cache_index,
        } => match *number_steps.get(next_index)? {
            NumberStep::CountMoved {
                target_slot,
                source_slot,
            } if source_slot == taken_slot && target_slot != taken_slot => {
                NumberStep::CountCached {
                    target_slot,
                    source_slot,
                    cache_index,
                }
            }
            _ => return None,
        },
        NumberStep::WriteKnownItem { .. }
        | NumberStep::WriteSlotItem { .. }
        | NumberStep::WriteNumberItem { .. }
        | NumberStep::ChangePathItem { .. } => join_written_read(number_steps, step_index)?,
        NumberStep::ReadPathItem { .. } => join_read_change(number_steps, step_index)?,
        #[cfg(not(nphp_runtime))]
        NumberStep::CopyTaken {
            target_slot,
            closure_slot,
            value_index,
        } => match *number_steps.get(step_index + 1)? {
            NumberStep::CopyTaken {
                target_slot: second_target,
                closure_slot: second_closure,
                value_index: second_index,
            } if second_closure == closure_slot && target_slot != closure_slot => {
                NumberStep::CopyTwoTaken {
                    closure_slot,
                    target_slots: [target_slot, second_target],
                    value_indexes: [value_index, second_index],
                }
            }
            _ => return None,
        },
        NumberStep::JumpTrue {
            condition_slot,
            true_index,
            false_index,
        } => {
            let NumberStep::StepSlot {
                variable_slot,
                added_number,
            } = *number_steps.get(next_index)?
            else {
                return None;
            };
            (true_index as usize == next_index
                && false_index as usize == next_index + 1
                && variable_slot != condition_slot)
                .then_some(())?;
            NumberStep::StepIfTrue {
                condition_slot,
                variable_slot,
                added_number,
                true_index,
                false_index,
            }
        }
        NumberStep::ReadKnownItem {
            read_kind,
            target_slot,
            container_slot,
            known_key,
        } => {
            let (second_target, second_left) = find_addition(next_index, target_slot)?;
            NumberStep::ReadKnownThenAdd {
                read_kind,
                container_slot,
                first_target: target_slot,
                second_target,
                second_left,
                known_key,
            }
        }
        NumberStep::ReadCharacter {
            target_slot,
            container_slot,
            offset_value,
        } => {
            let (second_target, second_left) = find_addition(next_index, target_slot)?;
            NumberStep::ReadKeyedThenAdd {
                container_slot,
                first_target: target_slot,
                second_target,
                second_left,
                offset_value,
            }
        }
        NumberStep::ReadSlotItem {
            read_kind: OffsetReadKind::PlainRead,
            target_slot,
            container_slot,
            key_slot,
        } => {
            let (second_target, second_left) = find_addition(next_index, target_slot)?;
            if second_target == second_left
                && is_turn_step(number_steps.get(step_index + 2), step_index, key_slot)
                && ![target_slot, second_target, container_slot].contains(&key_slot)
                && ![target_slot, container_slot].contains(&second_target)
                && target_slot != container_slot
            {
                return Some(NumberStep::ReadAddTurns {
                    container_slot,
                    key_slot,
                    first_target: target_slot,
                    total_slot: second_target,
                });
            }
            NumberStep::ReadThenAdd {
                container_slot,
                key_slot,
                first_target: target_slot,
                second_target,
                second_left,
            }
        }
        NumberStep::MultiplySlots {
            target_slot,
            left_slot,
            right_slot,
        } => {
            let (second_target, second_left) = find_addition(next_index, target_slot)?;
            NumberStep::MultiplyThenAdd {
                first_target: target_slot,
                left_slot,
                right_slot,
                second_target,
                second_left,
            }
        }
        NumberStep::ComputeSlots {
            arithmetic_operator,
            target_slot,
            left_slot,
            right_slot,
        } => {
            let (second_target, second_left) = find_addition(next_index, target_slot)?;
            NumberStep::ComputeThenAdd {
                arithmetic_operator,
                first_target: target_slot,
                left_slot,
                right_slot,
                second_target,
                second_left,
            }
        }
        NumberStep::AddNumber {
            target_slot,
            left_slot,
            right_number,
        } if let Some(jump_index) = find_jump(next_index) => NumberStep::AddNumberThenGo {
            target_slot,
            left_slot,
            next_index: jump_index,
            right_number,
        },
        NumberStep::RandomFrom {
            target_slot,
            next_index: random_next,
            low_value,
            range_size,
        } if random_next as usize == next_index => {
            let (container_slot, source_slot) = match *number_steps.get(next_index)? {
                NumberStep::AppendSlot {
                    is_moved: true,
                    container_slot,
                    stored_operand: StoredOperand::SlotValue(source_slot),
                } => (container_slot, source_slot),
                NumberStep::RandomFrom {
                    target_slot: second_target,
                    next_index: after_index,
                    low_value: second_low,
                    range_size: second_range,
                } if after_index as usize == step_index + 2 => {
                    return Some(NumberStep::RandomTwice {
                        first_target: target_slot,
                        second_target,
                        first_low: i32::try_from(low_value).ok()?,
                        second_low: i32::try_from(second_low).ok()?,
                        first_range: u32::try_from(range_size).ok()?,
                        second_range: u32::try_from(second_range).ok()?,
                    });
                }
                _ => return None,
            };
            (source_slot == u32::from(target_slot) && container_slot != target_slot)
                .then_some(())?;
            NumberStep::RandomThenAppend {
                container_slot,
                target_slot,
                low_value,
                range_size,
            }
        }
        NumberStep::WalkNext {
            list_slot,
            value_slot,
            key_slot,
            body_index,
        } => {
            if let Some((compared_key, equal_index, other_index)) =
                find_key_jump(body_index, key_slot)
            {
                return Some(NumberStep::WalkThenJumpEqual {
                    ends_walk: is_walk_end(next_index, list_slot),
                    // Set once every step is joined.
                    total_slot: NO_READ_SLOT,
                    list_slot,
                    value_slot,
                    key_slot,
                    compared_key,
                    equal_index,
                    other_index,
                });
            }
            find_walk_turns(number_steps, step_index)?
        }
        NumberStep::IdenticalConstant {
            target_slot: truth_slot,
            left_slot,
            constant_index,
        } => {
            let (total_slot, _) =
                find_addition(next_index, truth_slot).filter(|&(total_slot, other_slot)| {
                    total_slot == other_slot && total_slot != left_slot
                })?;
            NumberStep::AddIdentical {
                total_slot,
                truth_slot,
                left_slot,
                constant_index,
                next_index: find_jump(step_index + 2).unwrap_or(step_index as u32 + 2),
            }
        }
        NumberStep::StepSlot {
            variable_slot,
            added_number,
        } => {
            if let Some(jump_index) = find_jump(next_index) {
                NumberStep::AddNumberThenGo {
                    target_slot: variable_slot,
                    left_slot: variable_slot,
                    next_index: jump_index,
                    right_number: i64::from(added_number),
                }
            } else if let Some(&NumberStep::RandomFrom {
                target_slot,
                next_index: after_index,
                low_value,
                range_size,
            }) = number_steps.get(next_index)
                && added_number == 1
                && after_index as usize == step_index + 2
                && !matches!(
                    number_steps.get(step_index + 2),
                    Some(NumberStep::AppendSlot { .. })
                )
            {
                NumberStep::StepThenRandom {
                    variable_slot,
                    target_slot,
                    low_value,
                    range_size,
                }
            } else {
                find_step_jump(next_index, variable_slot, i64::from(added_number))?
            }
        }
        NumberStep::AddNumber {
            target_slot,
            left_slot,
            right_number,
        } => {
            if let Some(checked_step) = find_checked(
                ArithmeticOperator::AddOperator,
                [target_slot, left_slot],
                right_number,
            ) {
                checked_step
            } else if let Some((second_target, second_left)) =
                find_addition(next_index, target_slot)
            {
                NumberStep::AddNumberThenAdd {
                    first_target: target_slot,
                    left_slot,
                    second_target,
                    second_left,
                    right_number,
                }
            } else {
                #[cfg(not(nphp_runtime))]
                if let Some((second_target, first_number, second_number)) =
                    find_added_number(target_slot, right_number)
                {
                    return Some(NumberStep::AddNumberTwice {
                        first_target: target_slot,
                        left_slot,
                        second_target,
                        first_number,
                        second_number,
                    });
                }
                (target_slot == left_slot).then_some(())?;
                find_step_jump(next_index, target_slot, right_number)?
            }
        }
        NumberStep::MultiplyNumber {
            target_slot,
            left_slot,
            right_number,
        } => {
            if let Some(checked_step) = find_checked(
                ArithmeticOperator::MultiplyOperator,
                [target_slot, left_slot],
                right_number,
            ) {
                return Some(checked_step);
            }
            #[cfg(not(nphp_runtime))]
            if let Some((second_target, first_number, second_number)) =
                find_added_number(target_slot, right_number)
            {
                return Some(NumberStep::MultiplyThenAddNumber {
                    first_target: target_slot,
                    left_slot,
                    second_target,
                    first_number,
                    second_number,
                });
            }
            if let Some(&NumberStep::MultiplyNumber {
                target_slot: second_target,
                left_slot: second_left,
                right_number: second_number,
            }) = number_steps.get(next_index)
                && find_addition(next_index + 1, second_target).is_none()
            {
                return Some(NumberStep::MultiplyTwice {
                    first_target: target_slot,
                    first_left: left_slot,
                    second_target,
                    second_left,
                    first_number: i32::try_from(right_number).ok()?,
                    second_number: i32::try_from(second_number).ok()?,
                });
            }
            let (second_target, second_left) = find_addition(next_index, target_slot)?;
            NumberStep::MultiplyNumberThenAdd {
                first_target: target_slot,
                left_slot,
                second_target,
                second_left,
                right_number,
            }
        }
        NumberStep::ComputeNumber {
            arithmetic_operator,
            target_slot,
            left_slot,
            right_number,
        } => {
            if let Some(checked_step) =
                find_checked(arithmetic_operator, [target_slot, left_slot], right_number)
            {
                return Some(checked_step);
            }
            let (second_target, second_left) = find_addition(next_index, target_slot)?;
            NumberStep::ComputeNumberThenAdd {
                arithmetic_operator,
                first_target: target_slot,
                left_slot,
                second_target,
                second_left,
                right_number,
            }
        }
        NumberStep::CompareNumberInto {
            true_mask,
            target_slot,
            left_slot,
            right_number,
        } => {
            #[cfg(not(nphp_runtime))]
            if find_count(next_index, target_slot).is_some() {
                return Some(NumberStep::CompareNumberThenCount {
                    true_mask,
                    target_slot,
                    left_slot,
                    right_number,
                });
            }
            if let Some((second_target, second_left)) = find_addition(next_index, target_slot) {
                NumberStep::CompareThenAdd {
                    true_mask,
                    first_target: target_slot,
                    left_slot,
                    second_target,
                    second_left,
                    right_number,
                }
            } else {
                let Some(&NumberStep::AddNumber {
                    target_slot: second_target,
                    left_slot: added_slot,
                    right_number: added_number,
                }) = number_steps.get(next_index)
                else {
                    return None;
                };
                NumberStep::CompareThenAddNumber {
                    true_mask,
                    first_target: (added_slot == target_slot).then_some(target_slot)?,
                    left_slot,
                    second_target,
                    added_number: i32::try_from(added_number).ok()?,
                    right_number,
                }
            }
        }
        NumberStep::CopySlot {
            target_slot,
            source_slot,
            next_index: add_index,
        } => {
            let (second_target, second_left) = find_addition(add_index as usize, target_slot)?;
            NumberStep::CopyThenAdd {
                first_target: target_slot,
                source_slot,
                second_target,
                second_left,
                add_index,
            }
        }
        // `for ($i = 0; $i < 3; ...)`: the first comparisons of a number
        // that is known go one way, further on. Then the copy joins the
        // comparison of two other variables, or the addition, it gets to.
        NumberStep::CopyNumber {
            target_slot,
            next_index: first_index,
            copied_number,
        } => {
            let mut known_index = first_index;
            for _ in 0..FOLLOWED_JUMPS {
                let found_index = match number_steps.get(known_index as usize) {
                    Some(&NumberStep::JumpBelowNumber {
                        left_slot,
                        below_index,
                        other_index,
                        right_number,
                        ..
                    }) if left_slot == target_slot => {
                        if copied_number < right_number {
                            below_index
                        } else {
                            other_index
                        }
                    }
                    Some(&NumberStep::JumpEqualNumber {
                        left_slot,
                        equal_index,
                        other_index,
                        right_number,
                        ..
                    }) if left_slot == target_slot => {
                        if copied_number == right_number {
                            equal_index
                        } else {
                            other_index
                        }
                    }
                    _ => break,
                };
                // Further on only: a copy has no look at the time.
                if found_index <= known_index {
                    break;
                }
                known_index = found_index;
            }
            if let Some(&NumberStep::JumpEqualSlot {
                left_slot,
                right_slot,
                equal_index,
                other_index,
                ..
            }) = number_steps.get(known_index as usize)
                && ![left_slot, right_slot].contains(&target_slot)
                && equal_index > known_index
                && other_index > known_index
                && known_index as usize > step_index
            {
                NumberStep::CopyThenJumpEqual {
                    target_slot,
                    left_slot,
                    right_slot,
                    copied_number,
                    equal_index,
                    other_index,
                }
            } else if let Some((second_target, second_left)) =
                find_addition(known_index as usize, target_slot)
            {
                NumberStep::CopyNumberThenAdd {
                    first_target: target_slot,
                    second_target,
                    second_left,
                    add_index: known_index,
                    copied_number,
                }
            } else {
                (known_index != first_index).then_some(())?;
                NumberStep::CopyNumber {
                    target_slot,
                    next_index: known_index,
                    copied_number,
                }
            }
        }
        NumberStep::CastSlot {
            cast_kind,
            target_slot,
            source_slot,
        } => match cast_kind {
            CastKind::IntegerNumber => NumberStep::CastToWhole {
                target_slot,
                source_slot,
            },
            CastKind::FloatNumber => NumberStep::CastToFloat {
                target_slot,
                source_slot,
            },
            CastKind::BooleanValue => NumberStep::CastToTruth {
                target_slot,
                source_slot,
            },
            _ if cast_kind.is_type_test() => {
                let accepted_types = list_accepted_types(cast_kind);
                match number_steps.get(next_index) {
                    Some(&NumberStep::JumpTrue {
                        condition_slot,
                        true_index,
                        false_index,
                    }) if condition_slot == target_slot => NumberStep::JumpType {
                        cast_kind,
                        accepted_types,
                        target_slot,
                        source_slot,
                        true_index,
                        false_index,
                        type_offsets: [0; TOLD_TYPE_COUNT],
                    },
                    _ => NumberStep::TestType {
                        cast_kind,
                        accepted_types,
                        target_slot,
                        source_slot,
                    },
                }
            }
            _ => return None,
        },
        // `$text = 'a'; $text .= $b; $text .= 'c';` is `$text = 'a' . $b .
        // 'c'`, when no part is `$text` itself.
        NumberStep::TakeConstant {
            target_slot,
            constant_index,
        } => {
            let mut part_items = [PartOperand::NO_PART; JOINED_STEP_PARTS];
            part_items[0] = PartOperand::create_part(ValueOperand::ConstantItem(constant_index))?;
            let mut part_count = 1;
            while part_count < JOINED_STEP_PARTS
                && let Some(&NumberStep::AppendPart {
                    target_slot: next_target,
                    part_operand,
                }) = number_steps.get(step_index + part_count)
                && next_target == target_slot
                && part_operand.find_slot() != Some(u32::from(target_slot))
            {
                part_items[part_count] = part_operand;
                part_count += 1;
            }
            (part_count > 1).then_some(())?;
            NumberStep::JoinParts {
                part_count: part_count as u8,
                step_count: part_count as u8,
                target_slot,
                part_items,
            }
        }
        NumberStep::JumpEqualNumber {
            left_slot,
            equal_index: first_index,
            other_index: second_step,
            right_number: first_number,
            ..
        } => {
            let Some(&NumberStep::JumpEqualNumber {
                left_slot: second_left,
                equal_index: second_index,
                other_index,
                right_number: second_number,
                ..
            }) = number_steps.get(second_step as usize)
            else {
                return None;
            };
            // Further on only: the joined step has no look at the time.
            let goes_on = [first_index, second_step, second_index, other_index]
                .iter()
                .all(|&target_index| target_index as usize > step_index);
            (goes_on && left_slot == second_left).then_some(())?;
            NumberStep::JumpEqualTwice {
                left_slot,
                first_number: i16::try_from(first_number).ok()?,
                second_number: i16::try_from(second_number).ok()?,
                first_index,
                second_index,
                other_index,
            }
        }
        _ => return None,
    })
}

/// `target = <all parts>`, for no more parts than the step holds. With
/// the step after it, when that reads or writes an element by this key and
/// nothing else reads the key ([`NumberStep::JoinKeyParts`]).
fn create_join_step(
    target_slot: u32,
    part_items: &[PartOperand],
    next_step: Option<&RunInstruction>,
) -> Option<NumberStep> {
    let mut step_parts = [PartOperand::NO_PART; JOINED_STEP_PARTS];
    step_parts
        .get_mut(..part_items.len())?
        .copy_from_slice(part_items);
    if let Some(
        &RunInstruction::ReadCharacterSlot {
            offset_slot,
            is_key_moved: true,
            ..
        }
        | &RunInstruction::WriteCharacter {
            character_key: CharacterKey::SlotKey(offset_slot),
            is_key_moved: true,
            ..
        },
    ) = next_step
        && offset_slot == target_slot
    {
        return Some(NumberStep::JoinKeyParts {
            part_count: part_items.len() as u8,
            target_slot: find_slots([target_slot])?[0],
            part_items: step_parts,
        });
    }
    if let Some(
        &RunInstruction::CompareSlotsInto {
            is_side_joined: true,
            left_slot,
            right_slot,
            ..
        }
        | &RunInstruction::JumpCompareSlots {
            is_side_joined: true,
            left_slot,
            right_slot,
            ..
        },
    ) = next_step
        && (left_slot == target_slot) != (right_slot == target_slot)
    {
        return Some(NumberStep::JoinComparedParts {
            part_count: part_items.len() as u8,
            target_slot: find_slots([target_slot])?[0],
            part_items: step_parts,
        });
    }
    Some(NumberStep::JoinParts {
        part_count: part_items.len() as u8,
        step_count: 1,
        target_slot: find_slots([target_slot])?[0],
        part_items: step_parts,
    })
}

/// The slot a step with a number written in the script takes: what the
/// step before it, when both are joined, writes for it.
fn find_left_slot(run_instruction: &RunInstruction) -> Option<u32> {
    match *run_instruction {
        RunInstruction::FloatConstant { left_slot, .. }
        | RunInstruction::ArithmeticConstant { left_slot, .. }
        | RunInstruction::AddConstant { left_slot, .. } => Some(left_slot),
        _ => None,
    }
}

/// `target = $left <operator> <float>`, or the sides turned round.
fn create_float_step(
    (arithmetic_operator, is_turned): (ArithmeticOperator, bool),
    [target_slot, left_slot]: [StepSlot; 2],
    float_bits: u64,
) -> Option<NumberStep> {
    Some(match arithmetic_operator {
        ArithmeticOperator::AddOperator => NumberStep::AddFloat {
            target_slot,
            left_slot,
            float_bits,
        },
        ArithmeticOperator::SubtractOperator if is_turned => NumberStep::TakeFromFloat {
            target_slot,
            left_slot,
            float_bits,
        },
        ArithmeticOperator::SubtractOperator => NumberStep::AddFloat {
            target_slot,
            left_slot,
            float_bits: (-f64::from_bits(float_bits)).to_bits(),
        },
        ArithmeticOperator::MultiplyOperator => NumberStep::MultiplyFloat {
            target_slot,
            left_slot,
            float_bits,
        },
        ArithmeticOperator::DivideOperator => NumberStep::DivideFloat {
            is_turned,
            target_slot,
            left_slot,
            float_bits,
        },
        _ => return None,
    })
}

/// `target = $left <operator> $right`.
fn create_slot_step(
    arithmetic_operator: ArithmeticOperator,
    [target_slot, left_slot, right_slot]: [StepSlot; 3],
) -> NumberStep {
    match arithmetic_operator {
        ArithmeticOperator::AddOperator => NumberStep::AddSlots {
            target_slot,
            left_slot,
            right_slot,
        },
        ArithmeticOperator::SubtractOperator => NumberStep::SubtractSlots {
            target_slot,
            left_slot,
            right_slot,
        },
        ArithmeticOperator::MultiplyOperator => NumberStep::MultiplySlots {
            target_slot,
            left_slot,
            right_slot,
        },
        ArithmeticOperator::DivideOperator => NumberStep::DivideSlots {
            target_slot,
            left_slot,
            right_slot,
        },
        ArithmeticOperator::ModuloOperator => NumberStep::ModuloSlots {
            target_slot,
            left_slot,
            right_slot,
        },
        _ => NumberStep::ComputeSlots {
            arithmetic_operator,
            target_slot,
            left_slot,
            right_slot,
        },
    }
}

/// `target = $left <operator> <whole number>`; `None` for the one number
/// with no opposite, taken away.
fn create_constant_step(
    arithmetic_operator: ArithmeticOperator,
    [target_slot, left_slot]: [StepSlot; 2],
    right_number: i64,
) -> Option<NumberStep> {
    Some(match arithmetic_operator {
        ArithmeticOperator::AddOperator => NumberStep::AddNumber {
            target_slot,
            left_slot,
            right_number,
        },
        // `-0.0 - 0` is `-0.0`, but `-0.0 + 0` is `0.0`.
        ArithmeticOperator::SubtractOperator if right_number == 0 => return None,
        ArithmeticOperator::SubtractOperator => NumberStep::AddNumber {
            target_slot,
            left_slot,
            right_number: right_number.checked_neg()?,
        },
        ArithmeticOperator::MultiplyOperator => NumberStep::MultiplyNumber {
            target_slot,
            left_slot,
            right_number,
        },
        ArithmeticOperator::DivideOperator | ArithmeticOperator::ModuloOperator => {
            NumberStep::DivideAny {
                target_slot,
                left_slot,
                is_modulo: arithmetic_operator == ArithmeticOperator::ModuloOperator,
                right_number,
            }
        }
        _ => NumberStep::ComputeNumber {
            arithmetic_operator,
            target_slot,
            left_slot,
            right_number,
        },
    })
}

/// A jump on `$left <operator> <value>`, to the first index when
/// the mask of `compare_test` has the answer
/// ([`super::create_jump_mask`]), else to the second. One of two comparisons, `<` and `==`, does for all six: the
/// others turn the sides or the indexes round.
fn create_value_jump(
    CompareTest {
        comparison_operator,
        jump_mask,
    }: CompareTest,
    left_slot: u32,
    right_value: ComparedValue,
    [taken_index, other_index]: [u32; 2],
) -> Option<NumberStep> {
    let is_identical = matches!(
        comparison_operator,
        ComparisonOperator::IsIdentical | ComparisonOperator::NotIdentical
    );
    let right_slot = match right_value {
        ComparedValue::SlotValue(right_slot) => right_slot,
        ComparedValue::WholeNumber(right_number) => {
            return create_number_jump(
                (jump_mask, is_identical),
                find_slots([left_slot])?[0],
                i64::from(right_number),
                [taken_index, other_index],
            );
        }
        ComparedValue::ConstantText(constant_index) => {
            let (equal_index, other_index) = match jump_mask & 0b111 {
                0b010 => (taken_index, other_index),
                0b101 => (other_index, taken_index),
                _ => return None,
            };
            return Some(NumberStep::JumpEqualConstant {
                is_identical,
                left_slot: find_slots([left_slot])?[0],
                constant_index,
                equal_index,
                other_index,
            });
        }
    };
    let [left_slot, right_slot] = find_slots([left_slot, right_slot])?;
    let create_below = |left_slot, right_slot, below_index, other_index| {
        Some(NumberStep::JumpBelowSlot {
            left_slot,
            right_slot,
            below_index,
            other_index,
        })
    };
    let create_equal = |equal_index, other_index| {
        Some(NumberStep::JumpEqualSlot {
            is_identical,
            left_slot,
            right_slot,
            equal_index,
            other_index,
        })
    };
    match jump_mask & 0b111 {
        0b001 => create_below(left_slot, right_slot, taken_index, other_index),
        0b110 => create_below(left_slot, right_slot, other_index, taken_index),
        0b100 => create_below(right_slot, left_slot, taken_index, other_index),
        0b011 => create_below(right_slot, left_slot, other_index, taken_index),
        0b010 => create_equal(taken_index, other_index),
        0b101 => create_equal(other_index, taken_index),
        _ => None,
    }
}

/// [`create_value_jump`] with a number written in the script on the right.
fn create_number_jump(
    (jump_mask, is_identical): (u8, bool),
    left_slot: StepSlot,
    right_number: i64,
    [taken_index, other_index]: [u32; 2],
) -> Option<NumberStep> {
    let create_below = |below_number, below_index, other_index| {
        Some(NumberStep::JumpBelowNumber {
            left_slot,
            is_shifted: below_number != right_number,
            below_index,
            other_index,
            right_number: below_number,
        })
    };
    let create_equal = |equal_index, other_index| {
        Some(NumberStep::JumpEqualNumber {
            is_identical,
            left_slot,
            equal_index,
            other_index,
            right_number,
        })
    };
    match jump_mask & 0b111 {
        0b001 => create_below(right_number, taken_index, other_index),
        0b110 => create_below(right_number, other_index, taken_index),
        // At most a number: below the next one.
        0b011 => create_below(right_number.checked_add(1)?, taken_index, other_index),
        0b100 => create_below(right_number.checked_add(1)?, other_index, taken_index),
        0b010 => create_equal(taken_index, other_index),
        0b101 => create_equal(other_index, taken_index),
        _ => None,
    }
}

/// How many steps of [`run_number_steps`] a loop's turn starts with, at
/// least, for it to be worth going there.
const LEAST_NUMBER_STEPS: usize = 8;

/// The same for a turn that leaves [`run_number_steps`] on its way (an
/// `echo`, a call), when some of its steps take as long there as in the
/// interpreter's loop: it goes there and back on every turn.
const LEAST_STEPS_TO_LEAVE: usize = 24;

/// How many steps of a turn [`starts_with_numbers`] reads.
const MOST_READ_STEPS: usize = 64;

/// Marks the ends of the loops whose turns start with many steps of
/// [`run_number_steps`]'s kinds: they go there. In those turns it marks the
/// random numbers and the texts that many such steps come after, which go
/// there too: a turn that had to leave comes back.
pub(super) fn mark_number_loops(
    step_items: &mut [RunInstruction],
    joined_range: &core::ops::Range<usize>,
) {
    // The loop of numbers knows the steps a joined one took the place of,
    // not the joined one: each is its first step again until the loops
    // are marked, and for good where a turn may run there.
    let joined_steps = split_joined_steps(step_items, joined_range);
    mark_loop_ends(step_items, joined_range);
    mark_found_calls(step_items, joined_range);
    let number_range = find_number_range(step_items).unwrap_or_default();
    for (step_index, step_count, joined_step) in joined_steps {
        if number_range.end <= step_index || step_index + step_count <= number_range.start {
            step_items[step_index] = joined_step;
        }
    }
}

/// Puts back the first step of each joined step [`run_number_steps`] has
/// no step of its own for; the steps after it stayed. Gives the joined
/// steps, each with its index and how many steps it stands for.
fn split_joined_steps(
    step_items: &mut [RunInstruction],
    joined_range: &core::ops::Range<usize>,
) -> super::Vec<(usize, usize, RunInstruction)> {
    let mut joined_steps = super::Vec::new();
    for step_index in joined_range.clone() {
        let joined_step = step_items[step_index];
        let (first_step, step_count) = match joined_step {
            RunInstruction::ChoosePresent {
                checked_slot,
                jump_when,
                ..
            } => (
                RunInstruction::JumpIfPresent {
                    checked_slot,
                    jump_when,
                    target_index: step_index as u32 + 3,
                },
                4,
            ),
            RunInstruction::ChoosePresentItem {
                checked_slot,
                container_slot,
                offset_slot,
                is_key_moved,
                ..
            } => (
                RunInstruction::ReadCharacterSlot {
                    target_slot: checked_slot,
                    container_slot,
                    offset_slot,
                    read_kind: OffsetReadKind::PresentTest,
                    is_key_moved,
                },
                5,
            ),
            #[cfg(not(nphp_runtime))]
            RunInstruction::JoinTwoItems { item_pair, .. }
            | RunInstruction::AddTwoItems { item_pair, .. } => (item_pair.create_read(), 3),
            #[cfg(not(nphp_runtime))]
            RunInstruction::JumpTwoItems { item_pair, .. } => (item_pair.create_read(), 4),
            RunInstruction::JumpCompareLoopEnd {
                comparison_operator,
                jump_when,
                jump_mask,
                variable_slot,
                right_number,
                loop_end_index,
                ..
            } => (
                RunInstruction::JumpCompareNumber {
                    comparison_operator,
                    jump_when,
                    jump_mask,
                    variable_slot,
                    right_number,
                    target_index: loop_end_index,
                },
                1,
            ),
            RunInstruction::CallOwnNumber {
                callee_slot,
                function_number,
                ..
            }
            | RunInstruction::ListFilesInto {
                callee_slot,
                function_number,
                ..
            } => (
                RunInstruction::CopyNumber {
                    target_slot: callee_slot,
                    copied_number: function_number,
                    next_index: step_index as u32 + 1,
                },
                2,
            ),
            _ => continue,
        };
        step_items[step_index] = first_step;
        joined_steps.push((step_index, step_count, joined_step));
    }
    joined_steps
}

/// Marks the ends of the loops whose turns start with many steps of
/// [`run_number_steps`]'s kinds, and in those turns the random numbers and
/// the texts that many such steps come after.
fn mark_loop_ends(step_items: &mut [RunInstruction], joined_range: &core::ops::Range<usize>) {
    // From the last step on: a loop's end comes before what is in it.
    let mut loop_start = usize::MAX;
    for step_index in joined_range.clone().rev() {
        if let Some((target_index, _, _)) = read_loop_end(&step_items[step_index], step_index) {
            let is_long =
                starts_with_numbers(step_items, target_index as usize, LEAST_NUMBER_STEPS);
            if let RunInstruction::IncrementJumpIfBelow { turns_numbers, .. }
            | RunInstruction::IncrementJumpSlots { turns_numbers, .. }
            | RunInstruction::StepThenLoop { turns_numbers, .. }
            | RunInstruction::AddTwiceLoop { turns_numbers, .. }
            | RunInstruction::WalkNext { turns_numbers, .. } = &mut step_items[step_index]
            {
                *turns_numbers = is_long;
            }
            #[cfg(not(nphp_runtime))]
            if let RunInstruction::WalkShared { turns_numbers, .. }
            | RunInstruction::TurnPlainWalk { turns_numbers, .. } = &mut step_items[step_index]
            {
                *turns_numbers = is_long;
            }
            if step_index < loop_start {
                loop_start = usize::MAX;
            }
            loop_start = loop_start.min(target_index as usize);
        }
        if step_index >= loop_start
            && let RunInstruction::RandomFrom { .. } | RunInstruction::PrintText { .. } =
                step_items[step_index]
            && starts_with_numbers(step_items, step_index + 1, LEAST_STEPS_TO_LEAVE)
            && let RunInstruction::RandomFrom { turns_numbers, .. }
            | RunInstruction::PrintText { turns_numbers, .. } = &mut step_items[step_index]
        {
            *turns_numbers = true;
        }
        // So does a jump forward, such as the one past the other functions
        // a call by a worked-out name may be of: the turn left for the name.
        if step_index >= loop_start
            && let RunInstruction::JumpAlways { target_index } = step_items[step_index]
            && target_index as usize > step_index
            && starts_with_numbers(step_items, target_index as usize, LEAST_STEPS_TO_LEAVE)
        {
            step_items[step_index] = RunInstruction::JumpThenTurn { target_index };
        }
        // So does the copy of a closure's function, once the closure is
        // known to be of it.
        #[cfg(not(nphp_runtime))]
        if step_index >= loop_start
            && let RunInstruction::GeneralStep(CodeInstruction::JumpUnlessClosure {
                checked_slot,
                function_index,
                is_named,
                target_index,
            }) = step_items[step_index]
            && starts_with_numbers(step_items, step_index + 1, LEAST_NUMBER_STEPS)
        {
            step_items[step_index] = RunInstruction::LookThenTurn {
                checked_slot,
                function_index,
                is_named,
                target_index,
            };
        }
    }
}

/// Marks the calls by a worked-out name in a loop that have many such
/// steps after them: a turn that leaves [`run_number_steps`] for the call
/// goes back there.
fn mark_found_calls(step_items: &mut [RunInstruction], joined_range: &core::ops::Range<usize>) {
    // Where the loops that end further on start, the first of them.
    let mut loop_start = usize::MAX;
    for step_index in joined_range.clone().rev() {
        let return_index = match step_items[step_index] {
            RunInstruction::IncrementJumpIfBelow { target_index, .. }
            | RunInstruction::IncrementJumpSlots { target_index, .. }
            | RunInstruction::StepThenLoop { target_index, .. }
            | RunInstruction::AddTwiceLoop { target_index, .. }
            | RunInstruction::WalkNext { target_index, .. } => {
                loop_start = loop_start.min(target_index as usize);
                continue;
            }
            RunInstruction::CopyThenCallFound { .. } => step_index + 2,
            RunInstruction::CallFoundSlots { .. } | RunInstruction::CallNamedSlots { .. } => {
                step_index + 1
            }
            _ => continue,
        };
        let is_long = loop_start <= step_index
            && starts_with_numbers(step_items, return_index, LEAST_NUMBER_STEPS);
        if let RunInstruction::CopyThenCallFound { turns_numbers, .. }
        | RunInstruction::CallFoundSlots { turns_numbers, .. }
        | RunInstruction::CallNamedSlots { turns_numbers, .. } = &mut step_items[step_index]
        {
            *turns_numbers = is_long;
        }
    }
}

/// How many steps of numbers a turn has to have for the `host_count` steps
/// in it that need the interpreter: each takes as much longer from this
/// loop as two such steps take less. With one of those in the turn, two
/// elements read and joined or added count for nothing either: the
/// interpreter's loop does the three steps at once.
fn count_lost_steps(host_count: usize, pair_count: usize) -> usize {
    if host_count == 0 {
        return 0;
    }
    2 * host_count + 3 * pair_count
}

/// Whether the interpreter's loop does this step and the two after it at
/// once ([`RunInstruction::JoinTwoItems`]).
#[cfg(not(nphp_runtime))]
fn is_pair_read(step_items: &[RunInstruction], step_index: usize) -> bool {
    matches!(
        step_items.get(step_index..),
        Some([
            RunInstruction::ReadCharacterSlot {
                read_kind: OffsetReadKind::PlainRead,
                ..
            },
            RunInstruction::ReadCharacterSlot {
                read_kind: OffsetReadKind::PlainRead,
                ..
            },
            RunInstruction::JoinTwoParts { .. } | RunInstruction::AddSlots { .. },
            ..
        ])
    )
}

/// Whether the turn that starts at `start_index` has enough steps of this
/// loop's kinds, up to a loop's end or the first step of another kind:
/// `least_count` when none of them takes as long there.
fn starts_with_numbers(
    step_items: &[RunInstruction],
    start_index: usize,
    least_count: usize,
) -> bool {
    let mut step_index = start_index;
    let (mut number_count, mut aside_count) = (0, 0);
    #[cfg_attr(nphp_runtime, expect(unused_mut))]
    let mut host_count = 0;
    #[cfg_attr(nphp_runtime, expect(unused_mut))]
    let mut pair_count = 0;
    let mut has_slow_steps = false;
    // The copy of a closure's function: what it reads of the closure takes
    // a call each in the interpreter's loop, and the end of its slots, often
    // whole numbers, as long in both.
    #[cfg(not(nphp_runtime))]
    let is_after_look = matches!(
        start_index
            .checked_sub(1)
            .and_then(|look_index| step_items.get(look_index)),
        Some(RunInstruction::GeneralStep(
            CodeInstruction::JumpUnlessClosure { .. }
        ))
    );
    for _ in 0..MOST_READ_STEPS {
        if let Some(RunInstruction::AddTwiceLoop { .. }) = step_items.get(step_index) {
            return true;
        }
        let number_step = create_number_step(step_items, step_index, 0);
        if matches!(number_step, NumberStep::LeaveLoop) {
            return number_count >= LEAST_STEPS_TO_LEAVE + count_lost_steps(host_count, pair_count);
        }
        if number_count >= least_count + count_lost_steps(host_count, pair_count) && !has_slow_steps
        {
            return true;
        }
        #[cfg(not(nphp_runtime))]
        let is_body_step = is_after_look
            && (is_closure_step(&number_step)
                || matches!(number_step, NumberStep::UnsetSlot { .. }));
        #[cfg(nphp_runtime)]
        let is_body_step = false;
        has_slow_steps |= is_wide_step(&number_step)
            && !is_body_step
            && !step_items.get(step_index).is_some_and(is_either_step);
        // A look at a switch is gone once the function is on.
        let is_look = matches!(
            step_items.get(step_index),
            Some(
                RunInstruction::GeneralStep(CodeInstruction::JumpUnlessDeclared { .. })
                    | RunInstruction::GeneralStep(CodeInstruction::CheckDeclared { .. })
            )
        );
        if matches!(number_step, NumberStep::RunAside) {
            aside_count += usize::from(!is_look);
        } else {
            number_count += 1;
        }
        #[cfg(not(nphp_runtime))]
        if is_pair_read(step_items, step_index) {
            pair_count += 1;
        }
        // One that needs the interpreter takes longer from here than from
        // its own loop, about as much as a step of numbers takes less.
        #[cfg(not(nphp_runtime))]
        if matches!(number_step, NumberStep::RunHost) {
            number_count -= 1;
            host_count += 1;
            step_index = match step_items.get(step_index) {
                Some(RunInstruction::CallLight { finish_index, .. }) => *finish_index as usize + 1,
                Some(RunInstruction::ChangeNamed { after_index, .. }) => *after_index as usize,
                Some(RunInstruction::CallExtensionJump(extension_step))
                    if extension_step.next_jump != super::NextJump::NoJump =>
                {
                    step_index + 2
                }
                _ => step_index + 1,
            };
            continue;
        }
        // On past the steps it is before, which it leaves aside.
        #[cfg(not(nphp_runtime))]
        if let Some(&RunInstruction::ChooseText { after_index, .. }) = step_items.get(step_index) {
            step_index = after_index as usize;
            continue;
        }
        if let Some(&RunInstruction::AddGlobalJoined { after_index, .. }) =
            step_items.get(step_index)
        {
            step_index = after_index as usize;
            continue;
        }
        step_index = match number_step {
            NumberStep::TurnBelowNumber { .. }
            | NumberStep::TurnBelowSlot { .. }
            | NumberStep::StepThenTurn { .. }
            | NumberStep::WalkNext { .. } => {
                // A whole turn is worth going there however short it is.
                let lost_count = count_lost_steps(host_count, pair_count);
                return 2 * (aside_count + lost_count) < number_count
                    && (least_count == LEAST_NUMBER_STEPS
                        || number_count >= least_count + lost_count);
            }
            NumberStep::RandomAdd { .. }
            | NumberStep::AddTwiceTo { .. }
            | NumberStep::CopyTwoSlots { .. } => step_index + 2,
            NumberStep::AddChain { slot_count, .. } => step_index + slot_count as usize - 1,
            #[cfg(not(nphp_runtime))]
            NumberStep::ReadConstantByte { .. } => step_index + 1,
            #[cfg(not(nphp_runtime))]
            NumberStep::NameType { .. } => step_index + 2,
            #[cfg(not(nphp_runtime))]
            NumberStep::RefillTable { add_count, .. } => step_index + usize::from(add_count) + 2,
            NumberStep::RunItem
            | NumberStep::AppendSlot { .. }
            | NumberStep::ReadPathItem { .. }
            | NumberStep::ChangePathItem { .. } => step_items
                .get(step_index)
                .map_or(step_index, |step_item| find_item_end(step_item, step_index)),
            NumberStep::RefillArray { fill_count, .. } => step_index + usize::from(fill_count) + 2,
            NumberStep::AddTwice { next_index, .. }
            | NumberStep::CopyNumber { next_index, .. }
            | NumberStep::CopySlot { next_index, .. }
            | NumberStep::KeepConstant { next_index, .. }
            | NumberStep::CallNumber { next_index }
            | NumberStep::CallDirect { next_index, .. }
            | NumberStep::RandomFrom { next_index, .. }
            | NumberStep::GoTo { next_index } => next_index as usize,
            // On at what the `if` does, or past it.
            NumberStep::JumpEqualRemainder {
                equal_index,
                other_index,
                ..
            }
            | NumberStep::CopyThenJumpEqual {
                equal_index,
                other_index,
                ..
            } => equal_index.min(other_index) as usize,
            #[cfg(not(nphp_runtime))]
            NumberStep::WalkShared { .. } | NumberStep::TurnPlainWalk { .. } => {
                let lost_count = count_lost_steps(host_count, pair_count);
                return 2 * (aside_count + lost_count) < number_count
                    && (least_count == LEAST_NUMBER_STEPS
                        || number_count >= least_count + lost_count);
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::ChangeShared { after_index, .. } => after_index as usize,
            #[cfg(not(nphp_runtime))]
            NumberStep::UnsetSlots { next_index, .. } => next_index as usize,
            _ => step_index + 1,
        };
    }
    number_count >= LEAST_STEPS_TO_LEAVE + count_lost_steps(host_count, pair_count)
}

/// The float at a place of a list in a slot; `None` for anything else.
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn read_list_float(
    slot_cells: &[ScriptValue],
    container_slot: StepSlot,
    place_index: usize,
) -> Option<f64> {
    let Some(ScriptValue::ArrayItems(array_value)) = slot_cells.get(usize::from(container_slot))
    else {
        return None;
    };
    match array_value.find_view().read_list_items()?.get(place_index) {
        Some(&ScriptValue::FloatNumber(found_float)) => Some(found_float),
        _ => None,
    }
}

/// Gives a slot another kind of value than it has. Slots that hold now a
/// whole number, now a float do so at once; only a string or an array, to
/// be let go of, is for a function out of the loop.
#[inline(always)]
pub(super) fn replace_value(slot_cell: &mut ScriptValue, new_value: ScriptValue) {
    if let ScriptValue::TextString(_) | ScriptValue::ArrayItems(_) = slot_cell {
        release_text(slot_cell);
    }
    // Neither is there now, so nothing is left to let go of.
    slot_cell.write_unheld(new_value);
}

/// The key a step of a path is.
#[inline(always)]
fn find_path_key(key_step: &NumberStep) -> Option<QuickKey> {
    match *key_step {
        NumberStep::PathKey { quick_key } => Some(quick_key),
        _ => None,
    }
}

/// [`read_path_quickly`] for a [`NumberStep::ReadPathItem`], at
/// `path_place`, with the keys of the steps after it.
#[inline(never)]
fn read_number_path(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    path_place: StepPlace<'_>,
) -> bool {
    let NumberStep::ReadPathItem {
        read_kind,
        key_count,
        target_slot,
        container_slot,
        ..
    } = *path_place.read_step()
    else {
        return false;
    };
    read_path_quickly(
        slot_cells,
        constant_values,
        (path_place.read_parts(key_count.into()), find_path_key),
        (target_slot, container_slot, read_kind),
    )
}

/// [`change_path_quickly`] for a [`NumberStep::ChangePathItem`], at
/// `path_place`, with the keys of the steps after it.
#[inline(never)]
fn change_number_path(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    path_place: StepPlace<'_>,
) -> bool {
    let NumberStep::ChangePathItem {
        is_moved,
        key_count,
        container_slot,
        path_action,
        stored_operand,
        ..
    } = *path_place.read_step()
    else {
        return false;
    };
    change_path_quickly(
        slot_cells,
        constant_values,
        (path_place.read_parts(key_count.into()), find_path_key),
        (container_slot, path_action),
        (stored_operand, is_moved),
    )
}

/// [`change_keyed_number`] for a [`NumberStep::ChangePathItem`] of one
/// key at `path_place`, with its key after it.
#[inline(never)]
fn change_keyed_step(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    path_place: StepPlace<'_>,
) -> bool {
    let NumberStep::ChangePathItem {
        key_count: 1,
        container_slot,
        path_action,
        stored_operand,
        ..
    } = *path_place.read_step()
    else {
        return false;
    };
    let [NumberStep::PathKey { quick_key }] = *path_place.read_parts(1) else {
        return false;
    };
    change_keyed_number(
        slot_cells,
        constant_values,
        (container_slot, quick_key),
        (path_action, stored_operand),
    )
}

/// [`add_path_number`] for a [`NumberStep::ChangePathItem`] that adds a
/// number, at `path_place`, with the keys of the steps after
/// it: the whole number the element held before.
#[inline(never)]
fn add_number_path(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    path_place: StepPlace<'_>,
) -> Option<i64> {
    let NumberStep::ChangePathItem {
        key_count,
        container_slot,
        path_action: PathAction::ComputeNumber(ArithmeticOperator::AddOperator),
        stored_operand,
        ..
    } = *path_place.read_step()
    else {
        return None;
    };
    add_path_number(
        slot_cells,
        constant_values,
        (path_place.read_parts(key_count.into()), find_path_key),
        (container_slot, stored_operand),
    )
}

/// Out of the loop: the old value may be a string to free.
#[cold]
#[inline(never)]
fn release_text(slot_cell: &mut ScriptValue) {
    slot_cell.put_unset();
}

/// [`replace_value`] by a whole number, given as it is: a value put in
/// memory in two parts is waited for where it is read as one.
#[inline(never)]
fn replace_with_whole(slot_cell: &mut ScriptValue, new_number: i64) {
    slot_cell.put_whole(new_number);
}

/// A whole number, or `true` and `false` as 1 and 0.
#[inline(always)]
fn read_counted(slot_cells: &[ScriptValue], slot_index: StepSlot) -> Option<i64> {
    slot_cells
        .get(usize::from(slot_index))
        .and_then(read_whole_value)
}

/// A number as a float; `None` for any other value.
#[inline(always)]
fn read_as_float(slot_cells: &[ScriptValue], slot_index: StepSlot) -> Option<f64> {
    match slot_cells.get(usize::from(slot_index)) {
        Some(ScriptValue::FloatNumber(slot_float)) => Some(*slot_float),
        Some(ScriptValue::IntegerNumber(slot_number)) => Some(convert_whole(*slot_number)),
        _ => None,
    }
}

/// Whether a slot has a float.
#[inline(always)]
fn is_float_slot(slot_cells: &[ScriptValue], slot_index: StepSlot) -> bool {
    matches!(
        slot_cells.get(usize::from(slot_index)),
        Some(ScriptValue::FloatNumber(_))
    )
}

/// The sum of an [`NumberStep::AddChain`] with a float in it. Out of the
/// loop, which has no room for what it keeps.
#[inline(never)]
fn add_chain_numbers(slot_cells: &[ScriptValue], slot_items: &[StepSlot]) -> Option<NumberValue> {
    let mut wide_slots = [0; MAX_CHAIN_SLOTS];
    for (wide_slot, &slot_index) in wide_slots.iter_mut().zip(slot_items) {
        *wide_slot = u32::from(slot_index);
    }
    add_slot_numbers(slot_cells, wide_slots.get(..slot_items.len())?)
}

/// Out of the loop, so that no step pays for it: `target = $left
/// <operator> $right` for the values of [`compute_aside`]; `false`, with
/// nothing done, for what the interpreter's loop has to do.
#[cold]
#[inline(never)]
fn compute_other_values(
    slot_cells: &mut [ScriptValue],
    arithmetic_operator: ArithmeticOperator,
    [target_slot, left_slot, right_slot]: [StepSlot; 3],
) -> bool {
    compute_aside(
        slot_cells,
        arithmetic_operator,
        u32::from(target_slot),
        [Ok(u32::from(left_slot)), Ok(u32::from(right_slot))],
    )
    .is_some()
}

/// What [`run_aside_step`] needs of the block.
struct AsideSource<'run> {
    step_items: &'run [RunInstruction],
    constant_values: &'run [ScriptValue],
    /// The constants the script read before, by their place.
    cached_items: &'run [Option<ScriptValue>],
    /// Whether each function is switched on.
    switch_items: &'run [bool],
    /// The names of the script's own variables, when the slots are its.
    global_names: Option<&'run Rc<ScopeNames>>,
    /// Whether the slots are the script's own variables.
    is_script_frame: bool,
    /// [`NumberProgram::first_index`].
    first_index: usize,
    /// Whether random numbers come from a seed's row, which no step
    /// changes. Here, so that the loop has no more to keep.
    is_seeded: bool,
    /// The interpreter whose loop runs, for [`super::run_host_step`].
    #[cfg(not(nphp_runtime))]
    host_pointer: *mut (),
}

/// Runs the interpreter's own step at `step_index`, for one the loop of
/// numbers has no code for or whose values are not whole numbers: the
/// index of the step after it. `None`, with nothing done, for one that
/// needs the interpreter (a message, a step that goes back to an earlier
/// one).
#[inline(never)]
fn run_aside_step(
    slot_cells: &mut [ScriptValue],
    aside_source: &AsideSource<'_>,
    step_index: usize,
) -> Option<usize> {
    let constant_values = aside_source.constant_values;
    let own_index = step_index + aside_source.first_index;
    let (is_taken, taken_index, other_index) = match *aside_source.step_items.get(own_index)? {
        RunInstruction::CopyConstant {
            target_slot,
            constant_index,
        } => {
            copy_constant_into(slot_cells, constant_values, target_slot, constant_index);
            return Some(step_index + 1);
        }
        #[cfg(not(nphp_runtime))]
        RunInstruction::ChooseText {
            condition_slot,
            target_slot,
            true_constant,
            false_constant,
            after_index,
        } => {
            if !choose_text(
                slot_cells,
                constant_values,
                (condition_slot, target_slot),
                [false_constant, true_constant],
            ) {
                return None;
            }
            return (after_index as usize).checked_sub(aside_source.first_index);
        }
        RunInstruction::CopyConstantTo {
            target_slot,
            constant_index,
            next_index,
        } => {
            copy_constant_into(slot_cells, constant_values, target_slot, constant_index);
            return (next_index as usize).checked_sub(aside_source.first_index);
        }
        RunInstruction::AddGlobalJoined {
            constant_index,
            right_slot,
            added_slot,
            after_index,
            ..
        } => {
            let (
                ScriptValue::IntegerNumber(right_number),
                ScriptValue::IntegerNumber(added_number),
            ) = (
                slot_cells.get(right_slot as usize)?,
                slot_cells.get(added_slot as usize)?,
            )
            else {
                return None;
            };
            super::add_joined_number(
                slot_cells,
                aside_source.global_names?,
                constant_values.get(constant_index as usize)?,
                (*right_number, *added_number),
            )?;
            return (after_index as usize).checked_sub(aside_source.first_index);
        }
        // `$GLOBALS['name']` where the script's own variables are these slots.
        #[cfg(not(nphp_runtime))]
        RunInstruction::ReadOwnGlobal {
            target_slot,
            global_slot,
            ..
        } if aside_source.is_script_frame => {
            let found_value = match slot_cells.get_mut(global_slot as usize)?.see_through_mut() {
                ScriptValue::NoValue => return None,
                found_value => found_value.clone(),
            };
            slot_cells
                .get_mut(target_slot as usize)?
                .write_over(found_value);
            return Some(step_index + 1);
        }
        // One with no routine of its own.
        #[cfg(not(nphp_runtime))]
        RunInstruction::CallArray {
            target_slot,
            function_place,
            argument_count,
            call_bits,
            ref argument_items,
        } => {
            let argument_items = &argument_items[..usize::from(argument_count)];
            let array_call = ArrayCall {
                function_number: find_array_number(function_place),
                argument_count: argument_count.into(),
                is_strict: call_bits & STRICT_CALL_BIT != 0,
            };
            let given_value = if is_text_function(array_call.function_number) {
                super::call_text_operands(
                    slot_cells,
                    constant_values,
                    target_slot,
                    array_call,
                    argument_items,
                )?
            } else {
                // Never read: `array_rand` is no step of this loop.
                let mut unused_source = RandomSource::create_from_seed(0);
                call_quick_target(
                    array_call,
                    (&mut *slot_cells, target_slot),
                    constant_values,
                    argument_items,
                    &mut unused_source,
                )?
            };
            release_call_operands(slot_cells, argument_items, call_bits);
            slot_cells[target_slot as usize].write_over(given_value);
            return Some(step_index + 1);
        }
        // Off when the loop's steps were made ([`find_switch_step`]).
        RunInstruction::GeneralStep(CodeInstruction::JumpUnlessDeclared {
            function_index,
            target_index,
        }) => {
            let is_on = *aside_source.switch_items.get(function_index as usize)?;
            (!is_on, target_index as usize, own_index + 1)
        }
        RunInstruction::GeneralStep(CodeInstruction::CheckDeclared { function_index }) => {
            let is_on = *aside_source.switch_items.get(function_index as usize)?;
            return is_on.then_some(step_index + 1);
        }
        RunInstruction::GeneralStep(CodeInstruction::JumpUnlessArray {
            checked_slot,
            target_index,
        }) => {
            let is_array = matches!(
                slot_cells[checked_slot as usize],
                ScriptValue::ArrayItems(_)
            );
            (!is_array, target_index as usize, own_index + 1)
        }
        // Nothing for a string or an array, which no call keeps.
        RunInstruction::GeneralStep(CodeInstruction::KeepDefault { parameter_slot, .. }) => {
            return matches!(
                slot_cells[parameter_slot as usize],
                ScriptValue::TextString(_) | ScriptValue::ArrayItems(_)
            )
            .then_some(step_index + 1);
        }
        RunInstruction::JoinTextSlot {
            target_slot,
            constant_index,
            right_slot,
        } => {
            let ScriptValue::IntegerNumber(right_number) = slot_cells[right_slot as usize] else {
                return None;
            };
            return join_number_into(
                slot_cells,
                constant_values,
                (target_slot, constant_index),
                right_number,
            )
            .then_some(step_index + 1);
        }
        RunInstruction::JumpCompareText { .. } | RunInstruction::JumpCompareSlots { .. } => {
            return compare_aside(slot_cells, aside_source, step_index);
        }
        RunInstruction::JoinParts {
            target_slot,
            ref part_items,
            part_count,
            ..
        } => {
            return join_known_parts(
                slot_cells,
                constant_values,
                target_slot,
                &part_items[..usize::from(part_count)],
            )
            .then_some(step_index + 1);
        }
        RunInstruction::ReadKnownItem {
            target_slot,
            container_slot,
            known_key,
            read_kind,
        } => {
            return read_known_item(
                slot_cells,
                constant_values,
                [target_slot, container_slot],
                (known_key, read_kind),
            )
            .then_some(step_index + 1);
        }
        RunInstruction::WriteKnownItem {
            container_slot,
            known_key,
            stored_operand,
            is_moved,
        } => {
            return write_known_item(
                slot_cells,
                constant_values,
                (container_slot, known_key),
                (stored_operand, is_moved),
            )
            .then_some(step_index + 1);
        }
        RunInstruction::CountSlot {
            target_slot,
            source_slot,
        } => {
            return count_slot_items(slot_cells, [target_slot, source_slot])
                .then_some(step_index + 1);
        }
        RunInstruction::ItemStep(_) => {
            return run_item_quickly(
                slot_cells,
                constant_values,
                aside_source.step_items,
                own_index,
            )
            .map(|next_index| next_index - aside_source.first_index);
        }
        RunInstruction::ReadCharacterAt { container_slot, .. }
        | RunInstruction::ReadCharacterSlot { container_slot, .. }
        | RunInstruction::WriteCharacter { container_slot, .. }
            if matches!(
                slot_cells[container_slot as usize],
                ScriptValue::ArrayItems(_)
            ) =>
        {
            return run_item_quickly(
                slot_cells,
                constant_values,
                aside_source.step_items,
                own_index,
            )
            .map(|next_index| next_index - aside_source.first_index);
        }
        RunInstruction::ReadCharacterSlot {
            target_slot,
            container_slot,
            offset_slot,
            ..
        } => {
            let ScriptValue::IntegerNumber(offset_value) = slot_cells[offset_slot as usize] else {
                return None;
            };
            return read_character_into(slot_cells, [target_slot, container_slot], offset_value)
                .then_some(step_index + 1);
        }
        RunInstruction::WriteCharacter {
            container_slot,
            character_key,
            stored_operand,
            ..
        } => {
            return write_known_character(
                slot_cells,
                constant_values,
                (container_slot, character_key),
                stored_operand,
            )
            .then_some(step_index + 1);
        }
        RunInstruction::AddConstant {
            target_slot,
            left_slot,
            right_number,
            ..
        } => {
            compute_aside(
                slot_cells,
                ArithmeticOperator::AddOperator,
                target_slot,
                [Ok(left_slot), Err(right_number)],
            )?;
            return Some(step_index + 1);
        }
        RunInstruction::ArithmeticConstant {
            arithmetic_operator,
            target_slot,
            left_slot,
            right_number,
        } => {
            compute_aside(
                slot_cells,
                arithmetic_operator,
                target_slot,
                [Ok(left_slot), Err(right_number)],
            )?;
            return Some(step_index + 1);
        }
        RunInstruction::TurnedArithmetic {
            arithmetic_operator,
            target_slot,
            left_number,
            right_slot,
        } => {
            compute_aside(
                slot_cells,
                arithmetic_operator,
                target_slot,
                [Err(left_number), Ok(right_slot)],
            )?;
            return Some(step_index + 1);
        }
        RunInstruction::NotSlot {
            target_slot,
            source_slot,
        } => {
            let is_false = match slot_cells[source_slot as usize] {
                ScriptValue::BooleanValue(boolean_value) => !boolean_value,
                ScriptValue::NullValue => true,
                ScriptValue::IntegerNumber(integer_value) => integer_value == 0,
                _ => return None,
            };
            slot_cells[target_slot as usize].put_boolean(is_false);
            return Some(step_index + 1);
        }
        // `$target = $left === '<string>'`, and the other comparisons with
        // a string written in the script.
        RunInstruction::GeneralStep(CodeInstruction::CompareValues {
            comparison_operator,
            target_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::ConstantItem(constant_index),
        }) => {
            let is_true = compare_any_cells(
                comparison_operator,
                slot_cells.get(left_slot as usize)?,
                constant_values.get(constant_index as usize)?,
            )?;
            replace_value(
                slot_cells.get_mut(target_slot as usize)?,
                ScriptValue::BooleanValue(is_true),
            );
            return Some(step_index + 1);
        }
        RunInstruction::CopyIfMissing {
            checked_slot,
            target_slot,
            source_slot,
            present_index,
            missing_index,
        } => {
            let is_missing = matches!(
                slot_cells.get(checked_slot as usize)?,
                ScriptValue::NoValue | ScriptValue::NullValue
            );
            if is_missing {
                let copied_value = super::view_set_value(slot_cells.get(source_slot as usize)?)?;
                slot_cells
                    .get_mut(target_slot as usize)?
                    .write_over(copied_value);
            }
            (is_missing, missing_index as usize, present_index as usize)
        }
        // Past the comparison it joins, as the next.
        RunInstruction::JumpJoinedText {
            comparison_operator,
            jump_when,
            prefix_index,
            right_slot,
            compared_index,
            target_index,
        } => {
            let is_true = compare_joined_text(
                comparison_operator,
                &constant_values[prefix_index as usize],
                &slot_cells[right_slot as usize],
                &constant_values[compared_index as usize],
            )?;
            (is_true == jump_when, target_index as usize, own_index + 2)
        }
        RunInstruction::JumpTwice {
            first_test,
            second_test,
            is_either,
            first_left,
            first_right,
            second_left,
            second_right,
            target_index,
        } => {
            let is_taken =
                if first_test.test_jump(slot_cells, constant_values, first_left, first_right)? {
                    !is_either
                } else {
                    second_test.test_jump(slot_cells, constant_values, second_left, second_right)?
                };
            (is_taken, target_index as usize, own_index + 2)
        }
        // What the `if` or its `else` does runs as steps of its own.
        RunInstruction::JumpLoopEnd {
            compare_test,
            is_turning: false,
            left_slot,
            right_value,
            then_step,
            else_step,
            else_index,
            loop_end_index,
        } => {
            let is_taken =
                compare_test.test_jump(slot_cells, constant_values, left_slot, right_value)?;
            (
                is_taken,
                match else_step {
                    SmallStep::NoStep => loop_end_index,
                    _ => else_index,
                } as usize,
                match then_step {
                    SmallStep::NoStep => loop_end_index as usize,
                    _ => own_index + 1,
                },
            )
        }
        #[cfg(not(nphp_runtime))]
        RunInstruction::LookThenTurn { .. }
        | RunInstruction::GeneralStep(
            CodeInstruction::JumpUnlessClosure { .. } | CodeInstruction::UseClosure { .. },
        ) => return run_closure_aside(slot_cells, aside_source, own_index),
        _ => return None,
    };
    let found_index = if is_taken { taken_index } else { other_index };
    // Going back is for the loops' ends, which look at the time.
    (found_index > own_index).then(|| found_index - aside_source.first_index)
}

/// [`run_aside_step`] of a step on a closure, whose instruction is at
/// `own_index`: in a long loop with few of them ([`choose_loop`]).
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn run_closure_aside(
    slot_cells: &mut [ScriptValue],
    aside_source: &AsideSource<'_>,
    mut own_index: usize,
) -> Option<usize> {
    use super::closure_steps;

    if let RunInstruction::GeneralStep(CodeInstruction::JumpUnlessClosure {
        checked_slot,
        function_index,
        is_named,
        target_index,
    })
    | RunInstruction::LookThenTurn {
        checked_slot,
        function_index,
        is_named,
        target_index,
    } = *aside_source.step_items.get(own_index)?
    {
        let checked_value = slot_cells.get(checked_slot as usize)?;
        if !closure_steps::calls_function(checked_value, (function_index, is_named)) {
            return (target_index as usize > own_index)
                .then(|| target_index as usize - aside_source.first_index);
        }
        own_index += 1;
        // With the first value the closure has, most often read next.
        if !matches!(
            aside_source.step_items.get(own_index),
            Some(RunInstruction::GeneralStep(CodeInstruction::UseClosure {
                closure_step: ClosureStep::CopyTaken { .. },
                ..
            }))
        ) {
            return Some(own_index - aside_source.first_index);
        }
    }
    let RunInstruction::GeneralStep(CodeInstruction::UseClosure {
        target_slot,
        closure_step,
    }) = *aside_source.step_items.get(own_index)?
    else {
        return None;
    };
    let is_done = match closure_step {
        ClosureStep::CopyTaken {
            closure_slot,
            value_index,
        } => {
            let value_index = value_index as usize;
            match closure_steps::find_taken_number(slot_cells, closure_slot, value_index) {
                Some(taken_number) => {
                    slot_cells
                        .get_mut(target_slot as usize)?
                        .write_over(ScriptValue::IntegerNumber(taken_number));
                    true
                }
                None => {
                    let used_slots = [target_slot, closure_slot];
                    closure_steps::share_taken_reference(slot_cells, used_slots, value_index)
                        || closure_steps::copy_taken_value(slot_cells, used_slots, value_index)
                }
            }
        }
        ClosureStep::CreateClosure {
            function_index,
            first_slot,
            value_count,
            is_arriving: false,
        } => closure_steps::create_own_closure(
            slot_cells,
            [target_slot, first_slot],
            (function_index, value_count as usize),
        ),
        ClosureStep::NameFunction { function_index } => {
            closure_steps::name_own_function(slot_cells, target_slot, function_index)
        }
        ClosureStep::CopyIfSet { source_slot } => {
            closure_steps::copy_set_value(slot_cells, [target_slot, source_slot])
        }
        _ => false,
    };
    // A look that was done is no change: it is done again.
    is_done.then(|| own_index + 1 - aside_source.first_index)
}

/// Runs the interpreter's own call of a function on numbers at
/// `step_index`: `false`, with nothing done, for values that have to be
/// converted, and for a random number without a seed, whose source the
/// loop keeps to itself.
#[inline(never)]
fn call_aside(
    slot_cells: &mut [ScriptValue],
    aside_source: &AsideSource<'_>,
    step_index: usize,
) -> bool {
    let is_known = |function_index: u8| {
        aside_source.is_seeded
            || !crate::number_functions::takes_random_number(-i64::from(function_index))
    };
    // Never read: a number comes from the seed's row, if any.
    let mut unused_source = RandomSource::create_from_seed(0);
    match aside_source
        .step_items
        .get(step_index + aside_source.first_index)
    {
        Some(&RunInstruction::CallNumber {
            target_slot,
            argument_slot,
            function_index,
            argument_count,
            value_operands,
        }) if is_known(function_index) => call_number_operands(
            slot_cells,
            aside_source.constant_values,
            &mut unused_source,
            (target_slot, argument_slot, function_index),
            &value_operands[..argument_count.into()],
        ),
        Some(&RunInstruction::CallNumberSlots {
            target_slot,
            argument_slot,
            argument_count,
            function_index,
            ..
        }) if is_known(function_index) => call_number_cells(
            slot_cells,
            &mut unused_source,
            (target_slot, function_index),
            (argument_slot, argument_count),
        ),
        _ => false,
    }
}

/// A comparison and its jump on values that are not two whole numbers:
/// two numbers at once, others as [`run_aside_step`] does.
#[inline(never)]
fn compare_aside(
    slot_cells: &mut [ScriptValue],
    aside_source: &AsideSource<'_>,
    step_index: usize,
) -> Option<usize> {
    let own_index = step_index + aside_source.first_index;
    let whole_value;
    let (comparison_operator, jump_when, left_slot, right_value, target_index) =
        match *aside_source.step_items.get(own_index)? {
            RunInstruction::JumpCompareSlots {
                comparison_operator,
                jump_when,
                left_slot,
                right_slot,
                target_index,
                ..
            } => (
                comparison_operator,
                jump_when,
                left_slot,
                slot_cells.get(right_slot as usize)?,
                target_index,
            ),
            RunInstruction::JumpCompareNumber {
                comparison_operator,
                jump_when,
                variable_slot,
                right_number,
                target_index,
                ..
            } => {
                whole_value = ScriptValue::IntegerNumber(right_number);
                (
                    comparison_operator,
                    jump_when,
                    variable_slot,
                    &whole_value,
                    target_index,
                )
            }
            RunInstruction::JumpCompareText {
                comparison_operator,
                jump_when,
                left_slot,
                constant_index,
                target_index,
            } => (
                comparison_operator,
                jump_when,
                left_slot,
                aside_source.constant_values.get(constant_index as usize)?,
                target_index,
            ),
            RunInstruction::CompareSlotsInto {
                comparison_operator,
                target_slot,
                left_slot,
                right_slot,
                ..
            } => {
                let is_true = compare_any_cells(
                    comparison_operator,
                    slot_cells.get(left_slot as usize)?,
                    slot_cells.get(right_slot as usize)?,
                )?;
                slot_cells
                    .get_mut(target_slot as usize)?
                    .put_boolean(is_true);
                return Some(step_index + 1);
            }
            _ => return run_aside_step(slot_cells, aside_source, step_index),
        };
    let is_true = compare_any_cells(
        comparison_operator,
        slot_cells.get(left_slot as usize)?,
        right_value,
    )?;
    let found_index = if is_true == jump_when {
        target_index as usize
    } else {
        own_index + 1
    };
    // Going back is for the loops' ends, which look at the time.
    (found_index > own_index).then(|| found_index - aside_source.first_index)
}

/// `target = <left> <operator> <right>`, each side a slot or a whole
/// number, for floats, `true`, `false` and strings of digits, which have no
/// message; `None`, with nothing done, for what the interpreter's loop has
/// to do.
fn compute_aside(
    slot_cells: &mut [ScriptValue],
    arithmetic_operator: ArithmeticOperator,
    target_slot: u32,
    side_items: [Result<u32, i64>; 2],
) -> Option<()> {
    // `<=>` and `xor` ask what a value counts as, and `&`, `|` and `^` of
    // two strings work on their bytes.
    let takes_texts = match arithmetic_operator {
        ArithmeticOperator::OrderOperator | ArithmeticOperator::LogicXorOperator => return None,
        ArithmeticOperator::AddOperator
        | ArithmeticOperator::SubtractOperator
        | ArithmeticOperator::MultiplyOperator
        | ArithmeticOperator::DivideOperator
        | ArithmeticOperator::ModuloOperator => true,
        _ => false,
    };
    let [left_value, right_value] = side_items.map(|side_item| match side_item {
        Ok(slot_index) => match &slot_cells[slot_index as usize] {
            ScriptValue::FloatNumber(slot_float) => ScriptValue::FloatNumber(*slot_float),
            ScriptValue::TextString(slot_text) if takes_texts => {
                read_digit_text(slot_text.find_bytes())
                    .map_or(ScriptValue::NoValue, ScriptValue::IntegerNumber)
            }
            slot_value => read_whole_value(slot_value)
                .map_or(ScriptValue::NoValue, ScriptValue::IntegerNumber),
        },
        Err(whole_number) => ScriptValue::IntegerNumber(whole_number),
    });
    let number_value = match (&left_value, &right_value) {
        (ScriptValue::IntegerNumber(left_number), ScriptValue::IntegerNumber(right_number)) => {
            compute_all_integers(arithmetic_operator, *left_number, *right_number)?
        }
        _ => compute_floats(arithmetic_operator, &left_value, &right_value)?,
    };
    slot_cells[target_slot as usize].write_over(create_number_value(number_value));
    Some(())
}

/// The value of a constant read before, once more in a slot
/// ([`NumberStep::TakeCached`]): `false` for one still to be found.
#[inline(never)]
fn take_cached(
    slot_cells: &mut [ScriptValue],
    cached_items: &[Option<ScriptValue>],
    target_slot: StepSlot,
    cache_index: u32,
) -> bool {
    let (Some(target_cell), Some(Some(cached_value))) = (
        slot_cells.get_mut(usize::from(target_slot)),
        cached_items.get(cache_index as usize),
    ) else {
        return false;
    };
    // A slot that holds that very array already, as a loop that reads the
    // constant on each turn leaves it, stays as it is.
    if let (ScriptValue::ArrayItems(target_array), ScriptValue::ArrayItems(cached_array)) =
        (&*target_cell, cached_value)
        && target_array.is_same_block(cached_array)
    {
        return true;
    }
    target_cell.put_copy(cached_value);
    true
}

/// A constant into a variable that the next step adds to
/// ([`NumberStep::TakeConstant`]).
#[inline(never)]
fn take_constant(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    target_slot: StepSlot,
    constant_index: u32,
) {
    if matches!(
        constant_values.get(constant_index as usize),
        Some(ScriptValue::TextString(_))
    ) && let Some(constant_part) =
        PartOperand::create_part(ValueOperand::ConstantItem(constant_index))
        && join_known_parts(
            slot_cells,
            constant_values,
            u32::from(target_slot),
            &[constant_part],
        )
    {
        return;
    }
    copy_constant_into(
        slot_cells,
        constant_values,
        u32::from(target_slot),
        constant_index,
    );
}

/// [`NumberStep::CheckSlot`] of a value that is no whole number, or that
/// becomes a string: `None`, with nothing done, for one PHP says something
/// about.
#[inline(never)]
fn check_other_value(slot_cells: &mut [ScriptValue], number_step: &NumberStep) -> Option<()> {
    let &NumberStep::CheckSlot {
        is_loose,
        kind_mask,
        target_slot,
        source_slot,
        ..
    } = number_step
    else {
        return None;
    };
    if find_kind_bit(slot_cells.get(usize::from(source_slot))?) & kind_mask != 0 {
        if target_slot == source_slot {
            return Some(());
        }
        return copy_other_value(slot_cells, target_slot, source_slot);
    }
    convert_slot_value(
        slot_cells,
        [u32::from(target_slot), u32::from(source_slot)],
        TypeSet::find_mask_types(kind_mask),
        is_loose,
    )
    .then_some(())
}

/// The short string `<text> . $number` of a [`NumberStep::JoinTextNumber`]
/// or a [`NumberStep::CompareTextNumber`]; `None` for any other value than
/// a whole number of up to four digits.
#[cfg(not(nphp_runtime))]
#[inline(always)]
fn pack_text_number(
    slot_cells: &[ScriptValue],
    packed_text: u64,
    number_slot: StepSlot,
) -> Option<TinyText> {
    match slot_cells.get(usize::from(number_slot))? {
        &ScriptValue::IntegerNumber(whole_number @ 0..=9999) => {
            Some(TinyText::join_number(packed_text, whole_number as u32))
        }
        _ => None,
    }
}

/// [`NumberStep::JoinTextNumber`]: `false`, with nothing done, for a value
/// it isn't for and a target that has no such string of its own.
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn join_text_number(
    slot_cells: &mut [ScriptValue],
    [target_slot, number_slot]: [StepSlot; 2],
    packed_text: u64,
) -> bool {
    let Some(tiny_text) = pack_text_number(slot_cells, packed_text, number_slot) else {
        return false;
    };
    match slot_cells.get_mut(usize::from(target_slot)) {
        Some(ScriptValue::TextString(target_text)) => target_text.replace_tiny(tiny_text),
        _ => false,
    }
}

/// The target and the two parts of the string a
/// [`NumberStep::JoinTextNumber`] or a [`NumberStep::CompareTextNumber`]
/// is for, as the step it stands for has them.
#[cfg(not(nphp_runtime))]
#[inline(always)]
fn find_text_parts(
    aside_source: &AsideSource<'_>,
    step_index: usize,
) -> Option<(u32, [PartOperand; 2])> {
    let own_index = step_index + aside_source.first_index;
    Some(match aside_source.step_items.get(own_index)? {
        &RunInstruction::JoinTextSlot {
            target_slot,
            constant_index,
            right_slot,
        } => (
            target_slot,
            [
                PartOperand::create_part(ValueOperand::ConstantItem(constant_index))?,
                PartOperand::create_part(ValueOperand::SlotValue(right_slot))?,
            ],
        ),
        &RunInstruction::JoinTwoParts {
            target_slot,
            left_part,
            right_part,
        } => (target_slot, [left_part, right_part]),
        RunInstruction::JoinParts {
            target_slot,
            part_items,
            ..
        } => (*target_slot, [*part_items.first()?, *part_items.get(1)?]),
        _ => return None,
    })
}

/// [`NumberStep::JoinTextNumber`] of any other value, or for a target that
/// has no such string yet: `false`, with nothing done, for what the
/// interpreter's loop has to do.
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn join_text_value(
    slot_cells: &mut [ScriptValue],
    aside_source: &AsideSource<'_>,
    step_index: usize,
) -> bool {
    find_text_parts(aside_source, step_index).is_some_and(|(target_slot, part_items)| {
        join_known_parts(
            slot_cells,
            aside_source.constant_values,
            target_slot,
            &part_items,
        )
    })
}

/// [`compare_text_number`] for any other value.
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn compare_text_value(
    slot_cells: &[ScriptValue],
    aside_source: &AsideSource<'_>,
    (step_index, compared_slot): (usize, StepSlot),
) -> Option<bool> {
    let (_, part_items) = find_text_parts(aside_source, step_index)?;
    compare_joined_parts(
        slot_cells,
        aside_source.constant_values,
        &part_items,
        compared_slot,
    )
}

/// Whether `$compared` is the string of a
/// [`NumberStep::CompareTextNumber`]; `None` for values it isn't for.
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn compare_text_number(
    slot_cells: &[ScriptValue],
    [compared_slot, number_slot]: [StepSlot; 2],
    packed_text: u64,
) -> Option<bool> {
    let tiny_text = pack_text_number(slot_cells, packed_text, number_slot)?;
    match slot_cells.get(usize::from(compared_slot))? {
        ScriptValue::TextString(compared_text) => Some(tiny_text.is_text(compared_text)),
        _ => None,
    }
}

/// [`NumberStep::JoinManyParts`]: the step to go on at. A string that is
/// only compared with another is not made: past the comparison too then.
/// `None`, with nothing done, for what the interpreter's loop has to do.
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn join_many_parts(
    slot_cells: &mut [ScriptValue],
    aside_source: &AsideSource<'_>,
    step_index: usize,
) -> Option<usize> {
    let own_index = step_index + aside_source.first_index;
    let RunInstruction::JoinParts {
        target_slot,
        part_items,
        part_count,
        ..
    } = aside_source.step_items.get(own_index)?
    else {
        return None;
    };
    let part_items = part_items.get(..usize::from(*part_count))?;
    if let Some(&RunInstruction::CompareSlotsInto {
        is_side_joined: true,
        comparison_operator,
        target_slot: compared_target,
        left_slot,
        right_slot,
        ..
    }) = aside_source.step_items.get(own_index + 1)
    {
        let compared_slot = if left_slot == *target_slot {
            right_slot
        } else {
            left_slot
        };
        if let ScriptValue::TextString(compared_text) = slot_cells.get(compared_slot as usize)?
            && let Some(is_same) = compare_many_parts(
                slot_cells,
                aside_source.constant_values,
                part_items,
                compared_text,
            )
        {
            slot_cells
                .get_mut(compared_target as usize)?
                .put_boolean(is_same == (comparison_operator == ComparisonOperator::IsIdentical));
            return Some(step_index + 2);
        }
    }
    // Not back to an earlier step: that one looks at the time.
    if let Some(&RunInstruction::JumpCompareSlots {
        is_side_joined: true,
        comparison_operator,
        jump_when,
        left_slot,
        right_slot,
        target_index,
        ..
    }) = aside_source.step_items.get(own_index + 1)
        && target_index as usize > own_index
    {
        let compared_slot = if left_slot == *target_slot {
            right_slot
        } else {
            left_slot
        };
        if let ScriptValue::TextString(compared_text) = slot_cells.get(compared_slot as usize)?
            && let Some(is_same) = compare_many_parts(
                slot_cells,
                aside_source.constant_values,
                part_items,
                compared_text,
            )
        {
            let is_true = is_same == (comparison_operator == ComparisonOperator::IsIdentical);
            return Some(if is_true == jump_when {
                target_index as usize - aside_source.first_index
            } else {
                step_index + 2
            });
        }
    }
    join_known_parts(
        slot_cells,
        aside_source.constant_values,
        *target_slot,
        part_items,
    )
    .then_some(step_index + 1)
}

/// [`NumberStep::JoinParts`], as [`join_known_parts`] does it.
#[inline(never)]
fn join_step_parts(
    slot_cells: &mut [ScriptValue],
    aside_source: &AsideSource<'_>,
    number_step: &NumberStep,
) -> bool {
    let NumberStep::JoinParts {
        part_count,
        target_slot,
        part_items,
        ..
    } = number_step
    else {
        return false;
    };
    join_known_parts(
        slot_cells,
        aside_source.constant_values,
        u32::from(*target_slot),
        part_items
            .get(..usize::from(*part_count))
            .unwrap_or_default(),
    )
}

/// [`NumberStep::RefillAppend`]: how many steps it did, the one of the
/// list alone (1) or both, with the key of the second (3); 0, with
/// nothing done, where the container has no list of its own for the values.
#[inline(never)]
fn refill_then_append(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    [container_slot, source_slot]: [StepSlot; 2],
    constant_index: u32,
) -> usize {
    let added_item = match slot_cells.get(usize::from(source_slot)) {
        Some(&ScriptValue::IntegerNumber(source_number)) => Some(create_number_item(source_number)),
        _ => None,
    };
    let (Some(ScriptValue::ArrayItems(held_array)), Some(ScriptValue::ArrayItems(written_array))) = (
        slot_cells.get_mut(usize::from(container_slot)),
        constant_values.get(constant_index as usize),
    ) else {
        return 0;
    };
    match held_array.refill_then_add(written_array.find_view(), added_item) {
        2 => 3,
        done_count => done_count,
    }
}

/// [`NumberStep::UnsetSlots`].
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn unset_body_slots(
    slot_cells: &mut [ScriptValue],
    variable_slots: [StepSlot; MOST_UNSET_SLOTS],
    kept_rooms: u8,
) {
    for (slot_place, variable_slot) in variable_slots.into_iter().enumerate() {
        if variable_slot == NO_READ_SLOT {
            return;
        }
        match slot_cells.get_mut(usize::from(variable_slot)) {
            Some(slot_cell) => end_slot_value(slot_cell, kept_rooms >> slot_place & 1 != 0),
            None => return,
        }
    }
}

/// [`unset_slot_value`], at once for what has nothing to free.
#[cfg(not(nphp_runtime))]
#[inline(always)]
fn end_slot_value(slot_cell: &mut ScriptValue, keeps_room: bool) {
    match slot_cell {
        ScriptValue::NoValue => {}
        ScriptValue::IntegerNumber(_) => *slot_cell = ScriptValue::NoValue,
        ScriptValue::SharedValue(_) => {
            if let ScriptValue::SharedValue(shared_value) =
                core::mem::replace(slot_cell, ScriptValue::NoValue)
            {
                shared_value.end_quickly();
            }
        }
        ScriptValue::ClosureItem(_) => {
            if let ScriptValue::ClosureItem(closure_value) =
                core::mem::replace(slot_cell, ScriptValue::NoValue)
            {
                closure_value.end_quickly();
            }
        }
        _ => unset_body_slot(slot_cell, keeps_room),
    }
}

/// The ends of several slots that come one after the other, with the jump
/// after them, as one step; `None` for one slot alone.
#[cfg(not(nphp_runtime))]
fn join_slot_ends(number_steps: &[NumberStep], step_index: usize) -> Option<NumberStep> {
    let mut variable_slots = [NO_READ_SLOT; MOST_UNSET_SLOTS];
    let mut kept_rooms = 0;
    let mut slot_count = 0;
    while let Some(&NumberStep::UnsetSlot {
        keeps_room,
        variable_slot,
    }) = number_steps.get(step_index + slot_count)
        && slot_count < MOST_UNSET_SLOTS
        && variable_slot != NO_READ_SLOT
    {
        variable_slots[slot_count] = variable_slot;
        kept_rooms |= u8::from(keeps_room) << slot_count;
        slot_count += 1;
    }
    if slot_count == 0 {
        return None;
    }
    let after_index = step_index + slot_count;
    let next_index = match number_steps.get(after_index) {
        Some(&NumberStep::GoTo { next_index }) if next_index as usize > after_index => next_index,
        _ if slot_count > 1 => after_index as u32,
        _ => return None,
    };
    Some(NumberStep::UnsetSlots {
        kept_rooms,
        variable_slots,
        next_index,
    })
}

/// The look at a closure at `step_index` with the copy after it of a value
/// the closure has.
#[cfg(not(nphp_runtime))]
fn join_taken_copy(number_steps: &[NumberStep], step_index: usize) -> Option<NumberStep> {
    let NumberStep::LookClosure {
        checked_slot,
        is_named,
        function_index,
        other_index,
    } = *number_steps.get(step_index)?
    else {
        return None;
    };
    match *number_steps.get(step_index + 1)? {
        NumberStep::CopyTaken {
            target_slot,
            closure_slot,
            value_index,
        } if closure_slot == checked_slot && target_slot != checked_slot => {
            Some(NumberStep::LookThenCopy {
                checked_slot,
                is_named,
                target_slot,
                value_index,
                function_index,
                other_index,
            })
        }
        _ => None,
    }
}

/// [`unset_slot_value`], out of the loop.
#[inline(never)]
fn unset_body_slot(slot_cell: &mut ScriptValue, keeps_room: bool) {
    unset_slot_value(slot_cell, keeps_room);
}

/// [`NumberStep::MoveSlot`] of a value that is no whole number.
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn move_other_value(slot_cells: &mut [ScriptValue], [target_slot, source_slot]: [StepSlot; 2]) {
    let moved_value = slot_cells[usize::from(source_slot)].take_value();
    slot_cells[usize::from(target_slot)].write_over(moved_value);
}

/// [`copy_other_value`] of a [`NumberStep::CopySlot`].
#[inline(never)]
fn copy_step_value(slot_cells: &mut [ScriptValue], number_step: &NumberStep) -> Option<()> {
    let &NumberStep::CopySlot {
        target_slot,
        source_slot,
        ..
    } = number_step
    else {
        return None;
    };
    copy_other_value(slot_cells, target_slot, source_slot)
}

/// A copy of a value that is no number: `None` for a variable with no
/// value, which warns.
#[inline(never)]
fn copy_other_value(
    slot_cells: &mut [ScriptValue],
    target_slot: StepSlot,
    source_slot: StepSlot,
) -> Option<()> {
    let copied_value = match slot_cells.get(usize::from(source_slot))? {
        ScriptValue::NoValue => return None,
        source_value => source_value.clone(),
    };
    slot_cells
        .get_mut(usize::from(target_slot))?
        .write_over(copied_value);
    Some(())
}

/// In what [`list_accepted_types`] gives: a string has to be read.
const READS_TEXT_BIT: u16 = 1 << 15;

/// The types a test of one finds, each the bit
/// [`ScriptValue::find_type_bit`] gives.
fn list_accepted_types(cast_kind: CastKind) -> u16 {
    use crate::script_value::type_bits::*;
    match cast_kind {
        CastKind::NullTest => NULL_BIT,
        CastKind::BooleanTest => BOOLEAN_BIT,
        CastKind::IntegerTest => INTEGER_BIT,
        CastKind::FloatTest => FLOAT_BIT,
        CastKind::TextTest => TEXT_BIT,
        CastKind::ArrayTest | CastKind::CountableTest => ARRAY_BIT,
        CastKind::ObjectTest => CLOSURE_BIT,
        CastKind::ScalarTest => BOOLEAN_BIT | INTEGER_BIT | FLOAT_BIT | TEXT_BIT,
        CastKind::NumericTest => INTEGER_BIT | FLOAT_BIT | READS_TEXT_BIT,
        CastKind::AnyTest => !(MISSING_BIT | SHARED_BIT | READS_TEXT_BIT),
        _ => 0,
    }
}

/// Whether a value is of one of the types; `None` when its type alone
/// doesn't say it.
#[inline(always)]
fn test_accepted_type(source_value: &ScriptValue, accepted_types: u16) -> Option<bool> {
    use crate::script_value::type_bits::*;
    const _: () = assert!(READS_TEXT_BIT >> 10 == TEXT_BIT);
    let type_bit = source_value.find_type_bit();
    let unknown_types = MISSING_BIT | SHARED_BIT | (accepted_types & READS_TEXT_BIT) >> 10;
    (type_bit & unknown_types == 0).then_some(type_bit & accepted_types != 0)
}

/// [`test_accepted_type`] where the type alone doesn't say it: a reference,
/// or a string that may read as a number. `None` for a variable with no
/// value, which warns.
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn test_any_type(source_value: &ScriptValue, cast_kind: CastKind) -> Option<bool> {
    if matches!(source_value, ScriptValue::NoValue) {
        return None;
    }
    match cast_value(cast_kind, source_value.view_value(), &NoticeList::default())? {
        ValueView::BooleanValue(is_true) => Some(is_true),
        _ => None,
    }
}

/// `target = (<type>) $source`, for the values a cast says nothing about;
/// `None`, with nothing done, for the others and past a memory limit.
#[inline(never)]
fn cast_slot_value(
    slot_cells: &mut [ScriptValue],
    cast_kind: CastKind,
    target_slot: StepSlot,
    source_slot: StepSlot,
) -> Option<()> {
    let source_value = slot_cells.get(usize::from(source_slot))?;
    let cast_result = match (cast_kind, source_value) {
        (CastKind::IntegerNumber, ScriptValue::FloatNumber(source_float)) => {
            if !is_integer_range(*source_float) {
                return None;
            }
            ScriptValue::IntegerNumber(*source_float as i64)
        }
        (CastKind::IntegerNumber, ScriptValue::TextString(source_text)) => {
            let text_bytes = source_text.find_bytes();
            match read_first_digits(text_bytes) {
                Some(whole_number) => ScriptValue::IntegerNumber(whole_number),
                None => cast_plain_text(cast_kind, text_bytes)?,
            }
        }
        (CastKind::FloatNumber, ScriptValue::FloatNumber(source_float)) => {
            ScriptValue::FloatNumber(*source_float)
        }
        (CastKind::FloatNumber, ScriptValue::TextString(source_text)) => {
            cast_plain_text(cast_kind, source_text.find_bytes())?
        }
        (CastKind::BooleanValue, ScriptValue::FloatNumber(source_float)) => {
            if source_float.is_nan() {
                return None;
            }
            ScriptValue::BooleanValue(*source_float != 0.0)
        }
        (CastKind::BooleanValue, ScriptValue::TextString(source_text)) => {
            ScriptValue::BooleanValue(!matches!(source_text.find_bytes(), b"" | b"0"))
        }
        // `(string)` of a string shares it.
        (CastKind::TextBytes, ScriptValue::TextString(source_text)) => {
            ScriptValue::TextString(source_text.clone())
        }
        (CastKind::TextBytes, ScriptValue::IntegerNumber(source_number)) => {
            let mut integer_buffer = [0; 20];
            let text_bytes = format_integer(*source_number, &mut integer_buffer);
            let target_value = slot_cells.get_mut(usize::from(target_slot))?;
            return write_joined_text(target_value, &[text_bytes], text_bytes.len()).then_some(());
        }
        (CastKind::TextBytes | CastKind::ArrayItems | CastKind::OwnKey, _) => return None,
        (CastKind::JoinedPart, ScriptValue::TextString(_) | ScriptValue::IntegerNumber(_)) => {
            source_value.clone()
        }
        (CastKind::JoinedPart, _) => return None,
        // A variable with no value warns.
        (_, ScriptValue::NoValue) if cast_kind.is_type_test() => return None,
        (_, tested_value) if cast_kind.is_type_test() => {
            match cast_value(cast_kind, tested_value.view_value(), &NoticeList::default())? {
                ValueView::BooleanValue(is_true) => ScriptValue::BooleanValue(is_true),
                _ => return None,
            }
        }
        (CastKind::TypeNumber, ScriptValue::NoValue) => return None,
        (CastKind::TypeNumber, named_value) => {
            ScriptValue::IntegerNumber(named_value.view_value().find_type_number())
        }
        (_, other_value) => {
            let whole_number = match other_value {
                ScriptValue::NullValue => 0,
                _ => read_whole_value(other_value)?,
            };
            match cast_kind {
                CastKind::IntegerNumber => ScriptValue::IntegerNumber(whole_number),
                CastKind::FloatNumber => ScriptValue::FloatNumber(convert_whole(whole_number)),
                _ => ScriptValue::BooleanValue(whole_number != 0),
            }
        }
    };
    slot_cells
        .get_mut(usize::from(target_slot))?
        .write_over(cast_result);
    Some(())
}

/// `(int)` or `(float)` of a string: neither says anything.
fn cast_plain_text(cast_kind: CastKind, text_bytes: &[u8]) -> Option<ScriptValue> {
    match cast_value(
        cast_kind,
        ValueView::TextBytes(text_bytes),
        &NoticeList::default(),
    )? {
        ValueView::IntegerNumber(whole_number) => Some(ScriptValue::IntegerNumber(whole_number)),
        ValueView::FloatNumber(float_number) => Some(ScriptValue::FloatNumber(float_number)),
        _ => None,
    }
}

/// `left <operator> right` on two values of any type; `None` when one is
/// a variable with no value, which warns.
#[inline(always)]
fn compare_any_cells(
    comparison_operator: ComparisonOperator,
    left_cell: &ScriptValue,
    right_cell: &ScriptValue,
) -> Option<bool> {
    match (left_cell, right_cell) {
        (ScriptValue::TextString(left_text), ScriptValue::TextString(right_text)) => Some(
            compare_text_values(comparison_operator, left_text, right_text),
        ),
        (ScriptValue::BooleanValue(is_left), ScriptValue::BooleanValue(is_right)) => {
            let jump_mask = create_jump_mask(comparison_operator, true);
            Some(is_jump_taken(
                jump_mask,
                i64::from(*is_left),
                i64::from(*is_right),
            ))
        }
        (ScriptValue::NullValue, ScriptValue::NullValue) => Some(is_jump_taken(
            create_jump_mask(comparison_operator, true),
            0,
            0,
        )),
        (ScriptValue::IntegerNumber(left_integer), ScriptValue::FloatNumber(right_float)) => {
            let left_float = convert_whole(*left_integer);
            Some(compare_any_floats(
                comparison_operator,
                left_float,
                *right_float,
                false,
            ))
        }
        (ScriptValue::FloatNumber(left_float), ScriptValue::IntegerNumber(right_integer)) => {
            let right_float = convert_whole(*right_integer);
            Some(compare_any_floats(
                comparison_operator,
                *left_float,
                right_float,
                false,
            ))
        }
        _ => compare_present_cells(comparison_operator, left_cell, right_cell),
    }
}

/// [`jump_equal_step`] on two values that are not plain ones of one kind.
#[inline(never)]
fn jump_any_equal(
    is_identical: bool,
    (left_cell, right_cell): (&ScriptValue, &ScriptValue),
    (equal_index, other_index): (u32, u32),
) -> Option<u32> {
    let comparison_operator = if is_identical {
        ComparisonOperator::IsIdentical
    } else {
        ComparisonOperator::IsEqual
    };
    let is_equal = match (left_cell, right_cell) {
        // A whole number and a string of digits (`5 == '5'`).
        (ScriptValue::IntegerNumber(whole_value), ScriptValue::TextString(digit_text))
        | (ScriptValue::TextString(digit_text), ScriptValue::IntegerNumber(whole_value))
            if let Some(text_value) = read_digit_text(digit_text.find_bytes()) =>
        {
            !is_identical && *whole_value == text_value
        }
        _ => compare_any_cells(comparison_operator, left_cell, right_cell)?,
    };
    if is_equal {
        return Some(equal_index);
    }
    core::hint::cold_path();
    Some(other_index)
}

/// Where a [`NumberStep::JumpEqualSlot`] or a
/// [`NumberStep::JumpEqualConstant`] goes on, on values of any kinds;
/// `None` when one is a variable with no value, which warns. It is given
/// the step and gives the next one, as the loop has both at hand: its own
/// values stay in registers.
#[inline(never)]
fn jump_equal_step(
    slot_cells: &[ScriptValue],
    aside_source: &AsideSource<'_>,
    number_step: &NumberStep,
) -> Option<u32> {
    let (is_identical, left_slot, right_cell, equal_index, other_index) = match *number_step {
        NumberStep::JumpEqualSlot {
            is_identical,
            left_slot,
            right_slot,
            equal_index,
            other_index,
        } => (
            is_identical,
            left_slot,
            slot_cells.get(usize::from(right_slot))?,
            equal_index,
            other_index,
        ),
        NumberStep::JumpEqualConstant {
            is_identical,
            left_slot,
            constant_index,
            equal_index,
            other_index,
        } => (
            is_identical,
            left_slot,
            aside_source.constant_values.get(constant_index as usize)?,
            equal_index,
            other_index,
        ),
        _ => return None,
    };
    let left_cell = slot_cells.get(usize::from(left_slot))?;
    // Most values compared are plain; strings and values of two kinds go to
    // a function of their own, so that these need no register saved.
    let is_equal = match (left_cell, right_cell) {
        (&ScriptValue::FloatNumber(left_float), &ScriptValue::FloatNumber(right_float)) => {
            left_float == right_float
        }
        (&ScriptValue::BooleanValue(is_left), &ScriptValue::BooleanValue(is_right)) => {
            is_left == is_right
        }
        (ScriptValue::NullValue, ScriptValue::NullValue) => true,
        // Equal as floats, and of two types.
        (&ScriptValue::FloatNumber(float_value), &ScriptValue::IntegerNumber(whole_value))
        | (&ScriptValue::IntegerNumber(whole_value), &ScriptValue::FloatNumber(float_value)) => {
            !is_identical && float_value == convert_whole(whole_value)
        }
        _ => {
            return jump_any_equal(
                is_identical,
                (left_cell, right_cell),
                (equal_index, other_index),
            );
        }
    };
    // A branch, not a choice of two numbers, which the processor would wait
    // for before it knows the step that comes next.
    if is_equal {
        return Some(equal_index);
    }
    core::hint::cold_path();
    Some(other_index)
}

/// The quotient, rounded toward zero, and the remainder, which has the
/// left number's sign; `None` for a division by zero and for the one
/// quotient past 64 bits. Numbers that fit 32 bits without their signs
/// are divided as such: a 64-bit division takes several times as long on
/// many processors, and numbers of either sign take the same way.
#[inline(always)]
fn divide_integers(left_number: i64, right_number: i64) -> Option<(i64, i64)> {
    let (left_size, right_size) = (left_number.unsigned_abs(), right_number.unsigned_abs());
    if let (Ok(left_size), Ok(right_size)) = (u32::try_from(left_size), u32::try_from(right_size)) {
        let quotient_size = i64::from(left_size.checked_div(right_size)?);
        let remainder_size = i64::from(left_size % right_size);
        // All ones for a number below zero, else 0: `(n ^ -1) + 1` is `-n`.
        let (left_sign, right_sign) = (left_number >> 63, right_number >> 63);
        let quotient_sign = left_sign ^ right_sign;
        return Some((
            (quotient_size ^ quotient_sign) - quotient_sign,
            (remainder_size ^ left_sign) - left_sign,
        ));
    }
    Some((
        left_number.checked_div(right_number)?,
        left_number.checked_rem(right_number)?,
    ))
}

/// What `/` gives, with [`divide_integers`].
#[inline(always)]
fn compute_quotient(left_number: i64, right_number: i64) -> Option<NumberValue> {
    let (quotient_number, remainder_number) = divide_integers(left_number, right_number)?;
    Some(if remainder_number == 0 {
        NumberValue::IntegerNumber(quotient_number)
    } else {
        NumberValue::FloatNumber(convert_whole(left_number) / convert_whole(right_number))
    })
}

/// Runs the loop's steps from the one at `start_index` on, up to one that
/// isn't of its kinds, or whose values aren't: gives that one and those
/// after it, with nothing of it done. So it does before a jump too when a
/// script may have passed its time limit, which the interpreter's loop
/// looks at: where the script stops is that loop's to find.
///
/// # Safety
/// The slots are those of the frame that runs, which nothing else uses
/// until this ends but [`super::run_host_step`], given `host_pointer`: the
/// interpreter whose frame that is.
#[inline(always)]
pub(super) unsafe fn run_number_steps<'run>(
    slot_pointer: *mut [ScriptValue],
    random_source: &mut RandomSource,
    (program_list, block_index): (&NumberProgramList, usize),
    (step_items, constant_values, cached_items): (
        &'run [RunInstruction],
        &[ScriptValue],
        &[Option<ScriptValue>],
    ),
    (switch_items, global_names, is_script_frame): (&[bool], Option<&Rc<ScopeNames>>, bool),
    start_index: u32,
    #[cfg(not(nphp_runtime))] host_pointer: *mut (),
) -> &'run [RunInstruction] {
    // Written once, for the program's making too: this runs at each call
    // that leaves the loop of numbers and comes back.
    let mut aside_source = AsideSource {
        step_items,
        constant_values,
        cached_items,
        switch_items,
        global_names,
        is_script_frame,
        first_index: 0,
        is_seeded: crate::seeded_source::is_seeded(),
        #[cfg(not(nphp_runtime))]
        host_pointer,
    };
    let number_program = program_list.find_program(block_index, &aside_source);
    aside_source.first_index = number_program.first_index as usize;
    // Code from `eval` in a compiled program has the one loop for both, for
    // the program's size.
    #[cfg(not(nphp_runtime))]
    let turn_steps = match number_program.step_loop {
        StepLoop::FewSteps => turn_number_steps::<false, false>,
        StepLoop::WideLoop => turn_number_steps::<true, false>,
        StepLoop::ClosureLoop => turn_number_steps::<true, true>,
    };
    #[cfg(nphp_runtime)]
    let turn_steps = turn_number_steps::<true, false>;
    let left_index = turn_steps(
        slot_pointer,
        &number_program.number_steps,
        start_index.wrapping_sub(number_program.first_index) as usize,
        random_source,
        &aside_source,
    );
    // An index before the first step wrapped: it wraps back.
    let left_index = (left_index as u32).wrapping_add(number_program.first_index);
    step_items.get(left_index as usize..).unwrap_or_default()
}

/// The loop of [`run_number_steps`]: the index of the step it leaves at.
/// On its own, so that it has nothing to keep but what every step needs:
/// with the rest beside them, those waited on the stack.
#[inline(never)]
fn turn_number_steps<const IS_WIDE: bool, const HAS_CLOSURES: bool>(
    slot_pointer: *mut [ScriptValue],
    number_steps: &[NumberStep],
    start_index: usize,
    random_source: &mut RandomSource,
    aside_source: &AsideSource<'_>,
) -> usize {
    // Safety: the promise of [`run_number_steps`]'s caller.
    #[cfg_attr(nphp_runtime, expect(unused_mut))]
    let mut slot_cells = LoopSlots::create_slots(unsafe { &mut *slot_pointer });
    let mut step_source = random_source.clone();
    let Some(mut step_place) = StepPlace::create_place(number_steps, start_index) else {
        return start_index;
    };
    // A jump out of the steps: where to. No place is.
    let mut left_index = usize::MAX;
    'step_loop: loop {
        // The step whose jumps are taken, wherever the arm has gone on to.
        let mut this_place = step_place;
        /// On at the step of `step_place`.
        macro_rules! go_on {
            () => {{
                continue 'step_loop;
            }};
        }
        /// The place that many steps on.
        macro_rules! pass_steps {
            ($step_count:expr) => {
                // Safety: the step that runs is not the last one, which
                // leaves the loop, and one that does the work of more was
                // made from the steps after it.
                unsafe { step_place.find_later($step_count) }
            };
        }
        /// Where one of the step's jumps goes.
        macro_rules! find_jump {
            ($jump_index:expr) => {
                // Safety: one of this step's.
                unsafe { this_place.find_jump($jump_index) }
            };
        }
        /// The place of a step by its index, or out of the loop, to there.
        macro_rules! find_place {
            ($step_index:expr) => {{
                let step_index: usize = $step_index;
                let Some(found_place) = StepPlace::create_place(number_steps, step_index) else {
                    left_index = step_index;
                    break 'step_loop;
                };
                found_place
            }};
        }
        /// The index of the step that runs.
        macro_rules! find_index {
            () => {
                step_place.find_index(number_steps)
            };
        }
        /// A slot's whole number, or out of the loop.
        macro_rules! read_whole {
            ($slot_index:expr) => {{
                let Some(&ScriptValue::IntegerNumber(slot_number)) = slot_cells.get($slot_index)
                else {
                    break 'step_loop;
                };
                slot_number
            }};
        }
        /// What there is, or out of the loop.
        macro_rules! unwrap_number {
            ($number_option:expr) => {{
                let Some(some_number) = $number_option else {
                    break 'step_loop;
                };
                some_number
            }};
        }
        /// Gives a slot a whole number: most have one already.
        macro_rules! write_whole {
            ($slot_index:expr, $new_number:expr) => {{
                let new_number = $new_number;
                match slot_cells.get_mut($slot_index) {
                    Some(ScriptValue::IntegerNumber(slot_number)) => *slot_number = new_number,
                    Some(slot_cell) => {
                        replace_with_whole(slot_cell, new_number);
                    }
                    None => break 'step_loop,
                }
            }};
        }
        /// A random number, of the script's seed if it gave one.
        macro_rules! pick_random {
            ($low_value:expr, $range_size:expr) => {
                if aside_source.is_seeded {
                    crate::random_source::pick_seeded($low_value, $range_size)
                } else {
                    step_source.pick_from($low_value, $range_size)
                }
            };
        }
        macro_rules! write_truth {
            ($slot_index:expr, $is_true:expr) => {{
                let is_true = $is_true;
                match slot_cells.get_mut($slot_index) {
                    Some(ScriptValue::BooleanValue(slot_truth)) => *slot_truth = is_true,
                    Some(slot_cell) => {
                        replace_value(slot_cell, ScriptValue::BooleanValue(is_true));
                    }
                    None => break 'step_loop,
                }
            }};
        }
        macro_rules! write_float {
            ($slot_index:expr, $new_float:expr) => {{
                let new_float = $new_float;
                match slot_cells.get_mut($slot_index) {
                    Some(ScriptValue::FloatNumber(slot_float)) => *slot_float = new_float,
                    Some(slot_cell) => {
                        replace_value(slot_cell, ScriptValue::FloatNumber(new_float));
                    }
                    None => break 'step_loop,
                }
            }};
        }
        macro_rules! write_number {
            ($slot_index:expr, $number_value:expr) => {{
                match $number_value {
                    NumberValue::IntegerNumber(whole_number) => {
                        write_whole!($slot_index, whole_number);
                    }
                    NumberValue::FloatNumber(float_number) => {
                        write_float!($slot_index, float_number);
                    }
                }
            }};
        }
        /// `target = $left <operator> $right`, with `$compute` for two
        /// whole numbers and `$sign` for floats.
        macro_rules! compute_slots {
            ($operator:ident, $slots:expr, $compute:expr, $sign:tt) => {{
                let slot_items: [StepSlot; 3] = $slots;
                // A comparison is often counted (`$count += $a === $b`).
                if let Some(&ScriptValue::IntegerNumber(left_number)) =
                    slot_cells.get(slot_items[1])
                    && let Some(right_number) = match slot_cells.get(slot_items[2]) {
                        Some(&ScriptValue::IntegerNumber(right_number)) => Some(right_number),
                        Some(&ScriptValue::BooleanValue(right_truth)) if IS_WIDE => {
                            Some(i64::from(right_truth))
                        }
                        _ => None,
                    }
                {
                    write_whole!(
                        slot_items[0],
                        unwrap_number!($compute(left_number, right_number))
                    );
                } else if let Some(left_float) = read_as_float(slot_cells, slot_items[1])
                    && let Some(right_float) = read_as_float(slot_cells, slot_items[2])
                {
                    write_float!(slot_items[0], left_float $sign right_float);
                } else if IS_WIDE
                    && let Some(left_number) = read_counted(slot_cells, slot_items[1])
                    && let Some(right_number) = read_counted(slot_cells, slot_items[2])
                    && let Some(new_number) = $compute(left_number, right_number)
                {
                    write_whole!(slot_items[0], new_number);
                } else if !compute_other_values(
                    slot_cells,
                    ArithmeticOperator::$operator,
                    slot_items,
                ) {
                    break;
                }
            }};
        }
        /// On to one of two steps, by a branch, never a conditional move:
        /// with one, the next step could not start before the values are
        /// compared. The hint on one side is what makes it a branch.
        macro_rules! go_to_either {
            ($is_first:expr, $first_index:expr, $second_index:expr) => {{
                if $is_first {
                    step_place = find_jump!($first_index);
                    go_on!();
                }
                core::hint::cold_path();
                step_place = find_jump!($second_index);
                go_on!();
            }};
        }
        /// Every way back to an earlier step has this first.
        macro_rules! check_time {
            () => {{
                if crate::script_clock::is_time_pending() {
                    break 'step_loop;
                }
            }};
        }
        /// [`NumberStep::WalkThenJumpEqual`], at `step_index`: on where
        /// the comparison of the next element's key goes, or past the
        /// step with no element left.
        macro_rules! walk_compared {
            ($walk_slots:expr, $compared_key:expr, $jump_items:expr, $ends_walk:expr, $run_total:expr) => {{
                let walk_slots: [StepSlot; 3] = $walk_slots;
                let ends_walk: bool = $ends_walk;
                let run_total: Option<StepSlot> = $run_total;
                let [equal_index, other_index]: [u32; 2] = $jump_items;
                let compared_key: ComparedKey = $compared_key;
                let compared_number;
                let compared_value = match compared_key.find_value() {
                    Ok(key_number) => {
                        compared_number = ScriptValue::IntegerNumber(key_number);
                        &compared_number
                    }
                    Err(constant_index) => {
                        unwrap_number!(aside_source.constant_values.get(constant_index as usize))
                    }
                };
                // With a total, the turns that only add to it run there.
                let compared_walk = match run_total {
                    Some(total_slot) => walk_added_run(
                        slot_cells,
                        [walk_slots[0], walk_slots[1], walk_slots[2], total_slot],
                        compared_value,
                        ends_walk,
                    ),
                    None => walk_to_compared(slot_cells, walk_slots, compared_value, ends_walk),
                };
                match compared_walk {
                    Some(ComparedWalk::OtherKey) => {
                        step_place = find_jump!(other_index);
                        go_on!();
                    }
                    Some(ComparedWalk::SameKey) => {
                        step_place = find_jump!(equal_index);
                        // A `break`: the step it goes to lets go of the
                        // array, which is done here.
                        if ends_walk
                            && let NumberStep::UnsetSlot {
                                keeps_room: false,
                                variable_slot,
                            } = *step_place.read_step()
                            && variable_slot == walk_slots[0]
                            && let Some(list_cell) = slot_cells.get_mut(walk_slots[0])
                        {
                            list_cell.put_unset();
                            step_place = pass_steps!(1);
                        }
                        go_on!();
                    }
                    // The array is let go of: past the step that does it.
                    Some(ComparedWalk::NoneLeft) => {
                        if ends_walk {
                            step_place = pass_steps!(1);
                        }
                    }
                    // The walk, then the comparison, each as it is alone.
                    None => {
                        let is_found =
                            unwrap_number!(walk_to_next(slot_cells, walk_slots.map(u32::from)));
                        if is_found {
                            let is_same = slot_cells.get(walk_slots[2]).and_then(|key_cell| {
                                compare_any_cells(
                                    ComparisonOperator::IsIdentical,
                                    key_cell,
                                    compared_value,
                                )
                            }) == Some(true);
                            let same_index = if is_same { equal_index } else { other_index };
                            step_place = find_jump!(same_index);
                            go_on!();
                        }
                    }
                }
            }};
        }
        /// The next turn of a `foreach` ([`NumberStep::WalkNext`], at
        /// `step_index`): on at its body with the next element, or past
        /// the step with none left.
        macro_rules! walk_next {
            ($list_slot:expr, $value_slot:expr, $key_slot:expr, $body_index:expr) => {{
                let (list_slot, value_slot, key_slot): (StepSlot, StepSlot, StepSlot) =
                    ($list_slot, $value_slot, $key_slot);
                let (
                    Some(ScriptValue::ArrayItems(walked_array)),
                    Some(&ScriptValue::IntegerNumber(next_place)),
                ) = (
                    slot_cells.get(list_slot),
                    slot_cells.get(list_slot.find_next()),
                )
                else {
                    break 'step_loop;
                };
                // A list's next place with a whole number in it: its key
                // is the place.
                if let Some(found_number) = walked_array.find_view().read_list_number(next_place) {
                    write_whole!(list_slot.find_next(), next_place + 1);
                    write_whole!(value_slot, found_number);
                    if key_slot != NO_READ_SLOT {
                        write_whole!(key_slot, next_place);
                    }
                    step_place = find_jump!($body_index);
                    go_on!();
                }
                let key_slot = if key_slot == NO_READ_SLOT {
                    NO_RESULT_SLOT
                } else {
                    u32::from(key_slot)
                };
                let is_found = unwrap_number!(walk_to_next(
                    slot_cells,
                    [u32::from(list_slot), u32::from(value_slot), key_slot],
                ));
                if is_found {
                    step_place = find_jump!($body_index);
                    go_on!();
                }
            }};
        }
        /// The step as a function outside the loop runs it, or out of the
        /// loop.
        macro_rules! run_aside {
            () => {{
                let next_index =
                    unwrap_number!(run_aside_step(slot_cells, aside_source, find_index!()));
                step_place = find_place!(next_index);
                go_on!();
            }};
        }
        /// To where [`jump_equal_step`] says, or out of the loop.
        macro_rules! jump_equal {
            () => {{
                step_place = find_jump!(unwrap_number!(jump_equal_step(
                    slot_cells,
                    aside_source,
                    this_place.read_step()
                )));
                go_on!();
            }};
        }
        /// The step as [`run_item_quickly`] does it, or out of the loop.
        macro_rules! run_item {
            () => {{
                let next_index = unwrap_number!(run_item_quickly(
                    slot_cells,
                    aside_source.constant_values,
                    aside_source.step_items,
                    find_index!() + aside_source.first_index,
                ));
                step_place = find_place!(next_index - aside_source.first_index);
                go_on!();
            }};
        }
        /// After a step that wrote an element in the short way: the read
        /// of that element which follows it, `$read_steps` steps long,
        /// is given what was written, and passed. A string or an array
        /// its step moved into the array is read by its own step.
        macro_rules! give_written {
            ($stored_number:expr, $stored:expr, $read:expr, $read_steps:expr) => {{
                let (read_target, read_kind): (StepSlot, OffsetReadKind) = $read;
                if read_target != NO_READ_SLOT {
                    let (stored_operand, is_moved): (StoredOperand, bool) = $stored;
                    if let Some(stored_number) = $stored_number {
                        write_whole!(read_target, stored_number);
                        step_place = pass_steps!($read_steps);
                    } else if !is_moved
                        && give_written_item(
                            slot_cells,
                            aside_source.constant_values,
                            stored_operand,
                            (read_target, read_kind),
                        )
                    {
                        step_place = pass_steps!($read_steps);
                    }
                }
            }};
        }
        /// [`run_aside!`] in the wide loop, out of the other one.
        macro_rules! run_wide_aside {
            () => {{
                if IS_WIDE {
                    run_aside!()
                }
                break 'step_loop;
            }};
        }
        /// [`run_aside!`] for a comparison and its jump.
        macro_rules! compare_aside {
            () => {{
                let next_index =
                    unwrap_number!(compare_aside(slot_cells, aside_source, find_index!()));
                step_place = find_place!(next_index);
                go_on!();
            }};
        }
        /// The second of two joined steps, on a whole number the first
        /// gave: `$second_target = $second_left + <number>`, then on after
        /// it. Any other left side is for the step on its own.
        macro_rules! add_then {
            ($added_number:expr, $second_target:expr, $second_left:expr, $add_place:expr) => {{
                let (added_number, second_target, second_left): (i64, StepSlot, StepSlot) =
                    ($added_number, $second_target, $second_left);
                step_place = $add_place;
                match slot_cells.get_mut(second_left) {
                    Some(ScriptValue::IntegerNumber(left_number)) => {
                        if let Some(sum_number) = left_number.checked_add(added_number) {
                            if second_target == second_left {
                                *left_number = sum_number;
                            } else {
                                write_whole!(second_target, sum_number);
                            }
                            step_place = pass_steps!(1);
                        }
                    }
                    Some(&mut ScriptValue::BooleanValue(is_true)) => {
                        if let Some(sum_number) = added_number.checked_add(i64::from(is_true)) {
                            write_whole!(second_target, sum_number);
                            step_place = pass_steps!(1);
                        }
                    }
                    // A total that is a float stays one.
                    Some(ScriptValue::FloatNumber(left_float))
                        if IS_WIDE && second_target == second_left =>
                    {
                        *left_float += convert_whole(added_number);
                        step_place = pass_steps!(1);
                    }
                    _ => {}
                }
                go_on!();
            }};
        }
        /// The same on a float the first gave, added to a total that is a
        /// float already; any other total is for the step on its own.
        macro_rules! add_float_then {
            ($added_float:expr, $second_target:expr, $second_left:expr, $add_place:expr) => {{
                let (added_float, second_target, second_left): (f64, StepSlot, StepSlot) =
                    ($added_float, $second_target, $second_left);
                step_place = $add_place;
                if second_target == second_left
                    && let Some(ScriptValue::FloatNumber(total_float)) =
                        slot_cells.get_mut(second_target)
                {
                    *total_float += added_float;
                    step_place = pass_steps!(1);
                }
                go_on!();
            }};
        }
        /// `$target = $left * <number>`.
        macro_rules! multiply_number {
            ($target_slot:expr, $left_slot:expr, $right_number:expr) => {{
                let (left_slot, right_number): (StepSlot, i64) = ($left_slot, $right_number);
                if let Some(&ScriptValue::IntegerNumber(left_number)) = slot_cells.get(left_slot)
                    && let Some(product_number) = left_number.checked_mul(right_number)
                {
                    write_whole!($target_slot, product_number);
                } else {
                    let Some(left_float) = read_as_float(slot_cells, left_slot) else {
                        run_wide_aside!()
                    };
                    write_float!($target_slot, left_float * convert_whole(right_number));
                }
            }};
        }
        /// `is_nan($source)` and those like it, and the jump after it.
        macro_rules! test_float {
            ($float_test:expr, $source_slot:expr, $target_slot:expr, $true_index:expr, $false_index:expr) => {{
                let is_true = match slot_cells.get($source_slot) {
                    Some(&ScriptValue::FloatNumber(tested_float)) => match $float_test {
                        FloatTest::NanValue => tested_float.is_nan(),
                        FloatTest::InfiniteSize => tested_float.is_infinite(),
                        FloatTest::FiniteNumber => tested_float.is_finite(),
                    },
                    Some(ScriptValue::IntegerNumber(_)) => $float_test == FloatTest::FiniteNumber,
                    _ => break,
                };
                write_truth!($target_slot, is_true);
                go_to_either!(is_true, $true_index, $false_index)
            }};
        }
        /// Two joined steps whose first is on two variables.
        /// The [`NumberStep::CastThenAdd`] that `step_index` is at, of a
        /// whole number: past it, or on at its addition when the sum is no
        /// whole number, or gets too large.
        #[cfg(not(nphp_runtime))]
        macro_rules! count_number {
            ($counted_number:expr) => {{
                let counted_number: i64 = $counted_number;
                if let NumberStep::CastThenAdd {
                    target_slot,
                    sum_slot,
                    ..
                } = *step_place.read_step()
                {
                    write_whole!(target_slot, counted_number);
                    step_place = pass_steps!(1);
                    if let Some(ScriptValue::IntegerNumber(sum_number)) =
                        slot_cells.get_mut(sum_slot)
                        && let Some(new_number) = sum_number.checked_add(counted_number)
                    {
                        *sum_number = new_number;
                        step_place = pass_steps!(1);
                    }
                }
                go_on!();
            }};
        }
        macro_rules! compute_then_add {
            ($operator:ident, $slots:expr, $second:expr, $compute:expr, $sign:tt) => {{
                let slot_items: [StepSlot; 3] = $slots;
                let second_slots: [StepSlot; 2] = $second;
                if let Some(&ScriptValue::IntegerNumber(left_number)) =
                    slot_cells.get(slot_items[1])
                    && let Some(&ScriptValue::IntegerNumber(right_number)) =
                        slot_cells.get(slot_items[2])
                    && let Some(new_number) = $compute(left_number, right_number)
                {
                    write_whole!(slot_items[0], new_number);
                    add_then!(new_number, second_slots[0], second_slots[1], pass_steps!(1));
                }
                if let Some(left_float) = read_as_float(slot_cells, slot_items[1])
                    && let Some(right_float) = read_as_float(slot_cells, slot_items[2])
                    && [slot_items[1], slot_items[2]]
                        .into_iter()
                        .any(|side_slot| is_float_slot(slot_cells, side_slot))
                {
                    let new_float = left_float $sign right_float;
                    write_float!(slot_items[0], new_float);
                    add_float_then!(new_float, second_slots[0], second_slots[1], pass_steps!(1));
                }
                compute_slots!($operator, slot_items, $compute, $sign);
            }};
        }
        /// Two joined steps whose first is on a variable and a number.
        macro_rules! number_then_add {
            ($operator:expr, $slots:expr, $second:expr, $right_number:expr, $compute:expr, $sign:tt) => {{
                let slot_items: [StepSlot; 2] = $slots;
                let second_slots: [StepSlot; 2] = $second;
                let right_number: i64 = $right_number;
                if let Some(&ScriptValue::IntegerNumber(left_number)) =
                    slot_cells.get(slot_items[1])
                    && let Some(new_number) = $compute(left_number, right_number)
                {
                    write_whole!(slot_items[0], new_number);
                    add_then!(new_number, second_slots[0], second_slots[1], pass_steps!(1));
                }
                if let Some(&ScriptValue::FloatNumber(left_float)) =
                    slot_cells.get(slot_items[1])
                {
                    let new_float = left_float $sign convert_whole(right_number);
                    write_float!(slot_items[0], new_float);
                    add_float_then!(new_float, second_slots[0], second_slots[1], pass_steps!(1));
                }
                unwrap_number!(compute_aside(
                    slot_cells,
                    $operator,
                    u32::from(slot_items[0]),
                    [Ok(u32::from(slot_items[1])), Err(right_number)]
                ));
            }};
        }
        /// The first of two joined steps: a small number added to a
        /// variable's whole number, which it gives. Any other value gets
        /// the step as it is on its own ([`NumberStep::StepSlot`]), and
        /// the loop goes on at the comparison after it.
        macro_rules! step_whole {
            ($variable_slot:expr, $added_number:expr) => {{
                let (variable_slot, added_number): (StepSlot, i8) = ($variable_slot, $added_number);
                match slot_cells.get_mut(variable_slot) {
                    Some(ScriptValue::IntegerNumber(slot_number))
                        if let Some(new_number) =
                            slot_number.checked_add(i64::from(added_number)) =>
                    {
                        *slot_number = new_number;
                        new_number
                    }
                    _ => {
                        if !add_to_slot(
                            slot_cells,
                            u32::from(variable_slot),
                            i32::from(added_number),
                        ) {
                            break 'step_loop;
                        }
                        step_place = pass_steps!(1);
                        go_on!()
                    }
                }
            }};
        }
        /// [`NumberStep::AddTwice`] as the first of two joined steps: the
        /// second variable's new whole number. With any other value there
        /// the loop goes on at the comparison, at `$jump_index`.
        macro_rules! add_twice {
            ($slots:expr, $numbers:expr, $jump_index:expr) => {{
                let (slot_items, added_numbers): ([StepSlot; 2], [i8; 2]) = ($slots, $numbers);
                if !add_to_slot(
                    slot_cells,
                    u32::from(slot_items[0]),
                    i32::from(added_numbers[0]),
                ) {
                    break 'step_loop;
                }
                // The second step, as it is, for another value.
                step_place = pass_steps!(1);
                match slot_cells.get_mut(slot_items[1]) {
                    Some(ScriptValue::IntegerNumber(slot_number))
                        if let Some(new_number) =
                            slot_number.checked_add(i64::from(added_numbers[1])) =>
                    {
                        *slot_number = new_number;
                        new_number
                    }
                    _ => {
                        if !add_to_slot(
                            slot_cells,
                            u32::from(slot_items[1]),
                            i32::from(added_numbers[1]),
                        ) {
                            break 'step_loop;
                        }
                        step_place = find_jump!($jump_index);
                        go_on!()
                    }
                }
            }};
        }
        match *this_place.read_step() {
            NumberStep::AddThenAdd {
                first_target,
                left_slot,
                right_slot,
                second_target,
                second_left,
            } if IS_WIDE => compute_then_add!(
                AddOperator,
                [first_target, left_slot, right_slot],
                [second_target, second_left],
                i64::checked_add,
                +
            ),
            NumberStep::MultiplyThenAdd {
                first_target,
                left_slot,
                right_slot,
                second_target,
                second_left,
            } if IS_WIDE => compute_then_add!(
                MultiplyOperator,
                [first_target, left_slot, right_slot],
                [second_target, second_left],
                i64::checked_mul,
                *
            ),
            NumberStep::ComputeThenAdd {
                arithmetic_operator,
                first_target,
                left_slot,
                right_slot,
                second_target,
                second_left,
            } if IS_WIDE => {
                let left_number = read_whole!(left_slot);
                let right_number = read_whole!(right_slot);
                match unwrap_number!(compute_all_integers(
                    arithmetic_operator,
                    left_number,
                    right_number
                )) {
                    NumberValue::IntegerNumber(new_number) => {
                        write_whole!(first_target, new_number);
                        add_then!(new_number, second_target, second_left, pass_steps!(1));
                    }
                    NumberValue::FloatNumber(new_float) => write_float!(first_target, new_float),
                }
            }
            NumberStep::AddNumberThenAdd {
                first_target,
                left_slot,
                second_target,
                second_left,
                right_number,
            } if IS_WIDE => number_then_add!(
                ArithmeticOperator::AddOperator,
                [first_target, left_slot],
                [second_target, second_left],
                right_number,
                i64::checked_add,
                +
            ),
            NumberStep::MultiplyNumberThenAdd {
                first_target,
                left_slot,
                second_target,
                second_left,
                right_number,
            } if IS_WIDE => number_then_add!(
                ArithmeticOperator::MultiplyOperator,
                [first_target, left_slot],
                [second_target, second_left],
                right_number,
                i64::checked_mul,
                *
            ),
            NumberStep::ComputeNumberThenAdd {
                arithmetic_operator,
                first_target,
                left_slot,
                second_target,
                second_left,
                right_number,
            } if IS_WIDE => {
                let left_number = read_whole!(left_slot);
                match unwrap_number!(compute_all_integers(
                    arithmetic_operator,
                    left_number,
                    right_number
                )) {
                    NumberValue::IntegerNumber(new_number) => {
                        write_whole!(first_target, new_number);
                        add_then!(new_number, second_target, second_left, pass_steps!(1));
                    }
                    NumberValue::FloatNumber(new_float) => write_float!(first_target, new_float),
                }
            }
            NumberStep::CheckedThenAdd {
                arithmetic_operator,
                first_target,
                left_slot,
                second_target,
                second_left,
                right_number,
            } if IS_WIDE => {
                let left_number = read_whole!(left_slot);
                // Most typed functions add or multiply.
                let new_value = match arithmetic_operator {
                    ArithmeticOperator::AddOperator => left_number
                        .checked_add(right_number)
                        .map(NumberValue::IntegerNumber),
                    ArithmeticOperator::MultiplyOperator => left_number
                        .checked_mul(right_number)
                        .map(NumberValue::IntegerNumber),
                    _ => None,
                };
                let new_value = match new_value {
                    Some(new_value) => new_value,
                    None => unwrap_number!(compute_all_integers(
                        arithmetic_operator,
                        left_number,
                        right_number
                    )),
                };
                match new_value {
                    NumberValue::IntegerNumber(new_number) => {
                        write_whole!(first_target, new_number);
                        add_then!(new_number, second_target, second_left, pass_steps!(2));
                    }
                    // On at the check, which refuses it or doesn't.
                    NumberValue::FloatNumber(new_float) => write_float!(first_target, new_float),
                }
            }
            NumberStep::CompareThenAdd {
                true_mask,
                first_target,
                left_slot,
                second_target,
                second_left,
                right_number,
            } if IS_WIDE => {
                let left_number = read_whole!(left_slot);
                let is_true = is_jump_taken(true_mask, left_number, right_number);
                write_truth!(first_target, is_true);
                add_then!(
                    i64::from(is_true),
                    second_target,
                    second_left,
                    pass_steps!(1)
                )
            }
            NumberStep::CompareThenAddNumber {
                true_mask,
                first_target,
                left_slot,
                second_target,
                added_number,
                right_number,
            } if IS_WIDE => {
                let left_number = read_whole!(left_slot);
                let is_true = is_jump_taken(true_mask, left_number, right_number);
                write_truth!(first_target, is_true);
                write_whole!(second_target, i64::from(is_true) + i64::from(added_number));
                step_place = pass_steps!(1);
            }
            NumberStep::CopyThenAdd {
                first_target,
                source_slot,
                second_target,
                second_left,
                add_index,
            } if IS_WIDE => {
                if let Some(&ScriptValue::IntegerNumber(copied_number)) =
                    slot_cells.get(source_slot)
                {
                    write_whole!(first_target, copied_number);
                    add_then!(
                        copied_number,
                        second_target,
                        second_left,
                        find_jump!(add_index)
                    );
                }
                unwrap_number!(copy_other_value(slot_cells, first_target, source_slot));
                step_place = find_jump!(add_index);
                go_on!();
            }
            NumberStep::CopyNumberThenAdd {
                first_target,
                second_target,
                second_left,
                add_index,
                copied_number,
            } if IS_WIDE => {
                write_whole!(first_target, copied_number);
                add_then!(
                    copied_number,
                    second_target,
                    second_left,
                    find_jump!(add_index)
                )
            }
            NumberStep::ChooseThenAdd {
                left_slot,
                right_slot,
                below_source,
                other_source,
                first_target,
                second_target,
                second_left,
                add_index,
            } if IS_WIDE => {
                let read_number = |slot_index: StepSlot| match slot_cells.get(slot_index) {
                    Some(&ScriptValue::IntegerNumber(slot_number)) => Some(slot_number),
                    _ => None,
                };
                if let Some(left_number) = read_number(left_slot)
                    && let Some(right_number) = read_number(right_slot)
                    && let Some(below_number) = read_number(below_source)
                    && let Some(other_number) = read_number(other_source)
                {
                    let chosen_number = core::hint::select_unpredictable(
                        left_number < right_number,
                        below_number,
                        other_number,
                    );
                    write_whole!(first_target, chosen_number);
                    add_then!(
                        chosen_number,
                        second_target,
                        second_left,
                        find_jump!(add_index)
                    );
                }
                compare_aside!()
            }
            NumberStep::AddNumberThenGo {
                target_slot,
                left_slot,
                next_index,
                right_number,
            } if IS_WIDE => {
                if let Some(&ScriptValue::IntegerNumber(left_number)) = slot_cells.get(left_slot)
                    && let Some(sum_number) = left_number.checked_add(right_number)
                {
                    write_whole!(target_slot, sum_number);
                    step_place = find_jump!(next_index);
                    go_on!();
                }
                // A step is no addition on every type.
                if target_slot == left_slot {
                    break;
                }
                unwrap_number!(compute_aside(
                    slot_cells,
                    ArithmeticOperator::AddOperator,
                    u32::from(target_slot),
                    [Ok(u32::from(left_slot)), Err(right_number)]
                ));
            }
            NumberStep::JumpEqualTwice {
                left_slot,
                first_number,
                second_number,
                first_index,
                second_index,
                other_index,
            } if IS_WIDE => {
                let Some(&ScriptValue::IntegerNumber(left_number)) = slot_cells.get(left_slot)
                else {
                    compare_aside!()
                };
                if left_number == i64::from(first_number) {
                    step_place = find_jump!(first_index);
                    go_on!();
                }
                go_to_either!(
                    left_number == i64::from(second_number),
                    second_index,
                    other_index
                )
            }
            NumberStep::AddToSlot {
                target_slot,
                added_slot,
            } if IS_WIDE => {
                if let Some(&ScriptValue::IntegerNumber(added_number)) = slot_cells.get(added_slot)
                    && let Some(ScriptValue::IntegerNumber(target_number)) =
                        slot_cells.get_mut(target_slot)
                    && let Some(sum_number) = target_number.checked_add(added_number)
                {
                    *target_number = sum_number;
                } else {
                    compute_slots!(
                        AddOperator,
                        [target_slot, target_slot, added_slot],
                        i64::checked_add,
                        +
                    );
                }
            }
            NumberStep::StepThenJumpEqual {
                added_number,
                variable_slot,
                equal_index,
                other_index,
                right_number,
            } if IS_WIDE => {
                check_time!();
                let new_number = step_whole!(variable_slot, added_number);
                go_to_either!(new_number == right_number, equal_index, other_index)
            }
            NumberStep::StepThenJumpBelow {
                added_number,
                variable_slot,
                below_index,
                other_index,
                right_number,
            } if IS_WIDE => {
                check_time!();
                let new_number = step_whole!(variable_slot, added_number);
                go_to_either!(new_number < right_number, below_index, other_index)
            }
            NumberStep::StepThenJumpSlot {
                added_number,
                variable_slot,
                limit_slot,
                below_index,
                other_index,
            } if IS_WIDE => {
                check_time!();
                let new_number = step_whole!(variable_slot, added_number);
                // Another limit is for the comparison's own step.
                step_place = pass_steps!(1);
                let Some(&ScriptValue::IntegerNumber(limit_number)) = slot_cells.get(limit_slot)
                else {
                    go_on!()
                };
                go_to_either!(new_number < limit_number, below_index, other_index)
            }
            NumberStep::AddTwiceThenJumpBelow {
                first_number,
                second_number,
                first_slot,
                second_slot,
                right_number,
                jump_index,
                below_index,
                other_index,
            } if IS_WIDE => {
                check_time!();
                let new_number = add_twice!(
                    [first_slot, second_slot],
                    [first_number, second_number],
                    jump_index
                );
                go_to_either!(
                    new_number < i64::from(right_number),
                    below_index,
                    other_index
                )
            }
            NumberStep::AddTwiceThenJumpSlot {
                first_number,
                second_number,
                first_slot,
                second_slot,
                limit_slot,
                jump_index,
                below_index,
                other_index,
            } if IS_WIDE => {
                check_time!();
                let new_number = add_twice!(
                    [first_slot, second_slot],
                    [first_number, second_number],
                    jump_index
                );
                let Some(&ScriptValue::IntegerNumber(limit_number)) = slot_cells.get(limit_slot)
                else {
                    step_place = find_jump!(jump_index);
                    go_on!()
                };
                go_to_either!(new_number < limit_number, below_index, other_index)
            }
            NumberStep::LeaveLoop => break,
            NumberStep::LeaveAt {
                left_index: jump_index,
            } => {
                left_index = jump_index as usize;
                break;
            }
            NumberStep::CopyWholePast {
                target_slot,
                source_slot,
            } if IS_WIDE => {
                let copied_number = read_whole!(source_slot);
                write_whole!(target_slot, copied_number);
                step_place = pass_steps!(2);
                go_on!();
            }
            NumberStep::RunAside => run_aside!(),
            #[cfg(not(nphp_runtime))]
            NumberStep::RunHost => {
                // Its jump may go back.
                check_time!();
                let own_index = find_index!() + aside_source.first_index;
                let run_instruction = unwrap_number!(aside_source.step_items.get(own_index));
                // Safety: the interpreter that runs this loop, which has
                // no place of the slots in use.
                let found_index = unsafe {
                    super::run_host_step(aside_source.host_pointer, run_instruction, own_index)
                };
                let next_index = unwrap_number!(found_index);
                // Safety: the slots are where they were: a step that moves
                // them has left the loop.
                slot_cells = LoopSlots::create_slots(unsafe { &mut *slot_pointer });
                step_place =
                    find_place!((next_index as usize).wrapping_sub(aside_source.first_index));
                go_on!();
            }
            NumberStep::CallNumber { next_index } => {
                if !call_aside(slot_cells, aside_source, find_index!()) {
                    break 'step_loop;
                }
                step_place = find_jump!(next_index);
                go_on!();
            }
            NumberStep::CallDirect {
                number_routine,
                ref call_place,
                next_index,
            } => {
                if !number_routine.run_call(slot_cells, aside_source.constant_values, call_place)
                    && !call_aside(slot_cells, aside_source, find_index!())
                {
                    break 'step_loop;
                }
                step_place = find_jump!(next_index);
                go_on!();
            }
            NumberStep::CallThenAdd {
                number_routine,
                ref call_place,
                next_index,
                sum_slot,
            } if IS_WIDE => {
                if !number_routine.run_call(slot_cells, aside_source.constant_values, call_place)
                    && !call_aside(slot_cells, aside_source, find_index!())
                {
                    break 'step_loop;
                }
                step_place = find_jump!(next_index);
                match slot_cells.get(call_place.target_slot) {
                    Some(&ScriptValue::FloatNumber(given_float)) => {
                        if let Some(ScriptValue::FloatNumber(sum_float)) =
                            slot_cells.get_mut(sum_slot)
                        {
                            *sum_float += given_float;
                            step_place = pass_steps!(1);
                        }
                    }
                    Some(&ScriptValue::IntegerNumber(given_number)) => {
                        if let Some(ScriptValue::IntegerNumber(sum_number)) =
                            slot_cells.get_mut(sum_slot)
                            && let Some(new_number) = sum_number.checked_add(given_number)
                        {
                            *sum_number = new_number;
                            step_place = pass_steps!(1);
                        }
                    }
                    _ => {}
                }
                go_on!();
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::CallThenJump {
                number_routine,
                ref call_place,
                next_index,
            } if IS_WIDE => {
                if !number_routine.run_call(slot_cells, aside_source.constant_values, call_place)
                    && !call_aside(slot_cells, aside_source, find_index!())
                {
                    break 'step_loop;
                }
                let is_missing = matches!(
                    slot_cells.get(call_place.target_slot),
                    None | Some(ScriptValue::NoValue | ScriptValue::NullValue)
                );
                step_place = if is_missing {
                    pass_steps!(1)
                } else {
                    find_jump!(next_index)
                };
                go_on!();
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::CallThenCount {
                number_routine,
                ref call_place,
                next_index,
            } if IS_WIDE => {
                if !number_routine.run_call(slot_cells, aside_source.constant_values, call_place)
                    && !call_aside(slot_cells, aside_source, find_index!())
                {
                    break 'step_loop;
                }
                let given_number = match slot_cells.get(call_place.target_slot) {
                    Some(&ScriptValue::BooleanValue(is_true)) => i64::from(is_true),
                    Some(&ScriptValue::IntegerNumber(given_number)) => given_number,
                    _ => {
                        step_place = pass_steps!(1);
                        go_on!();
                    }
                };
                step_place = find_jump!(next_index);
                count_number!(given_number);
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::AddNumberTwice {
                first_target,
                left_slot,
                second_target,
                first_number,
                second_number,
            } if IS_WIDE => {
                if let Some(&ScriptValue::IntegerNumber(left_number)) = slot_cells.get(left_slot)
                    && let Some(first_sum) = left_number.checked_add(i64::from(first_number))
                {
                    write_whole!(first_target, first_sum);
                    if let Some(second_sum) = first_sum.checked_add(i64::from(second_number)) {
                        write_whole!(second_target, second_sum);
                        step_place = pass_steps!(1);
                    }
                } else {
                    // The first one alone, of a float or to one.
                    unwrap_number!(compute_aside(
                        slot_cells,
                        ArithmeticOperator::AddOperator,
                        u32::from(first_target),
                        [Ok(u32::from(left_slot)), Err(i64::from(first_number))]
                    ));
                }
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::MultiplyThenAddNumber {
                first_target,
                left_slot,
                second_target,
                first_number,
                second_number,
            } if IS_WIDE => {
                if let Some(&ScriptValue::IntegerNumber(left_number)) = slot_cells.get(left_slot)
                    && let Some(first_product) = left_number.checked_mul(i64::from(first_number))
                {
                    write_whole!(first_target, first_product);
                    if let Some(second_sum) = first_product.checked_add(i64::from(second_number)) {
                        write_whole!(second_target, second_sum);
                        step_place = pass_steps!(1);
                    }
                } else {
                    // The first one alone, of a float or to one.
                    unwrap_number!(compute_aside(
                        slot_cells,
                        ArithmeticOperator::MultiplyOperator,
                        u32::from(first_target),
                        [Ok(u32::from(left_slot)), Err(i64::from(first_number))]
                    ));
                }
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::ReadConstantByte {
                target_slot,
                key_slot,
                constant_index,
            } if IS_WIDE => {
                if let Some(ScriptValue::TextString(constant_text)) =
                    aside_source.constant_values.get(constant_index as usize)
                    && let Some(&ScriptValue::IntegerNumber(key_number)) = slot_cells.get(key_slot)
                    && let Some(&text_byte) = constant_text.find_bytes().get(key_number as usize)
                    && let Some(byte_text) = ScriptValue::create_character(text_byte)
                    && let Some(target_cell) = slot_cells.get_mut(target_slot)
                {
                    replace_value(target_cell, byte_text);
                } else if !super::item_steps::read_written_item(
                    slot_cells,
                    aside_source.constant_values.get(constant_index as usize),
                    [target_slot, key_slot],
                ) {
                    run_item!()
                }
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::NameType {
                target_slot,
                source_slot,
                constant_index,
            } if IS_WIDE => {
                if !super::item_steps::name_slot_type(
                    slot_cells,
                    aside_source.constant_values.get(constant_index as usize),
                    [target_slot, source_slot],
                ) {
                    // Its warning is the first step's.
                    break 'step_loop;
                }
                step_place = pass_steps!(1);
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::CompareNumberThenCount {
                true_mask,
                target_slot,
                left_slot,
                right_number,
            } if IS_WIDE => {
                let left_number = read_whole!(left_slot);
                let is_true = is_jump_taken(true_mask, left_number, right_number);
                write_truth!(target_slot, is_true);
                step_place = pass_steps!(1);
                count_number!(i64::from(is_true));
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::ModuloThenCount {
                target_slot,
                left_slot,
                divisor_number,
                divisor_magic,
            } if IS_WIDE => {
                let left_number = read_whole!(left_slot);
                let left_over =
                    unwrap_number!(take_remainder(left_number, divisor_number, divisor_magic));
                write_whole!(target_slot, left_over);
                step_place = pass_steps!(1);
                if let NumberStep::CompareNumberThenCount {
                    true_mask,
                    target_slot: truth_slot,
                    right_number,
                    ..
                } = *step_place.read_step()
                {
                    let is_true = is_jump_taken(true_mask, left_over, right_number);
                    write_truth!(truth_slot, is_true);
                    step_place = pass_steps!(1);
                    count_number!(i64::from(is_true));
                }
                go_on!();
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::CompareThenCount {
                true_mask,
                target_slot,
                left_slot,
                right_slot,
            } if IS_WIDE => {
                let is_true = if let Some(&ScriptValue::IntegerNumber(left_number)) =
                    slot_cells.get(left_slot)
                    && let Some(&ScriptValue::IntegerNumber(right_number)) =
                        slot_cells.get(right_slot)
                {
                    is_jump_taken(true_mask, left_number, right_number)
                } else if let Some(ScriptValue::TextString(left_text)) = slot_cells.get(left_slot)
                    && let Some(ScriptValue::TextString(right_text)) = slot_cells.get(right_slot)
                    && left_text.is_same_block(right_text)
                {
                    // Of one string with itself: equal.
                    is_jump_taken(true_mask, 0, 0)
                } else {
                    compare_aside!()
                };
                write_truth!(target_slot, is_true);
                step_place = pass_steps!(1);
                count_number!(i64::from(is_true));
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::CastThenAdd {
                target_slot,
                source_slot,
                ..
            } if IS_WIDE => match slot_cells.get(source_slot) {
                Some(&ScriptValue::IntegerNumber(source_number)) => count_number!(source_number),
                Some(&ScriptValue::BooleanValue(is_true)) => count_number!(i64::from(is_true)),
                // Then on at the addition.
                _ => unwrap_number!(cast_slot_value(
                    slot_cells,
                    CastKind::IntegerNumber,
                    target_slot,
                    source_slot
                )),
            },
            NumberStep::CallThenTest {
                number_routine,
                ref call_place,
                next_index,
            } if IS_WIDE => {
                if !number_routine.run_call(slot_cells, aside_source.constant_values, call_place)
                    && !call_aside(slot_cells, aside_source, find_index!())
                {
                    break 'step_loop;
                }
                step_place = find_jump!(next_index);
                // Any other step there runs on its own.
                if let NumberStep::TestFloat {
                    float_test,
                    source_slot,
                    target_slot,
                    true_index,
                    false_index,
                } = *step_place.read_step()
                {
                    this_place = step_place;
                    test_float!(
                        float_test,
                        source_slot,
                        target_slot,
                        true_index,
                        false_index
                    );
                }
                go_on!();
            }
            NumberStep::MultiplyTwice {
                first_target,
                first_left,
                second_target,
                second_left,
                first_number,
                second_number,
            } if IS_WIDE => {
                multiply_number!(first_target, first_left, i64::from(first_number));
                step_place = pass_steps!(1);
                multiply_number!(second_target, second_left, i64::from(second_number));
            }
            NumberStep::TestFloat {
                float_test,
                source_slot,
                target_slot,
                true_index,
                false_index,
            } if IS_WIDE => {
                test_float!(
                    float_test,
                    source_slot,
                    target_slot,
                    true_index,
                    false_index
                )
            }
            NumberStep::RandomFrom {
                target_slot,
                next_index,
                low_value,
                range_size,
            } => {
                write_whole!(target_slot, pick_random!(low_value, range_size));
                step_place = find_jump!(next_index);
                go_on!();
            }
            NumberStep::StepThenRandom {
                variable_slot,
                target_slot,
                low_value,
                range_size,
            } if IS_WIDE => {
                if !add_to_slot(slot_cells, u32::from(variable_slot), 1) {
                    break;
                }
                write_whole!(target_slot, pick_random!(low_value, range_size));
                step_place = pass_steps!(2);
                go_on!();
            }
            NumberStep::RandomTwice {
                first_target,
                second_target,
                first_low,
                second_low,
                first_range,
                second_range,
            } if IS_WIDE => {
                write_whole!(
                    first_target,
                    pick_random!(i64::from(first_low), u64::from(first_range))
                );
                write_whole!(
                    second_target,
                    pick_random!(i64::from(second_low), u64::from(second_range))
                );
                step_place = pass_steps!(2);
                go_on!();
            }
            NumberStep::RandomThenAppend {
                container_slot,
                target_slot,
                low_value,
                range_size,
            } if IS_WIDE => {
                // The loop's turns, where its last step comes back here.
                let turn_place = pass_steps!(3);
                let turn_end = match *turn_place.read_step() {
                    NumberStep::TurnBelowNumber {
                        variable_slot,
                        turn_index,
                        end_index,
                        limit_value,
                    } if turn_index == BACK_THREE_STEPS
                        && variable_slot != container_slot
                        && variable_slot != target_slot =>
                    {
                        // Safety: one of that step's.
                        let end_place = unsafe { turn_place.find_jump(end_index) };
                        Some((variable_slot, limit_value, end_place))
                    }
                    _ => None,
                };
                let picked_number;
                if let Some((variable_slot, limit_value, end_place)) = turn_end
                    && !aside_source.is_seeded
                    && !crate::script_clock::is_time_pending()
                {
                    let (new_source, left_number) = append_random_turns(
                        slot_cells,
                        step_source,
                        [container_slot, variable_slot],
                        (low_value, range_size),
                        limit_value,
                    );
                    step_source = new_source;
                    let Some(left_number) = left_number else {
                        step_place = end_place;
                        go_on!();
                    };
                    picked_number = left_number;
                } else {
                    picked_number = if aside_source.is_seeded {
                        crate::random_source::pick_seeded(low_value, range_size)
                    } else {
                        step_source.pick_from(low_value, range_size)
                    };
                    if append_number(slot_cells, container_slot, picked_number) {
                        step_place = pass_steps!(3);
                        go_on!();
                    }
                }
                // This number goes in by the append alone.
                write_whole!(target_slot, picked_number);
            }
            NumberStep::RandomAdd {
                target_slot,
                left_slot,
                random_slot,
                low_value,
                range_size,
            } => {
                let picked_number = if aside_source.is_seeded {
                    crate::random_source::pick_seeded(low_value, range_size)
                } else {
                    step_source.pick_from(low_value, range_size)
                };
                write_whole!(random_slot, picked_number);
                // The number is picked once: another value goes on at the
                // addition.
                step_place = pass_steps!(1);
                if let Some(&ScriptValue::FloatNumber(left_float)) = slot_cells.get(left_slot) {
                    write_float!(target_slot, left_float + convert_whole(picked_number));
                } else {
                    let left_number = read_whole!(left_slot);
                    write_whole!(
                        target_slot,
                        unwrap_number!(left_number.checked_add(picked_number))
                    );
                }
            }
            NumberStep::AddSlots {
                target_slot,
                left_slot,
                right_slot,
            } => compute_slots!(
                AddOperator,
                [target_slot, left_slot, right_slot],
                i64::checked_add,
                +
            ),
            NumberStep::SubtractSlots {
                target_slot,
                left_slot,
                right_slot,
            } => compute_slots!(
                SubtractOperator,
                [target_slot, left_slot, right_slot],
                i64::checked_sub,
                -
            ),
            NumberStep::MultiplySlots {
                target_slot,
                left_slot,
                right_slot,
            } => compute_slots!(
                MultiplyOperator,
                [target_slot, left_slot, right_slot],
                i64::checked_mul,
                *
            ),
            NumberStep::ModuloSlots {
                target_slot,
                left_slot,
                right_slot,
            } => {
                let left_number = read_whole!(left_slot);
                let (_, remainder_number) =
                    unwrap_number!(divide_integers(left_number, read_whole!(right_slot)));
                write_whole!(target_slot, remainder_number);
            }
            NumberStep::DivideSlots {
                target_slot,
                left_slot,
                right_slot,
            } => {
                if let Some(&ScriptValue::IntegerNumber(left_number)) = slot_cells.get(left_slot)
                    && let Some(&ScriptValue::IntegerNumber(right_number)) =
                        slot_cells.get(right_slot)
                {
                    write_number!(
                        target_slot,
                        unwrap_number!(compute_quotient(left_number, right_number))
                    );
                } else if let Some(left_float) = read_as_float(slot_cells, left_slot)
                    && let Some(right_float) = read_as_float(slot_cells, right_slot)
                    && right_float != 0.0
                {
                    write_float!(target_slot, left_float / right_float);
                } else {
                    break;
                }
            }
            NumberStep::ComputeSlots {
                arithmetic_operator,
                target_slot,
                left_slot,
                right_slot,
            } => {
                let (left_number, right_number) = (read_whole!(left_slot), read_whole!(right_slot));
                write_number!(
                    target_slot,
                    unwrap_number!(compute_all_integers(
                        arithmetic_operator,
                        left_number,
                        right_number
                    ))
                );
            }
            NumberStep::ComputeNumber {
                arithmetic_operator,
                target_slot,
                left_slot,
                right_number,
            } => {
                let left_number = read_whole!(left_slot);
                write_number!(
                    target_slot,
                    unwrap_number!(compute_all_integers(
                        arithmetic_operator,
                        left_number,
                        right_number
                    ))
                );
            }
            NumberStep::AddNumber {
                target_slot,
                left_slot,
                right_number,
            } => {
                if let Some(&ScriptValue::IntegerNumber(left_number)) = slot_cells.get(left_slot)
                    && let Some(sum_number) = left_number.checked_add(right_number)
                {
                    write_whole!(target_slot, sum_number);
                } else {
                    // A float, or a sum past 64 bits, which is one; `true`
                    // and `false` count as 1 and 0.
                    let Some(left_float) = read_as_float(slot_cells, left_slot) else {
                        run_wide_aside!()
                    };
                    write_float!(target_slot, left_float + convert_whole(right_number));
                }
            }
            NumberStep::MultiplyNumber {
                target_slot,
                left_slot,
                right_number,
            } => {
                multiply_number!(target_slot, left_slot, right_number);
            }
            NumberStep::DivideAny {
                target_slot,
                left_slot,
                is_modulo,
                right_number,
            } => {
                let left_number = read_whole!(left_slot);
                if is_modulo {
                    let (_, remainder_number) =
                        unwrap_number!(divide_integers(left_number, right_number));
                    write_whole!(target_slot, remainder_number);
                } else {
                    write_number!(
                        target_slot,
                        unwrap_number!(compute_quotient(left_number, right_number))
                    );
                }
            }
            NumberStep::DivideNumber {
                target_slot,
                left_slot,
                divisor_number,
                divisor_magic,
            } => {
                if let Some(&ScriptValue::FloatNumber(left_float)) = slot_cells.get(left_slot) {
                    write_float!(
                        target_slot,
                        left_float / convert_whole(i64::from(divisor_number))
                    );
                    step_place = pass_steps!(1);
                    go_on!();
                }
                let left_number = read_whole!(left_slot);
                let target_cell = unwrap_number!(slot_cells.get_mut(target_slot));
                if !divide_into(target_cell, left_number, divisor_number, divisor_magic) {
                    break 'step_loop;
                }
            }
            NumberStep::ModuloNumber {
                target_slot,
                left_slot,
                divisor_number,
                divisor_magic,
            } => {
                let left_number = read_whole!(left_slot);
                write_whole!(
                    target_slot,
                    unwrap_number!(take_remainder(left_number, divisor_number, divisor_magic))
                );
            }
            NumberStep::AddChain {
                target_slot,
                slot_count,
                ref slot_items,
            } => {
                let added_slots = unwrap_number!(slot_items.get(..usize::from(slot_count)));
                let mut whole_sum = Some(0i64);
                for &added_slot in added_slots {
                    whole_sum = match slot_cells.get(added_slot) {
                        Some(ScriptValue::IntegerNumber(added_number))
                            if let Some(sum_number) = whole_sum
                                .and_then(|sum_number| sum_number.checked_add(*added_number)) =>
                        {
                            Some(sum_number)
                        }
                        _ => None,
                    };
                    if whole_sum.is_none() {
                        break;
                    }
                }
                if let Some(whole_sum) = whole_sum {
                    write_whole!(target_slot, whole_sum);
                } else {
                    write_number!(
                        target_slot,
                        unwrap_number!(add_chain_numbers(slot_cells, added_slots))
                    );
                }
                step_place = pass_steps!(usize::from(slot_count) - 1);
                go_on!();
            }
            NumberStep::AddTwiceTo {
                target_slot,
                left_slot,
                first_number,
                second_number,
            } => {
                let left_number = read_whole!(left_slot);
                let middle_number = unwrap_number!(left_number.checked_add(first_number));
                write_whole!(
                    target_slot,
                    unwrap_number!(middle_number.checked_add(second_number))
                );
                step_place = pass_steps!(2);
                go_on!();
            }
            NumberStep::AddTwice {
                first_slot,
                second_slot,
                first_number,
                second_number,
                next_index,
            } => {
                if !add_to_slot(slot_cells, u32::from(first_slot), first_number) {
                    break;
                }
                // The second step, as it is, for another value.
                step_place = pass_steps!(1);
                if !add_to_slot(slot_cells, u32::from(second_slot), second_number) {
                    break;
                }
                step_place = find_jump!(next_index);
                go_on!();
            }
            NumberStep::StepSlot {
                variable_slot,
                added_number,
            } => {
                if !add_to_slot(slot_cells, u32::from(variable_slot), added_number) {
                    break;
                }
            }
            NumberStep::CompareInto {
                true_mask,
                target_slot,
                left_slot,
                right_slot,
            } => {
                let is_true = if let Some(&ScriptValue::IntegerNumber(left_number)) =
                    slot_cells.get(left_slot)
                    && let Some(&ScriptValue::IntegerNumber(right_number)) =
                        slot_cells.get(right_slot)
                {
                    is_jump_taken(true_mask, left_number, right_number)
                } else {
                    if IS_WIDE {
                        compare_aside!()
                    } else {
                        run_aside!()
                    }
                };
                write_truth!(target_slot, is_true);
            }
            NumberStep::CompareNumberInto {
                true_mask,
                target_slot,
                left_slot,
                right_number,
            } => {
                let left_number = read_whole!(left_slot);
                write_truth!(
                    target_slot,
                    is_jump_taken(true_mask, left_number, right_number)
                );
            }
            NumberStep::CopyNumber {
                target_slot,
                next_index,
                copied_number,
            } => {
                write_whole!(target_slot, copied_number);
                step_place = find_jump!(next_index);
                go_on!();
            }
            NumberStep::CopySlot {
                target_slot,
                source_slot,
                next_index,
            } => {
                match slot_cells.get(source_slot) {
                    Some(&ScriptValue::IntegerNumber(copied_number)) => {
                        write_whole!(target_slot, copied_number);
                    }
                    Some(&ScriptValue::FloatNumber(copied_float)) => {
                        write_float!(target_slot, copied_float);
                    }
                    _ => {
                        unwrap_number!(copy_step_value(slot_cells, step_place.read_step()));
                    }
                }
                step_place = find_jump!(next_index);
                go_on!();
            }
            NumberStep::CopyChanged {
                own_slot,
                source_slot,
                kept_slot,
                key_slot,
                stored_slot,
                key_number,
            } if IS_WIDE => {
                if write_changed_copy(
                    slot_cells,
                    [kept_slot, source_slot, key_slot, stored_slot],
                    key_number,
                ) {
                    // As the move leaves it: with no value.
                    if let Some(own_cell) = slot_cells.get_mut(own_slot)
                        && !matches!(own_cell, ScriptValue::NoValue)
                    {
                        own_cell.put_unset();
                    }
                    step_place = pass_steps!(3);
                } else {
                    unwrap_number!(copy_other_value(slot_cells, own_slot, source_slot));
                    step_place = pass_steps!(1);
                }
                go_on!();
            }
            NumberStep::KeepConstant {
                target_slot,
                constant_index,
                next_index,
            } => {
                match aside_source.constant_values.get(constant_index as usize) {
                    Some(ScriptValue::TextString(copied_text))
                        if let Some(ScriptValue::TextString(held_text)) =
                            slot_cells.get(target_slot)
                            && held_text.is_same_block(copied_text) => {}
                    Some(&ScriptValue::BooleanValue(is_true)) if IS_WIDE => {
                        write_truth!(target_slot, is_true);
                    }
                    Some(ScriptValue::NullValue)
                        if IS_WIDE && let Some(slot_cell) = slot_cells.get_mut(target_slot) =>
                    {
                        if !matches!(slot_cell, ScriptValue::NullValue) {
                            replace_value(slot_cell, ScriptValue::NullValue);
                        }
                    }
                    _ => run_aside!(),
                }
                step_place = find_jump!(next_index);
                go_on!();
            }
            NumberStep::CheckSlot {
                becomes_float,
                kind_mask,
                target_slot,
                source_slot,
                ..
            } => match slot_cells.get(source_slot) {
                Some(&ScriptValue::IntegerNumber(checked_number)) if becomes_float => {
                    write_float!(target_slot, checked_number as f64);
                }
                Some(&ScriptValue::IntegerNumber(checked_number))
                    if kind_mask & WHOLE_KIND_BIT != 0 =>
                {
                    write_whole!(target_slot, checked_number);
                }
                _ => unwrap_number!(check_other_value(slot_cells, step_place.read_step())),
            },
            NumberStep::CompareText if IS_WIDE => compare_aside!(),
            NumberStep::NotSlot {
                target_slot,
                source_slot,
            } if IS_WIDE => {
                let Some(&ScriptValue::BooleanValue(is_true)) = slot_cells.get(source_slot) else {
                    run_aside!()
                };
                write_truth!(target_slot, !is_true);
            }
            NumberStep::JoinParts { step_count, .. } => {
                if !join_step_parts(slot_cells, aside_source, step_place.read_step()) {
                    break;
                }
                step_place = pass_steps!(usize::from(step_count));
                go_on!();
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::JoinTextNumber {
                target_slot,
                number_slot,
                packed_text,
            } if IS_WIDE => {
                if !join_text_number(slot_cells, [target_slot, number_slot], packed_text)
                    && !join_text_value(slot_cells, aside_source, find_index!())
                {
                    break;
                }
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::CompareTextNumber {
                is_identical,
                target_slot,
                compared_slot,
                number_slot,
                packed_text,
            } if IS_WIDE => {
                if let Some(is_same) =
                    compare_text_number(slot_cells, [compared_slot, number_slot], packed_text)
                        .or_else(|| {
                            compare_text_value(
                                slot_cells,
                                aside_source,
                                (find_index!(), compared_slot),
                            )
                        })
                {
                    write_truth!(target_slot, is_same == is_identical);
                    step_place = pass_steps!(2);
                    go_on!();
                }
                // The string is made, and the next step compares it.
                if !join_text_value(slot_cells, aside_source, find_index!()) {
                    break;
                }
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::JoinManyParts if IS_WIDE => {
                let next_index =
                    unwrap_number!(join_many_parts(slot_cells, aside_source, find_index!()));
                step_place = find_place!(next_index);
                go_on!();
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::CheckPart { part_slot } if IS_WIDE => {
                if !matches!(
                    slot_cells.get(part_slot),
                    Some(ScriptValue::TextString(_) | ScriptValue::IntegerNumber(_))
                ) {
                    break;
                }
            }
            NumberStep::JoinComparedParts {
                part_count,
                target_slot,
                part_items,
            } if IS_WIDE => {
                let part_items = part_items
                    .get(..usize::from(part_count))
                    .unwrap_or_default();
                // `===` or `!==` with the other side, a string: by the
                // parts' bytes, and on past the comparison.
                if let NumberStep::CompareInto {
                    true_mask,
                    target_slot: compared_target,
                    left_slot,
                    right_slot,
                } = *pass_steps!(1).read_step()
                    && let Some(is_same) = compare_joined_parts(
                        slot_cells,
                        aside_source.constant_values,
                        part_items,
                        if left_slot == target_slot {
                            right_slot
                        } else {
                            left_slot
                        },
                    )
                {
                    write_truth!(compared_target, is_same == (true_mask & 0b010 != 0));
                    step_place = pass_steps!(2);
                    go_on!();
                }
                if let NumberStep::JumpEqualSlot {
                    is_identical: true,
                    left_slot,
                    right_slot,
                    equal_index,
                    other_index,
                } = *pass_steps!(1).read_step()
                    && let Some(is_same) = compare_joined_parts(
                        slot_cells,
                        aside_source.constant_values,
                        part_items,
                        if left_slot == target_slot {
                            right_slot
                        } else {
                            left_slot
                        },
                    )
                {
                    check_time!();
                    // The jump is the next step's.
                    this_place = pass_steps!(1);
                    go_to_either!(is_same, equal_index, other_index)
                }
                if !join_known_parts(
                    slot_cells,
                    aside_source.constant_values,
                    u32::from(target_slot),
                    part_items,
                ) {
                    break;
                }
            }
            NumberStep::JoinKeyParts {
                part_count,
                target_slot,
                part_items,
            } if IS_WIDE => {
                let part_items = part_items
                    .get(..usize::from(part_count))
                    .unwrap_or_default();
                if let NumberStep::ReadSlotItem {
                    read_kind,
                    target_slot: read_target,
                    container_slot,
                    ..
                } = *pass_steps!(1).read_step()
                    && read_joined_item(
                        slot_cells,
                        aside_source.constant_values,
                        part_items,
                        ([read_target, container_slot], read_kind),
                    )
                {
                    step_place = pass_steps!(2);
                    go_on!();
                }
                if let NumberStep::WriteSlotItem {
                    is_moved,
                    container_slot,
                    read_target: NO_READ_SLOT,
                    stored_operand: StoredOperand::SlotValue(stored_slot),
                    ..
                } = *pass_steps!(1).read_step()
                    && write_joined_item(
                        slot_cells,
                        aside_source.constant_values,
                        part_items,
                        (container_slot, stored_slot, is_moved),
                    )
                {
                    step_place = pass_steps!(2);
                    go_on!();
                }
                if !join_known_parts(
                    slot_cells,
                    aside_source.constant_values,
                    u32::from(target_slot),
                    part_items,
                ) {
                    break;
                }
            }
            NumberStep::AppendPart {
                target_slot,
                part_operand,
            } if IS_WIDE => {
                if !append_known_part(
                    slot_cells,
                    aside_source.constant_values,
                    u32::from(target_slot),
                    part_operand,
                ) {
                    break;
                }
            }
            NumberStep::TakeCached {
                target_slot,
                cache_index,
            } if IS_WIDE => {
                if !take_cached(
                    slot_cells,
                    aside_source.cached_items,
                    target_slot,
                    cache_index,
                ) {
                    break;
                }
            }
            NumberStep::TakeConstant {
                target_slot,
                constant_index,
            } if IS_WIDE => take_constant(
                slot_cells,
                aside_source.constant_values,
                target_slot,
                constant_index,
            ),
            NumberStep::ReadCharacter {
                target_slot,
                container_slot,
                offset_value,
            } if IS_WIDE => {
                if let Some(found_number) =
                    read_nearby_keyed(slot_cells, container_slot, i64::from(offset_value))
                {
                    write_whole!(target_slot, found_number);
                    step_place = pass_steps!(1);
                    go_on!();
                }
                #[cfg(not(nphp_runtime))]
                if let Some(found_float) =
                    read_list_float(slot_cells, container_slot, offset_value as usize)
                {
                    write_float!(target_slot, found_float);
                    step_place = pass_steps!(1);
                    go_on!();
                }
                if !read_character_into(
                    slot_cells,
                    [u32::from(target_slot), u32::from(container_slot)],
                    i64::from(offset_value),
                ) {
                    run_item!()
                }
            }
            NumberStep::RefillArray {
                kept_slot,
                fill_count,
                constant_index,
                filled_places,
            } if IS_WIDE => {
                if let Some(written_value) =
                    aside_source.constant_values.get(constant_index as usize)
                    && refill_slot_array(
                        slot_cells,
                        written_value,
                        (kept_slot, filled_places),
                        this_place.read_parts(fill_count.into()),
                    )
                {
                    step_place = pass_steps!(2 + usize::from(fill_count));
                    go_on!();
                }
                run_item!()
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::RefillTable {
                kept_slot,
                add_count,
            } if IS_WIDE => {
                if refill_slot_table(
                    slot_cells,
                    aside_source.constant_values,
                    kept_slot,
                    this_place.read_parts(add_count.into()),
                ) {
                    step_place = pass_steps!(2 + usize::from(add_count));
                    go_on!();
                }
                run_item!()
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::AddPlace { .. } if IS_WIDE => run_item!(),
            #[cfg(not(nphp_runtime))]
            NumberStep::PushSlots {
                argument_count,
                target_slot,
                container_slot,
                argument_slot,
            } if IS_WIDE => {
                let Some(new_count) =
                    push_slot_items(slot_cells, container_slot, (argument_slot, argument_count))
                else {
                    run_item!()
                };
                if target_slot != NO_READ_SLOT {
                    write_whole!(target_slot, i64::from(new_count));
                }
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::TakeInner {
                place_index,
                target_slot,
                kept_slot,
            } if IS_WIDE => {
                if !take_slot_array(
                    slot_cells,
                    [target_slot, kept_slot].map(usize::from),
                    place_index.into(),
                ) {
                    break;
                }
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::PopSlot {
                target_slot,
                container_slot,
            } if IS_WIDE => {
                if !pop_slot_item(slot_cells, target_slot, container_slot) {
                    run_item!()
                }
            }
            NumberStep::RunItem | NumberStep::FillPlace { .. } if IS_WIDE => run_item!(),
            NumberStep::AppendSlot {
                container_slot,
                stored_operand,
                ..
            } if IS_WIDE => {
                let source_value = match stored_operand {
                    StoredOperand::SlotValue(source_slot) => slot_cells.get_operand(source_slot),
                    StoredOperand::ConstantItem(constant_index) => {
                        aside_source.constant_values.get(constant_index as usize)
                    }
                };
                if let Some(&ScriptValue::IntegerNumber(source_number)) = source_value
                    && append_number(slot_cells, container_slot, source_number)
                {
                    step_place = pass_steps!(2);
                    go_on!();
                }
                run_item!()
            }
            NumberStep::AddThenAppend {
                container_slot,
                target_slot,
                left_slot,
                right_slot,
            } if IS_WIDE => {
                if let Some(&ScriptValue::IntegerNumber(left_number)) = slot_cells.get(left_slot)
                    && let Some(&ScriptValue::IntegerNumber(right_number)) =
                        slot_cells.get(right_slot)
                    && let Some(new_number) = left_number.checked_add(right_number)
                    && append_number(slot_cells, container_slot, new_number)
                {
                    step_place = pass_steps!(3);
                    go_on!();
                }
                compute_slots!(
                    AddOperator,
                    [target_slot, left_slot, right_slot],
                    i64::checked_add,
                    +
                );
            }
            NumberStep::ReadAddTurns {
                container_slot,
                key_slot,
                first_target,
                total_slot,
            } if IS_WIDE => {
                if !crate::script_clock::is_time_pending()
                    && let Some((limit_value, end_place)) =
                        read_turn_limit(pass_steps!(2), slot_cells)
                    && let Some(&ScriptValue::IntegerNumber(key_number)) = slot_cells.get(key_slot)
                    && let Some(&ScriptValue::IntegerNumber(total_number)) =
                        slot_cells.get(total_slot)
                    && let Some([next_key, new_total, found_number]) = add_list_turns(
                        slot_cells,
                        container_slot,
                        [key_number, limit_value, total_number],
                    )
                {
                    write_whole!(first_target, found_number);
                    write_whole!(total_slot, new_total);
                    write_whole!(key_slot, next_key);
                    // Another element is not one of these: this step
                    // again, which then runs as it does alone.
                    if next_key >= limit_value {
                        step_place = end_place;
                    }
                    go_on!();
                }
                if let Some(&ScriptValue::IntegerNumber(key_number)) = slot_cells.get(key_slot)
                    && let Some(found_number) =
                        read_nearby_keyed(slot_cells, container_slot, key_number)
                {
                    write_whole!(first_target, found_number);
                    add_then!(found_number, total_slot, total_slot, pass_steps!(1));
                }
                if !read_slot_item(
                    slot_cells,
                    u32::from(first_target),
                    u32::from(container_slot),
                    u32::from(key_slot),
                    OffsetReadKind::PlainRead,
                ) {
                    run_aside!()
                }
            }
            NumberStep::AddAppendTurns {
                container_slot,
                target_slot,
                key_slot,
                other_slot,
            } if IS_WIDE => {
                if let Some(&ScriptValue::IntegerNumber(key_number)) = slot_cells.get(key_slot)
                    && let Some(&ScriptValue::IntegerNumber(other_number)) =
                        slot_cells.get(other_slot)
                    && let Some(first_number) = key_number.checked_add(other_number)
                {
                    if !crate::script_clock::is_time_pending()
                        && let Some((limit_value, end_place)) =
                            read_turn_limit(pass_steps!(3), slot_cells)
                        && let Some(wanted_count) = limit_value
                            .checked_sub(key_number)
                            .and_then(|turn_count| usize::try_from(turn_count).ok())
                        && wanted_count != 0
                    {
                        let added_count = append_number_turns(
                            slot_cells,
                            container_slot,
                            first_number,
                            wanted_count,
                        );
                        // No room, or no list of the script's own: this
                        // turn as the step runs alone.
                        if added_count != 0 {
                            // As many as the limit is away, at most.
                            let added_number = added_count as i64;
                            write_whole!(target_slot, first_number + (added_number - 1));
                            write_whole!(key_slot, key_number + added_number);
                            if key_number + added_number >= limit_value {
                                step_place = end_place;
                            }
                            go_on!();
                        }
                    }
                    if append_number(slot_cells, container_slot, first_number) {
                        step_place = pass_steps!(3);
                        go_on!();
                    }
                }
                compute_slots!(
                    AddOperator,
                    [target_slot, key_slot, other_slot],
                    i64::checked_add,
                    +
                );
            }
            NumberStep::ReadThenAdd {
                container_slot,
                key_slot,
                first_target,
                second_target,
                second_left,
            } if IS_WIDE => {
                if let Some(&ScriptValue::IntegerNumber(key_number)) = slot_cells.get(key_slot)
                    && let Some(found_number) =
                        read_nearby_keyed(slot_cells, container_slot, key_number)
                {
                    write_whole!(first_target, found_number);
                    add_then!(found_number, second_target, second_left, pass_steps!(1));
                }
                if !read_slot_item(
                    slot_cells,
                    u32::from(first_target),
                    u32::from(container_slot),
                    u32::from(key_slot),
                    OffsetReadKind::PlainRead,
                ) {
                    run_aside!()
                }
            }
            NumberStep::ReadKnownThenAdd {
                read_kind,
                container_slot,
                first_target,
                second_target,
                second_left,
                known_key,
            } if IS_WIDE => {
                if let Some(found_number) = read_nearby_known(
                    slot_cells,
                    aside_source.constant_values,
                    container_slot,
                    known_key,
                ) {
                    write_whole!(first_target, found_number);
                    add_then!(found_number, second_target, second_left, pass_steps!(1));
                }
                if !read_known_item(
                    slot_cells,
                    aside_source.constant_values,
                    [u32::from(first_target), u32::from(container_slot)],
                    (known_key, read_kind),
                ) {
                    break;
                }
            }
            NumberStep::ReadKeyedThenAdd {
                container_slot,
                first_target,
                second_target,
                second_left,
                offset_value,
            } if IS_WIDE => {
                if let Some(found_number) =
                    read_nearby_keyed(slot_cells, container_slot, i64::from(offset_value))
                {
                    write_whole!(first_target, found_number);
                    add_then!(found_number, second_target, second_left, pass_steps!(1));
                }
                #[cfg(not(nphp_runtime))]
                if let Some(found_float) =
                    read_list_float(slot_cells, container_slot, offset_value as usize)
                {
                    write_float!(first_target, found_float);
                    add_float_then!(found_float, second_target, second_left, pass_steps!(1));
                }
                if !read_character_into(
                    slot_cells,
                    [u32::from(first_target), u32::from(container_slot)],
                    i64::from(offset_value),
                ) {
                    run_item!()
                }
            }
            NumberStep::ReadKnownItem {
                read_kind,
                target_slot,
                container_slot,
                known_key,
            } if IS_WIDE => {
                match read_nearby_value(
                    slot_cells,
                    aside_source.constant_values,
                    container_slot,
                    known_key,
                ) {
                    Some(NearbyValue::WholeNumber(found_number)) => {
                        write_whole!(target_slot, found_number);
                    }
                    Some(NearbyValue::TextString(found_text)) => {
                        match slot_cells.get_mut(target_slot) {
                            Some(ScriptValue::TextString(held_text)) => *held_text = found_text,
                            Some(slot_cell) => {
                                replace_value(slot_cell, ScriptValue::TextString(found_text));
                            }
                            None => break 'step_loop,
                        }
                    }
                    None => {
                        if !read_known_item(
                            slot_cells,
                            aside_source.constant_values,
                            [u32::from(target_slot), u32::from(container_slot)],
                            (known_key, read_kind),
                        ) {
                            break;
                        }
                    }
                }
            }
            NumberStep::WriteKnownItem {
                is_moved,
                read_kind,
                container_slot,
                read_target,
                known_key,
                stored_operand,
            } if IS_WIDE => {
                let stored_number = read_stored_number(slot_cells, stored_operand);
                if let Some(new_number) = stored_number
                    && write_nearby_known(
                        slot_cells,
                        aside_source.constant_values,
                        (container_slot, known_key),
                        new_number,
                    )
                {
                } else if !write_known_item(
                    slot_cells,
                    aside_source.constant_values,
                    (u32::from(container_slot), known_key),
                    (stored_operand, is_moved),
                ) {
                    break;
                }
                give_written!(
                    stored_number,
                    (stored_operand, is_moved),
                    (read_target, read_kind),
                    1
                );
            }
            NumberStep::ReadPathItem {
                read_kind,
                key_count,
                target_slot,
                container_slot,
                change_index,
            } if IS_WIDE => {
                // The element is there, and the step this read leads to
                // adds to it: both at once, and on after that step.
                if change_index != 0
                    && let change_place = find_jump!(change_index)
                    && let Some(held_number) =
                        add_number_path(slot_cells, aside_source.constant_values, change_place)
                {
                    write_whole!(target_slot, held_number);
                    // Safety: that step has as many keys after it as this one.
                    step_place = unsafe { change_place.find_later(1 + usize::from(key_count)) };
                    go_on!();
                }
                let key_start = find_index!() + aside_source.first_index + 1;
                let key_end = key_start + usize::from(key_count);
                if read_number_path(slot_cells, aside_source.constant_values, this_place) {
                    step_place = pass_steps!(1 + usize::from(key_count));
                    go_on!();
                }
                let Some(path_steps) = aside_source.step_items.get(key_start..key_end) else {
                    break 'step_loop;
                };
                if !read_path_at(
                    slot_cells,
                    aside_source.constant_values,
                    path_steps,
                    (
                        u32::from(target_slot),
                        ValueOperand::SlotValue(u32::from(container_slot)),
                        read_kind,
                    ),
                ) {
                    break 'step_loop;
                }
                step_place = pass_steps!(1 + usize::from(key_count));
                go_on!();
            }
            NumberStep::ChangePathItem {
                is_moved,
                key_count,
                read_kind,
                container_slot,
                read_target,
                path_action,
                stored_operand,
            } if IS_WIDE => {
                if key_count == 1
                    && matches!(path_action, PathAction::RemoveItem)
                    && let NumberStep::PathKey { quick_key } = *pass_steps!(1).read_step()
                    && (quick_key.find_key_slot().is_some_and(|key_slot| {
                        matches!(slot_cells.get(key_slot), Some(ScriptValue::TextString(_)))
                            && remove_held_text(slot_cells, (container_slot, key_slot))
                    }) || remove_quick_number(
                        slot_cells,
                        aside_source.constant_values,
                        container_slot,
                        quick_key,
                    ))
                {
                    step_place = pass_steps!(2);
                    go_on!();
                }
                let key_start = find_index!() + aside_source.first_index + 1;
                let key_end = key_start + usize::from(key_count);
                let stored_number = match read_target {
                    NO_READ_SLOT => None,
                    _ => read_stored_number(slot_cells, stored_operand),
                };
                if (key_count == 1
                    && matches!(
                        path_action,
                        PathAction::ComputeNumber(_) | PathAction::StepValue { .. }
                    )
                    && change_keyed_step(slot_cells, aside_source.constant_values, this_place))
                    || change_number_path(slot_cells, aside_source.constant_values, this_place)
                {
                    step_place = pass_steps!(usize::from(key_count));
                    // The path read after this one, with its keys.
                    give_written!(
                        stored_number,
                        (stored_operand, is_moved),
                        (read_target, read_kind),
                        1 + usize::from(key_count)
                    );
                    step_place = pass_steps!(1);
                    go_on!();
                }
                let Some(path_steps) = aside_source.step_items.get(key_start..key_end) else {
                    break 'step_loop;
                };
                if !change_path_at(
                    slot_cells,
                    aside_source.constant_values,
                    path_steps,
                    (u32::from(container_slot), path_action),
                    (stored_operand, is_moved, NO_RESULT_SLOT),
                ) {
                    break 'step_loop;
                }
                step_place = pass_steps!(1 + usize::from(key_count));
                go_on!();
            }
            NumberStep::WriteSlotItem {
                is_moved,
                read_kind,
                container_slot,
                key_slot,
                read_target,
                stored_operand,
            } if IS_WIDE => {
                let stored_number = read_stored_number(slot_cells, stored_operand);
                if let Some(new_number) = stored_number
                    && let Some(&ScriptValue::IntegerNumber(key_number)) = slot_cells.get(key_slot)
                    && (write_nearby_keyed(slot_cells, container_slot, key_number, new_number)
                        || store_keyed_number(slot_cells, container_slot, key_number, new_number))
                {
                } else if let Some(ScriptValue::TextString(_)) = slot_cells.get(key_slot)
                    && let StoredOperand::SlotValue(stored_slot) = stored_operand
                    && write_held_text(
                        slot_cells,
                        (u32::from(container_slot), u32::from(key_slot)),
                        stored_slot,
                        is_moved,
                    )
                {
                } else if !write_keyed_item(
                    slot_cells,
                    aside_source.constant_values,
                    (
                        u32::from(container_slot),
                        ValueOperand::SlotValue(u32::from(key_slot)),
                    ),
                    (stored_operand, is_moved),
                ) {
                    run_aside!()
                }
                give_written!(
                    stored_number,
                    (stored_operand, is_moved),
                    (read_target, read_kind),
                    1
                );
            }
            NumberStep::WriteNumberItem {
                is_moved,
                read_kind,
                container_slot,
                read_target,
                key_number,
                stored_operand,
            } if IS_WIDE => {
                let stored_number = read_stored_number(slot_cells, stored_operand);
                if let Some(new_number) = stored_number
                    && (write_nearby_keyed(
                        slot_cells,
                        container_slot,
                        i64::from(key_number),
                        new_number,
                    ) || store_keyed_number(
                        slot_cells,
                        container_slot,
                        i64::from(key_number),
                        new_number,
                    ))
                {
                } else if !write_keyed_item(
                    slot_cells,
                    aside_source.constant_values,
                    (
                        u32::from(container_slot),
                        ValueOperand::ConstantValue(i64::from(key_number)),
                    ),
                    (stored_operand, is_moved),
                ) {
                    run_aside!()
                }
                give_written!(
                    stored_number,
                    (stored_operand, is_moved),
                    (read_target, read_kind),
                    1
                );
            }
            NumberStep::WalkNext {
                list_slot,
                value_slot,
                key_slot,
                body_index,
            } if IS_WIDE => {
                check_time!();
                walk_next!(list_slot, value_slot, key_slot, body_index);
            }
            NumberStep::WalkThenJumpEqual {
                ends_walk,
                total_slot,
                list_slot,
                value_slot,
                key_slot,
                compared_key,
                equal_index,
                other_index,
            } if IS_WIDE => {
                check_time!();
                walk_compared!(
                    [list_slot, value_slot, key_slot],
                    compared_key,
                    [equal_index, other_index],
                    ends_walk,
                    (total_slot != NO_READ_SLOT).then_some(total_slot)
                );
            }
            NumberStep::AddWalkJumpEqual {
                ends_walk,
                target_slot,
                added_slot,
                list_slot,
                value_slot,
                key_slot,
                compared_key,
                equal_index,
                other_index,
            } if IS_WIDE => {
                check_time!();
                if let Some(&ScriptValue::IntegerNumber(added_number)) = slot_cells.get(added_slot)
                    && let Some(ScriptValue::IntegerNumber(target_number)) =
                        slot_cells.get_mut(target_slot)
                    && let Some(sum_number) = target_number.checked_add(added_number)
                {
                    *target_number = sum_number;
                } else {
                    compute_slots!(
                        AddOperator,
                        [target_slot, target_slot, added_slot],
                        i64::checked_add,
                        +
                    );
                }
                // A turn with another key that comes back here adds the
                // value it walked to, and nothing else.
                let run_total =
                    (other_index == 0 && added_slot == value_slot).then_some(target_slot);
                // The walk is the step after the sum's.
                step_place = pass_steps!(1);
                walk_compared!(
                    [list_slot, value_slot, key_slot],
                    compared_key,
                    [equal_index, other_index],
                    ends_walk,
                    run_total
                );
            }
            NumberStep::WalkTurns {
                list_slot,
                value_slot,
                key_slot,
                body_index,
                ..
            } if IS_WIDE => {
                check_time!();
                if run_walk_turns(slot_cells, step_place.read_step()) {
                    step_place = pass_steps!(1);
                    go_on!();
                }
                // No element left, or one for the turn's own steps.
                walk_next!(list_slot, value_slot, key_slot, body_index);
            }
            NumberStep::AddThenWalk {
                target_slot,
                added_slot,
                list_slot,
                value_slot,
                key_slot,
                body_index,
            } if IS_WIDE => {
                check_time!();
                if let Some(&ScriptValue::IntegerNumber(added_number)) = slot_cells.get(added_slot)
                    && let Some(ScriptValue::IntegerNumber(target_number)) =
                        slot_cells.get_mut(target_slot)
                    && let Some(sum_number) = target_number.checked_add(added_number)
                {
                    *target_number = sum_number;
                } else {
                    compute_slots!(
                        AddOperator,
                        [target_slot, target_slot, added_slot],
                        i64::checked_add,
                        +
                    );
                }
                // The walk is the step after the sum's.
                step_place = pass_steps!(1);
                walk_next!(list_slot, value_slot, key_slot, body_index);
            }
            NumberStep::ReadSlotItem {
                read_kind,
                target_slot,
                container_slot,
                key_slot,
            } if IS_WIDE => {
                if let Some(&ScriptValue::IntegerNumber(key_number)) = slot_cells.get(key_slot)
                    && let Some(found_number) =
                        read_nearby_keyed(slot_cells, container_slot, key_number)
                {
                    write_whole!(target_slot, found_number);
                } else if let Some(ScriptValue::TextString(_)) = slot_cells.get(key_slot) {
                    if !read_slot_slowly(
                        slot_cells,
                        [
                            u32::from(target_slot),
                            u32::from(container_slot),
                            u32::from(key_slot),
                        ],
                        read_kind,
                    ) {
                        run_aside!()
                    }
                } else if read_kind.is_quiet()
                    && let Some(ScriptValue::IntegerNumber(_)) = slot_cells.get(key_slot)
                    && let Some(ScriptValue::ArrayItems(array_value)) =
                        slot_cells.get(container_slot)
                    && array_value.find_view().count_elements() == 0
                {
                    // `isset`, `empty` and `??` of an array with nothing:
                    // no key is looked for.
                    match slot_cells.get_mut(target_slot) {
                        Some(ScriptValue::NullValue) => {}
                        Some(target_cell) => replace_value(target_cell, ScriptValue::NullValue),
                        None => break 'step_loop,
                    }
                } else if !read_slot_item(
                    slot_cells,
                    u32::from(target_slot),
                    u32::from(container_slot),
                    u32::from(key_slot),
                    read_kind,
                ) {
                    run_aside!()
                }
            }
            NumberStep::CountSlot {
                target_slot,
                source_slot,
            } if IS_WIDE => {
                let Some(ScriptValue::ArrayItems(array_value)) = slot_cells.get(source_slot) else {
                    break;
                };
                write_whole!(target_slot, array_value.find_view().count_elements() as i64);
            }
            NumberStep::CountThenAdd {
                first_target,
                source_slot,
                second_target,
                second_left,
            } if IS_WIDE => {
                let Some(ScriptValue::ArrayItems(array_value)) = slot_cells.get(source_slot) else {
                    break;
                };
                let found_count = array_value.find_view().count_elements() as i64;
                write_whole!(first_target, found_count);
                add_then!(found_count, second_target, second_left, pass_steps!(1));
            }
            NumberStep::RefillAppend {
                container_slot,
                source_slot,
                constant_index,
            } if IS_WIDE => {
                match refill_then_append(
                    slot_cells,
                    aside_source.constant_values,
                    [container_slot, source_slot],
                    constant_index,
                ) {
                    0 => run_aside!(),
                    done_count => {
                        step_place = pass_steps!(done_count);
                        go_on!();
                    }
                }
            }
            NumberStep::TakeDefault {
                target_slot,
                cache_index,
                kept_index,
                missing_index,
            } if IS_WIDE => {
                if let Some(&Some(ScriptValue::IntegerNumber(kept_number))) =
                    aside_source.cached_items.get(cache_index as usize)
                {
                    write_whole!(target_slot, kept_number);
                    step_place = find_jump!(kept_index);
                    go_on!();
                }
                let is_kept = take_cached(
                    slot_cells,
                    aside_source.cached_items,
                    target_slot,
                    cache_index,
                );
                go_to_either!(is_kept, kept_index, missing_index)
            }
            NumberStep::CountMoved {
                target_slot,
                source_slot,
            } if IS_WIDE => {
                let Some(source_cell @ ScriptValue::ArrayItems(_)) =
                    slot_cells.get_mut(source_slot)
                else {
                    break;
                };
                let ScriptValue::ArrayItems(array_value) = source_cell.take_value() else {
                    break;
                };
                write_whole!(target_slot, array_value.find_view().count_elements() as i64);
            }
            NumberStep::CountCached {
                target_slot,
                source_slot,
                cache_index,
            } if IS_WIDE => {
                // A constant that holds an array, with a slot between that
                // holds nothing to let go of: counted where it is.
                if let Some(Some(ScriptValue::ArrayItems(array_value))) =
                    aside_source.cached_items.get(cache_index as usize)
                    && let Some(
                        ScriptValue::NoValue
                        | ScriptValue::IntegerNumber(_)
                        | ScriptValue::BooleanValue(_),
                    ) = slot_cells.get(source_slot)
                {
                    write_whole!(target_slot, array_value.find_view().count_elements() as i64);
                    step_place = pass_steps!(2);
                    go_on!();
                }
                if !take_cached(
                    slot_cells,
                    aside_source.cached_items,
                    source_slot,
                    cache_index,
                ) {
                    break;
                }
            }
            NumberStep::CastToList {
                target_slot,
                source_slot,
            } if IS_WIDE => {
                if !cast_to_list(slot_cells, [u32::from(target_slot), u32::from(source_slot)]) {
                    run_item!()
                }
            }
            NumberStep::JumpEqualCharacter {
                text_byte,
                container_slot,
                offset_value,
                equal_index,
                other_index,
            } if IS_WIDE => {
                let found_byte = unwrap_number!(read_character_of(
                    slot_cells,
                    u32::from(container_slot),
                    i64::from(offset_value)
                ));
                go_to_either!(found_byte == text_byte, equal_index, other_index)
            }
            NumberStep::ComputeTurned {
                arithmetic_operator,
                target_slot,
                right_slot,
                left_number,
            } if IS_WIDE => {
                let right_number = match slot_cells.get(right_slot) {
                    Some(&ScriptValue::IntegerNumber(right_number)) => right_number,
                    Some(&ScriptValue::BooleanValue(is_true))
                        if matches!(
                            arithmetic_operator,
                            ArithmeticOperator::SubtractOperator
                                | ArithmeticOperator::MultiplyOperator
                        ) =>
                    {
                        i64::from(is_true)
                    }
                    _ => run_aside!(),
                };
                write_number!(
                    target_slot,
                    unwrap_number!(compute_all_integers(
                        arithmetic_operator,
                        left_number,
                        right_number
                    ))
                );
            }
            NumberStep::OrderSlots {
                target_slot,
                left_slot,
                right_slot,
            } if IS_WIDE => {
                let (left_number, right_number) = (read_whole!(left_slot), read_whole!(right_slot));
                write_whole!(target_slot, left_number.cmp(&right_number) as i64);
            }
            NumberStep::CastSlot {
                cast_kind,
                target_slot,
                source_slot,
            } if IS_WIDE => unwrap_number!(cast_slot_value(
                slot_cells,
                cast_kind,
                target_slot,
                source_slot
            )),
            NumberStep::CastToWhole {
                target_slot,
                source_slot,
            } if IS_WIDE => match slot_cells.get(source_slot) {
                Some(&ScriptValue::IntegerNumber(source_number)) => {
                    write_whole!(target_slot, source_number);
                }
                Some(&ScriptValue::BooleanValue(is_true)) => {
                    write_whole!(target_slot, i64::from(is_true));
                }
                Some(&ScriptValue::FloatNumber(source_float)) if is_integer_range(source_float) => {
                    write_whole!(target_slot, source_float as i64);
                }
                _ => unwrap_number!(cast_slot_value(
                    slot_cells,
                    CastKind::IntegerNumber,
                    target_slot,
                    source_slot
                )),
            },
            NumberStep::CastToFloat {
                target_slot,
                source_slot,
            } if IS_WIDE => match slot_cells.get(source_slot) {
                Some(&ScriptValue::IntegerNumber(source_number)) => {
                    write_float!(target_slot, convert_whole(source_number));
                }
                Some(&ScriptValue::FloatNumber(source_float)) => {
                    write_float!(target_slot, source_float);
                }
                _ => unwrap_number!(cast_slot_value(
                    slot_cells,
                    CastKind::FloatNumber,
                    target_slot,
                    source_slot
                )),
            },
            NumberStep::CastToTruth {
                target_slot,
                source_slot,
            } if IS_WIDE => match slot_cells.get(source_slot) {
                Some(&ScriptValue::IntegerNumber(source_number)) => {
                    write_truth!(target_slot, source_number != 0);
                }
                Some(&ScriptValue::BooleanValue(is_true)) => {
                    write_truth!(target_slot, is_true);
                }
                _ => unwrap_number!(cast_slot_value(
                    slot_cells,
                    CastKind::BooleanValue,
                    target_slot,
                    source_slot
                )),
            },
            NumberStep::TestType {
                cast_kind,
                accepted_types,
                target_slot,
                source_slot,
            } if IS_WIDE => match slot_cells
                .get(source_slot)
                .and_then(|source_value| test_accepted_type(source_value, accepted_types))
            {
                Some(is_accepted) => write_truth!(target_slot, is_accepted),
                None => unwrap_number!(cast_slot_value(
                    slot_cells,
                    cast_kind,
                    target_slot,
                    source_slot
                )),
            },
            NumberStep::JumpType {
                cast_kind,
                accepted_types,
                target_slot,
                source_slot,
                true_index,
                false_index,
                type_offsets,
            } if IS_WIDE => {
                #[cfg(not(nphp_runtime))]
                {
                    let type_offset = slot_cells
                        .get(source_slot)
                        .and_then(|source_value| type_offsets.get(source_value.find_type_index()))
                        .copied()
                        .unwrap_or(0);
                    if type_offset != 0 {
                        // One of the steps ([`join_type_tests`]).
                        step_place = pass_steps!(usize::from(type_offset));
                        go_on!();
                    }
                }
                #[cfg(nphp_runtime)]
                let _ = type_offsets;
                let is_accepted = match slot_cells
                    .get(source_slot)
                    .and_then(|source_value| test_accepted_type(source_value, accepted_types))
                {
                    Some(is_accepted) => {
                        write_truth!(target_slot, is_accepted);
                        is_accepted
                    }
                    None => {
                        unwrap_number!(cast_slot_value(
                            slot_cells,
                            cast_kind,
                            target_slot,
                            source_slot
                        ));
                        matches!(
                            slot_cells.get(target_slot),
                            Some(ScriptValue::BooleanValue(true))
                        )
                    }
                };
                go_to_either!(is_accepted, true_index, false_index)
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::ChooseTypeThenAdd {
                cast_kind,
                true_number,
                false_number,
                accepted_types,
                source_slot,
                first_target,
                second_target,
                second_left,
                add_index,
            } if IS_WIDE => {
                let source_value = unwrap_number!(slot_cells.get(source_slot));
                let is_accepted = match test_accepted_type(source_value, accepted_types) {
                    Some(is_accepted) => is_accepted,
                    None => unwrap_number!(test_any_type(source_value, cast_kind)),
                };
                let chosen_number = i64::from(core::hint::select_unpredictable(
                    is_accepted,
                    true_number,
                    false_number,
                ));
                write_whole!(first_target, chosen_number);
                add_then!(
                    chosen_number,
                    second_target,
                    second_left,
                    find_jump!(add_index)
                )
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::WalkShared {
                list_slot,
                walked_slot,
                value_slot,
                body_index,
            } if IS_WIDE => {
                check_time!();
                unwrap_number!(super::shared_steps::turn_shared_loop(
                    slot_cells,
                    [
                        u32::from(list_slot) + 1,
                        walked_slot.into(),
                        value_slot.into()
                    ]
                ));
                step_place = find_jump!(body_index);
                go_on!();
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::TurnPlainWalk {
                list_slot,
                walked_slot,
                plain_slot,
                body_index,
            } if IS_WIDE => {
                check_time!();
                if !super::quick_shared::turn_plain_walk(
                    slot_cells,
                    [list_slot.into(), walked_slot.into(), plain_slot.into()],
                ) {
                    break 'step_loop;
                }
                step_place = find_jump!(body_index);
                go_on!();
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::ChangeShared {
                arithmetic_operator,
                shared_slot,
                right_slot,
                given_slot,
                after_index,
                right_number,
            } if IS_WIDE => {
                let right_number = if right_slot == NO_READ_SLOT {
                    right_number
                } else {
                    read_whole!(right_slot)
                };
                if !super::quick_shared::change_shared_number(
                    slot_cells,
                    arithmetic_operator,
                    [shared_slot.into(), NO_RESULT_SLOT],
                    right_number,
                ) {
                    break 'step_loop;
                }
                if HAS_CLOSURES && given_slot != NO_READ_SLOT {
                    let given_number = unwrap_number!(super::quick_shared::read_shared_number(
                        slot_cells,
                        shared_slot.into()
                    ));
                    write_whole!(given_slot, given_number);
                }
                step_place = find_jump!(after_index);
                go_on!();
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::ReadShared {
                target_slot,
                shared_slot,
            } if IS_WIDE => {
                let shared_number = unwrap_number!(super::quick_shared::read_shared_number(
                    slot_cells,
                    shared_slot.into()
                ));
                write_whole!(target_slot, shared_number);
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::WriteShared {
                shared_slot,
                source_slot,
            } if IS_WIDE => {
                if !super::quick_shared::write_shared_number(
                    slot_cells,
                    shared_slot.into(),
                    source_slot.into(),
                ) {
                    break 'step_loop;
                }
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::LookClosure {
                checked_slot,
                is_named,
                function_index,
                other_index,
            } if HAS_CLOSURES => {
                let checked_value = unwrap_number!(slot_cells.get(checked_slot));
                if !super::closure_steps::calls_function(checked_value, (function_index, is_named))
                {
                    step_place = find_jump!(other_index);
                    go_on!();
                }
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::LookThenCopy {
                checked_slot,
                is_named,
                target_slot,
                value_index,
                function_index,
                other_index,
            } if HAS_CLOSURES => {
                let ScriptValue::ClosureItem(closure_value) =
                    unwrap_number!(slot_cells.get(checked_slot))
                else {
                    step_place = find_jump!(other_index);
                    go_on!();
                };
                let closure_view = closure_value.find_view();
                if !closure_view.calls_function(function_index, is_named) {
                    step_place = find_jump!(other_index);
                    go_on!();
                }
                // Any other value: the copy's own step comes next.
                if let Some(taken_number) = closure_view.find_value(value_index.into()).read_whole()
                {
                    write_whole!(target_slot, taken_number);
                    step_place = pass_steps!(2);
                    go_on!();
                }
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::CopyTaken {
                target_slot,
                closure_slot,
                value_index,
            } if HAS_CLOSURES => {
                match super::closure_steps::find_taken_number(
                    slot_cells,
                    closure_slot.into(),
                    value_index.into(),
                ) {
                    Some(taken_number) => write_whole!(target_slot, taken_number),
                    None if super::closure_steps::share_taken_reference(
                        slot_cells,
                        [target_slot, closure_slot].map(u32::from),
                        value_index.into(),
                    ) => {}
                    None => {
                        if !super::closure_steps::copy_taken_value(
                            slot_cells,
                            [target_slot, closure_slot].map(u32::from),
                            value_index.into(),
                        ) {
                            break 'step_loop;
                        }
                    }
                }
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::CopyTwoTaken {
                closure_slot,
                target_slots,
                value_indexes,
            } if HAS_CLOSURES => {
                if !super::closure_steps::copy_two_taken(
                    slot_cells,
                    closure_slot.into(),
                    target_slots.map(u32::from),
                    value_indexes,
                ) {
                    break 'step_loop;
                }
                step_place = pass_steps!(2);
                go_on!();
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::UnsetSlots {
                kept_rooms,
                variable_slots,
                next_index,
            } if HAS_CLOSURES => {
                // Most often one slot with a whole number.
                match slot_cells.get_mut(variable_slots[0]) {
                    Some(slot_cell @ ScriptValue::IntegerNumber(_))
                        if variable_slots[1] == NO_READ_SLOT =>
                    {
                        core::mem::forget(core::mem::replace(slot_cell, ScriptValue::NoValue));
                    }
                    _ => unset_body_slots(slot_cells, variable_slots, kept_rooms),
                }
                step_place = find_jump!(next_index);
                go_on!();
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::NameFunction {
                target_slot,
                function_index,
            } if HAS_CLOSURES => {
                if !super::closure_steps::name_own_function(
                    slot_cells,
                    target_slot.into(),
                    function_index,
                ) {
                    break 'step_loop;
                }
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::CreateClosure {
                target_slot,
                first_slot,
                value_count,
                function_index,
            } if HAS_CLOSURES => {
                if !super::closure_steps::create_own_closure(
                    slot_cells,
                    [target_slot, first_slot].map(u32::from),
                    (function_index, value_count.into()),
                ) {
                    break 'step_loop;
                }
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::MoveSlot {
                target_slot,
                source_slot,
            } if HAS_CLOSURES => {
                let source_cell = unwrap_number!(slot_cells.get_mut(source_slot));
                if let &mut ScriptValue::IntegerNumber(source_number) = source_cell {
                    *source_cell = ScriptValue::NoValue;
                    write_whole!(target_slot, source_number);
                } else {
                    move_other_value(slot_cells, [target_slot, source_slot]);
                }
            }
            #[cfg(not(nphp_runtime))]
            NumberStep::CopyIfSet {
                target_slot,
                source_slot,
            } if HAS_CLOSURES => match slot_cells.get(source_slot) {
                Some(&ScriptValue::IntegerNumber(source_number)) => {
                    write_whole!(target_slot, source_number);
                }
                _ => {
                    if !super::closure_steps::copy_set_value(
                        slot_cells,
                        [target_slot, source_slot].map(u32::from),
                    ) {
                        break 'step_loop;
                    }
                }
            },
            NumberStep::UnsetSlot {
                keeps_room,
                variable_slot,
            } if IS_WIDE => {
                let slot_cell = unwrap_number!(slot_cells.get_mut(variable_slot));
                #[cfg(not(nphp_runtime))]
                if HAS_CLOSURES {
                    end_slot_value(slot_cell, keeps_room);
                    step_place = pass_steps!(1);
                    go_on!();
                }
                unset_body_slot(slot_cell, keeps_room);
            }
            NumberStep::JumpPresent {
                checked_slot,
                present_index,
                missing_index,
            } if IS_WIDE => {
                let is_missing = matches!(
                    slot_cells.get(checked_slot),
                    None | Some(ScriptValue::NoValue | ScriptValue::NullValue)
                );
                go_to_either!(!is_missing, present_index, missing_index)
            }
            NumberStep::JumpTrue {
                condition_slot,
                true_index,
                false_index,
            } if IS_WIDE => {
                let is_true = match slot_cells.get(condition_slot) {
                    Some(&ScriptValue::BooleanValue(is_true)) => is_true,
                    Some(&ScriptValue::IntegerNumber(condition_number)) => condition_number != 0,
                    Some(ScriptValue::ArrayItems(array_value)) => {
                        array_value.find_view().count_elements() != 0
                    }
                    // `empty` of an element that is not there.
                    Some(ScriptValue::NullValue) => false,
                    Some(ScriptValue::TextString(text_value)) => {
                        !matches!(text_value.find_bytes(), b"" | b"0")
                    }
                    _ => break,
                };
                go_to_either!(is_true, true_index, false_index)
            }
            NumberStep::StepIfTrue {
                condition_slot,
                variable_slot,
                added_number,
                true_index,
                false_index,
            } if IS_WIDE => {
                let is_true = match slot_cells.get(condition_slot) {
                    Some(&ScriptValue::BooleanValue(is_true)) => is_true,
                    Some(&ScriptValue::IntegerNumber(condition_number)) => condition_number != 0,
                    Some(ScriptValue::ArrayItems(array_value)) => {
                        array_value.find_view().count_elements() != 0
                    }
                    // `empty` of an element that is not there.
                    Some(ScriptValue::NullValue) => false,
                    Some(ScriptValue::TextString(text_value)) => {
                        !matches!(text_value.find_bytes(), b"" | b"0")
                    }
                    _ => break,
                };
                if let Some(ScriptValue::IntegerNumber(variable_number)) =
                    slot_cells.get_mut(variable_slot)
                    && let Some(new_number) =
                        variable_number.checked_add(i64::from(is_true) * i64::from(added_number))
                {
                    *variable_number = new_number;
                    step_place = find_jump!(false_index);
                    go_on!();
                }
                go_to_either!(is_true, true_index, false_index)
            }
            NumberStep::CopyIfTrue {
                condition_slot,
                target_slot,
                true_index,
                false_index,
            } if IS_WIDE => {
                let condition_number = read_whole!(condition_slot);
                if condition_number != 0 {
                    write_whole!(target_slot, condition_number);
                    step_place = find_jump!(true_index);
                    go_on!();
                }
                core::hint::cold_path();
                step_place = find_jump!(false_index);
                go_on!();
            }
            NumberStep::CopyTwoSlots {
                first_target,
                first_source,
                second_target,
                second_source,
            } => {
                match slot_cells.get(first_source) {
                    Some(&ScriptValue::IntegerNumber(first_number)) => {
                        write_whole!(first_target, first_number);
                    }
                    _ if !IS_WIDE => break 'step_loop,
                    _ => unwrap_number!(copy_other_value(slot_cells, first_target, first_source)),
                }
                // The second step, as it is, for another value.
                step_place = pass_steps!(1);
                let Some(&ScriptValue::IntegerNumber(second_number)) =
                    slot_cells.get(second_source)
                else {
                    if !IS_WIDE {
                        break 'step_loop;
                    }
                    go_on!();
                };
                write_whole!(second_target, second_number);
            }
            NumberStep::AddFloat {
                target_slot,
                left_slot,
                float_bits,
            } => {
                let left_float = unwrap_number!(read_as_float(slot_cells, left_slot));
                write_float!(target_slot, left_float + f64::from_bits(float_bits));
            }
            NumberStep::TakeFromFloat {
                target_slot,
                left_slot,
                float_bits,
            } => {
                let left_float = unwrap_number!(read_as_float(slot_cells, left_slot));
                write_float!(target_slot, f64::from_bits(float_bits) - left_float);
            }
            NumberStep::MultiplyFloat {
                target_slot,
                left_slot,
                float_bits,
            } => {
                let left_float = unwrap_number!(read_as_float(slot_cells, left_slot));
                write_float!(target_slot, left_float * f64::from_bits(float_bits));
            }
            NumberStep::DivideFloat {
                is_turned,
                target_slot,
                left_slot,
                float_bits,
            } => {
                let slot_float = unwrap_number!(read_as_float(slot_cells, left_slot));
                let constant_float = f64::from_bits(float_bits);
                let (left_float, right_float) = if is_turned {
                    (constant_float, slot_float)
                } else {
                    (slot_float, constant_float)
                };
                if right_float == 0.0 {
                    break;
                }
                write_float!(target_slot, left_float / right_float);
            }
            NumberStep::GoTo { next_index } => {
                check_time!();
                step_place = find_jump!(next_index);
                go_on!();
            }
            NumberStep::JumpBelowNumber {
                left_slot,
                is_shifted,
                below_index,
                other_index,
                right_number,
            } => {
                check_time!();
                let Some(&ScriptValue::IntegerNumber(left_number)) = slot_cells.get(left_slot)
                else {
                    if IS_WIDE {
                        // With NAN, "not below" is not "above or equal".
                        if let Some(&ScriptValue::FloatNumber(left_float)) =
                            slot_cells.get(left_slot)
                            && !is_shifted
                            && !left_float.is_nan()
                        {
                            go_to_either!(
                                left_float < convert_whole(right_number),
                                below_index,
                                other_index
                            )
                        }
                        compare_aside!()
                    }
                    break;
                };
                go_to_either!(left_number < right_number, below_index, other_index)
            }
            NumberStep::JumpEqualNumber {
                is_identical,
                left_slot,
                equal_index,
                other_index,
                right_number,
            } => {
                check_time!();
                let Some(&ScriptValue::IntegerNumber(left_number)) = slot_cells.get(left_slot)
                else {
                    if IS_WIDE {
                        // A string, as a key of a `foreach` can be.
                        if is_identical
                            && let Some(ScriptValue::TextString(_)) = slot_cells.get(left_slot)
                        {
                            step_place = find_jump!(other_index);
                            go_on!();
                        }
                        compare_aside!()
                    }
                    break;
                };
                go_to_either!(left_number == right_number, equal_index, other_index)
            }
            NumberStep::JumpBelowSlot {
                left_slot,
                right_slot,
                below_index,
                other_index,
            } => {
                check_time!();
                let is_below = if let Some(&ScriptValue::IntegerNumber(left_number)) =
                    slot_cells.get(left_slot)
                    && let Some(&ScriptValue::IntegerNumber(right_number)) =
                        slot_cells.get(right_slot)
                {
                    left_number < right_number
                } else {
                    if IS_WIDE {
                        compare_aside!()
                    } else {
                        run_aside!()
                    }
                };
                go_to_either!(is_below, below_index, other_index)
            }
            NumberStep::JumpEqualSlot {
                left_slot,
                right_slot,
                equal_index,
                other_index,
                ..
            } => {
                check_time!();
                let is_equal = if let Some(&ScriptValue::IntegerNumber(left_number)) =
                    slot_cells.get(left_slot)
                    && let Some(&ScriptValue::IntegerNumber(right_number)) =
                        slot_cells.get(right_slot)
                {
                    left_number == right_number
                } else if IS_WIDE
                    && let Some(&ScriptValue::BooleanValue(is_left)) = slot_cells.get(left_slot)
                    && let Some(&ScriptValue::BooleanValue(is_right)) = slot_cells.get(right_slot)
                {
                    is_left == is_right
                } else {
                    jump_equal!()
                };
                go_to_either!(is_equal, equal_index, other_index)
            }
            NumberStep::JumpEqualConstant {
                is_identical,
                left_slot,
                constant_index,
                equal_index,
                other_index,
            } => {
                check_time!();
                // A string against one written in the script, as the key
                // of a `foreach` is compared: nothing to call.
                if is_identical
                    && let Some(left_cell) = slot_cells.get(left_slot)
                    && let Some(right_cell) =
                        aside_source.constant_values.get(constant_index as usize)
                    && let Some(is_same) = find_identical_text(left_cell, right_cell)
                {
                    let same_index = if is_same { equal_index } else { other_index };
                    step_place = find_jump!(same_index);
                    go_on!();
                }
                jump_equal!()
            }
            NumberStep::StartWalk {
                list_slot,
                source_slot,
                next_index,
                whole_index,
            } if IS_WIDE => {
                // The whole loop, where it only adds its values up to a
                // key.
                if whole_index != 0
                    && let whole_place = find_jump!(whole_index)
                    && let NumberStep::AddWalkJumpEqual {
                        target_slot,
                        value_slot,
                        key_slot,
                        compared_key,
                        equal_index,
                        ..
                    } = *whole_place.read_step()
                {
                    let compared_key = match compared_key.find_value() {
                        Ok(key_number) => Ok(key_number),
                        Err(constant_index) => {
                            let Some(ScriptValue::TextString(key_text)) =
                                aside_source.constant_values.get(constant_index as usize)
                            else {
                                break 'step_loop;
                            };
                            Err(key_text)
                        }
                    };
                    // A `break` goes to the step that lets go of the
                    // array; anything else the loop does for the key may
                    // go on with the elements after it.
                    // Safety: one of that step's.
                    let equal_place = unsafe { whole_place.find_jump(equal_index) };
                    let is_break = matches!(
                        *equal_place.read_step(),
                        NumberStep::UnsetSlot {
                            keeps_room: false,
                            variable_slot,
                        } if variable_slot == list_slot
                    );
                    match walk_whole_run(
                        slot_cells,
                        [source_slot, list_slot, value_slot, key_slot, target_slot],
                        compared_key,
                        is_break,
                    ) {
                        // Past that step: no array was kept.
                        Some(ComparedWalk::SameKey) => {
                            // Safety: past that step, one of the block's.
                            step_place = unsafe { equal_place.find_later(is_break.into()) };
                            go_on!();
                        }
                        // Past the walk and the step that lets go of the
                        // array.
                        Some(_) => {
                            step_place =
                                find_place!(find_jump!(next_index).find_index(number_steps) + 2);
                            go_on!();
                        }
                        None => {}
                    }
                }
                if start_slot_walk(slot_cells, list_slot, source_slot) {
                    step_place = find_jump!(next_index);
                    go_on!();
                }
                run_item!()
            }
            NumberStep::UsePointer {
                pointer_use,
                target_slot,
                source_slot,
            } if IS_WIDE => {
                // A whole number is read where it is.
                if let Some(ScriptValue::ArrayItems(pointed_array)) =
                    slot_cells.get_mut(source_slot)
                    && let pointed_view = pointed_array.find_view()
                    && let Some(item_place) = pointed_view.find_moved_place(pointer_use)
                    && let Some(found_number) = if pointer_use == PointerUse::ReadKey {
                        pointed_view.is_list().then_some(item_place as i64)
                    } else {
                        pointed_view
                            .find_place_value(item_place)
                            .and_then(|item_value| item_value.read_whole())
                    }
                {
                    pointed_array.set_pointer_place(item_place);
                    write_whole!(target_slot, found_number);
                } else if !use_slot_pointer(slot_cells, [target_slot, source_slot], pointer_use) {
                    run_item!()
                }
            }
            NumberStep::IdenticalConstant {
                target_slot,
                left_slot,
                constant_index,
            } if IS_WIDE => {
                if let Some(left_cell) = slot_cells.get(left_slot)
                    && let Some(right_cell) =
                        aside_source.constant_values.get(constant_index as usize)
                    && let Some(is_same) = find_identical_text(left_cell, right_cell)
                {
                    write_truth!(target_slot, is_same);
                } else {
                    run_aside!()
                }
            }
            NumberStep::AddIdentical {
                total_slot,
                truth_slot,
                left_slot,
                constant_index,
                next_index,
            } if IS_WIDE => {
                if let Some(left_cell) = slot_cells.get(left_slot)
                    && let Some(right_cell) =
                        aside_source.constant_values.get(constant_index as usize)
                    && let Some(is_same) = find_identical_text(left_cell, right_cell)
                {
                    write_truth!(truth_slot, is_same);
                    // The sum's own step for a total that is no whole
                    // number, or that would pass the largest.
                    if let Some(ScriptValue::IntegerNumber(total_number)) =
                        slot_cells.get_mut(total_slot)
                        && let Some(sum_number) = total_number.checked_add(i64::from(is_same))
                    {
                        *total_number = sum_number;
                        step_place = find_jump!(next_index);
                        go_on!();
                    }
                } else {
                    run_aside!()
                }
            }
            NumberStep::JumpEqualRemainder {
                right_number,
                left_slot,
                divisor_number,
                divisor_magic,
                equal_index,
                other_index,
            } => {
                let left_number = read_whole!(left_slot);
                let remainder_number =
                    unwrap_number!(take_remainder(left_number, divisor_number, divisor_magic));
                go_to_either!(
                    remainder_number == i64::from(right_number),
                    equal_index,
                    other_index
                )
            }
            NumberStep::CopyThenJumpEqual {
                target_slot,
                left_slot,
                right_slot,
                copied_number,
                equal_index,
                other_index,
            } => {
                let is_equal = read_whole!(left_slot) == read_whole!(right_slot);
                write_whole!(target_slot, copied_number);
                go_to_either!(is_equal, equal_index, other_index)
            }
            NumberStep::TurnBelowNumber {
                variable_slot,
                turn_index,
                end_index,
                limit_value,
            } => {
                check_time!();
                let Some(ScriptValue::IntegerNumber(slot_number)) =
                    slot_cells.get_mut(variable_slot)
                else {
                    break;
                };
                let new_number = unwrap_number!(slot_number.checked_add(1));
                *slot_number = new_number;
                go_to_either!(new_number < limit_value, turn_index, end_index)
            }
            NumberStep::TurnBelowSlot {
                variable_slot,
                limit_slot,
                turn_index,
                end_index,
            } => {
                check_time!();
                let limit_number = read_whole!(limit_slot);
                let Some(ScriptValue::IntegerNumber(slot_number)) =
                    slot_cells.get_mut(variable_slot)
                else {
                    break;
                };
                let new_number = unwrap_number!(slot_number.checked_add(1));
                *slot_number = new_number;
                go_to_either!(new_number < limit_number, turn_index, end_index)
            }
            NumberStep::StepThenTurn {
                step_slot,
                variable_slot,
                turn_index,
                end_index,
                limit_value,
            } => {
                check_time!();
                let Some(&ScriptValue::IntegerNumber(step_number)) = slot_cells.get(step_slot)
                else {
                    // A float, on its own; the loop's end is the next step.
                    core::hint::cold_path();
                    if !add_to_slot(slot_cells, u32::from(step_slot), 1) {
                        break;
                    }
                    step_place = pass_steps!(1);
                    go_on!();
                };
                let step_number = unwrap_number!(step_number.checked_add(1));
                let new_number = unwrap_number!(read_whole!(variable_slot).checked_add(1));
                write_whole!(step_slot, step_number);
                write_whole!(variable_slot, new_number);
                go_to_either!(new_number < limit_value, turn_index, end_index)
            }
            // The loop with fewer steps is not given the others.
            _ => break,
        }
        step_place = pass_steps!(1);
    }
    *random_source = step_source;
    if left_index == usize::MAX {
        step_place.find_index(number_steps)
    } else {
        left_index
    }
}

/// The whole number a step stores, when it stores a slot's.
#[inline(always)]
fn read_stored_number(slot_cells: &[ScriptValue], stored_operand: StoredOperand) -> Option<i64> {
    let StoredOperand::SlotValue(stored_slot) = stored_operand else {
        return None;
    };
    match slot_cells.get(stored_slot as usize) {
        Some(&ScriptValue::IntegerNumber(stored_number)) => Some(stored_number),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{NumberStep, create_number_step};
    use crate::script_bytecode::compile_bytecode;
    use crate::script_interpreter::create_run_block;
    use crate::script_reader::read_script_source;
    use crate::value_rules::CastKind;

    /// The loop of numbers casts by itself, never through the steps of
    /// arrays: those take no number with a fraction, and `(int) $eighths`
    /// left this loop in every turn while `(int)` was among them
    /// (`value-casts.php` took twice as long).
    #[test]
    fn casts_without_steps_of_arrays() {
        let mut script_program = read_script_source(
            b"<?php $a = 1.5; for ($i = 0; $i < 9; $i++) { $b = (int) $a; $c = (float) $b; $d = (string) $b; }",
            "t.php",
        )
        .expect("valid");
        let bytecode_program = compile_bytecode(&mut script_program);
        let code_block = &bytecode_program.block_items[0];
        let run_steps = create_run_block(
            code_block,
            &bytecode_program.inline_site_items,
            (bytecode_program.frame_items[0].variable_count, None),
            &[],
            0..code_block.instruction_items.len(),
        );
        let cast_kinds: Vec<CastKind> = (0..run_steps.len())
            .filter_map(
                |step_index| match create_number_step(&run_steps, step_index, 0) {
                    NumberStep::CastSlot { cast_kind, .. } => Some(cast_kind),
                    _ => None,
                },
            )
            .collect();
        assert_eq!(
            cast_kinds,
            [
                CastKind::IntegerNumber,
                CastKind::FloatNumber,
                CastKind::TextBytes
            ]
        );
    }
}
