//! The steps that loops of numbers are made of, in a loop of their
//! own: it has so few of them that all it needs stays in the processor's
//! registers, which the interpreter's loop has not enough of for every
//! step there is. The steps are its own too ([`NumberStep`]): half the
//! size of a [`RunInstruction`], with every choice that is known before
//! they run already made.

use super::{
    ArithmeticOperator, ComparedValue, ComparisonOperator, MAX_CHAIN_SLOTS, RandomSource,
    RunInstruction, ScriptValue, SmallStep, StepDirection, add_slot_numbers, add_to_slot,
    compare_joined_text, compare_present_cells, compare_text_values, compute_integers,
    copy_constant_into, create_jump_mask, create_number_value, divide_number, format_integer,
    is_jump_taken, join_number_into, read_whole_value, take_remainder, write_joined_text,
};
use crate::value_rules::NumberValue;
use alloc::boxed::Box;
use core::cell::OnceCell;

/// A step of [`run_number_steps`], at the index of the [`RunInstruction`]
/// it stands for, less [`NumberProgram::first_index`]; the indexes it
/// holds are less that too. A step that joins several does what they do
/// and goes on after them, or, when it can't, leaves the loop with nothing
/// done. 24 bytes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum NumberStep {
    /// Any step that is not one of these: the interpreter's loop runs it.
    LeaveLoop,
    /// A step of strings, constants or several comparisons, run by a
    /// function outside the loop ([`run_aside_step`]).
    RunAside,
    RandomFrom {
        target_slot: u16,
        low_value: i64,
        range_size: u64,
    },
    /// A `rand()` into `random_slot`, then `target = $left + $random`.
    RandomAdd {
        target_slot: u16,
        left_slot: u16,
        random_slot: u16,
        low_value: i64,
        range_size: u64,
    },
    AddSlots {
        target_slot: u16,
        left_slot: u16,
        right_slot: u16,
    },
    SubtractSlots {
        target_slot: u16,
        left_slot: u16,
        right_slot: u16,
    },
    MultiplySlots {
        target_slot: u16,
        left_slot: u16,
        right_slot: u16,
    },
    DivideSlots {
        target_slot: u16,
        left_slot: u16,
        right_slot: u16,
    },
    ModuloSlots {
        target_slot: u16,
        left_slot: u16,
        right_slot: u16,
    },
    /// Any other operator (`**`, `&`, `<<`), of two whole numbers.
    ComputeSlots {
        arithmetic_operator: ArithmeticOperator,
        target_slot: u16,
        left_slot: u16,
        right_slot: u16,
    },
    /// Any other operator, with a number written in the script.
    ComputeNumber {
        arithmetic_operator: ArithmeticOperator,
        target_slot: u16,
        left_slot: u16,
        right_number: i64,
    },
    /// `target = $left + <whole number>`; a `-` adds the opposite number.
    AddNumber {
        target_slot: u16,
        left_slot: u16,
        right_number: i64,
    },
    MultiplyNumber {
        target_slot: u16,
        left_slot: u16,
        right_number: i64,
    },
    /// `target = $left / <whole number>`, or `%`, of any number.
    DivideAny {
        target_slot: u16,
        left_slot: u16,
        is_modulo: bool,
        right_number: i64,
    },
    /// [`RunInstruction::DivideNumber`].
    DivideNumber {
        target_slot: u16,
        left_slot: u16,
        divisor_number: u32,
        divisor_magic: u64,
    },
    /// [`RunInstruction::ModuloNumber`].
    ModuloNumber {
        target_slot: u16,
        left_slot: u16,
        divisor_number: u32,
        divisor_magic: u64,
    },
    /// `target = $first + $second...`: the steps it joins are passed.
    AddChain {
        target_slot: u16,
        slot_count: u8,
        slot_items: [u16; MAX_CHAIN_SLOTS],
    },
    /// `target = $left + <whole number> + <whole number>`.
    AddTwiceTo {
        target_slot: u16,
        left_slot: u16,
        first_number: i64,
        second_number: i64,
    },
    /// A whole number added to each of two slots, then on at `next_index`.
    AddTwice {
        first_slot: u16,
        second_slot: u16,
        first_number: i32,
        second_number: i32,
        next_index: u32,
    },
    /// `$name++`, `$name--`.
    StepSlot {
        variable_slot: u16,
        added_number: i32,
    },
    /// `target = $left <operator> $right`, a comparison.
    CompareInto {
        true_mask: u8,
        target_slot: u16,
        left_slot: u16,
        right_slot: u16,
    },
    /// [`RunInstruction::CompareNumberInto`].
    CompareNumberInto {
        true_mask: u8,
        target_slot: u16,
        left_slot: u16,
        right_number: i64,
    },
    CopyNumber {
        target_slot: u16,
        next_index: u32,
        copied_number: i64,
    },
    CopySlot {
        target_slot: u16,
        source_slot: u16,
        next_index: u32,
    },
    /// [`RunInstruction::CopyConstantTo`]: at once when the variable has
    /// that very string already, as in every turn but the first.
    KeepConstant {
        target_slot: u16,
        constant_index: u32,
        next_index: u32,
    },
    CopyTwoSlots {
        first_target: u16,
        first_source: u16,
        second_target: u16,
        second_source: u16,
    },
    GoTo {
        next_index: u32,
    },
    /// To `below_index` when `$left < <whole number>`, else `other_index`.
    JumpBelowNumber {
        left_slot: u16,
        below_index: u32,
        other_index: u32,
        right_number: i64,
    },
    JumpEqualNumber {
        left_slot: u16,
        equal_index: u32,
        other_index: u32,
        right_number: i64,
    },
    /// To `below_index` when `$left < $right`, else `other_index`.
    JumpBelowSlot {
        left_slot: u16,
        right_slot: u16,
        below_index: u32,
        other_index: u32,
    },
    JumpEqualSlot {
        left_slot: u16,
        right_slot: u16,
        equal_index: u32,
        other_index: u32,
    },
    /// To `equal_index` when `$left % <divisor>` is the number, else to
    /// `other_index`; both are further on, so it needs no look at the
    /// time. The remainder is read by nothing else.
    JumpEqualRemainder {
        right_number: u8,
        left_slot: u16,
        divisor_number: u32,
        divisor_magic: u64,
        equal_index: u32,
        other_index: u32,
    },
    /// A [`NumberStep::CopyNumber`], then a [`NumberStep::JumpEqualSlot`]
    /// of two other slots that goes further on: the start of a loop's
    /// turn (`$column = 0;`, then an `if`).
    CopyThenJumpEqual {
        target_slot: u16,
        left_slot: u16,
        right_slot: u16,
        copied_number: i64,
        equal_index: u32,
        other_index: u32,
    },
    /// `target = $left + <float>`; a `-` adds the opposite float, which
    /// gives the same bits. Its values are a float's bits, or a whole
    /// number, taken as a float.
    AddFloat {
        target_slot: u16,
        left_slot: u16,
        float_bits: u64,
    },
    /// `target = <float> - $left`.
    TakeFromFloat {
        target_slot: u16,
        left_slot: u16,
        float_bits: u64,
    },
    MultiplyFloat {
        target_slot: u16,
        left_slot: u16,
        float_bits: u64,
    },
    /// `target = $left / <float>`, or `<float> / $left`.
    DivideFloat {
        is_turned: bool,
        target_slot: u16,
        left_slot: u16,
        float_bits: u64,
    },
    /// The end of a loop: `$name++`, then to `turn_index` when it is below
    /// the limit, else `end_index`.
    TurnBelowNumber {
        variable_slot: u16,
        turn_index: u32,
        end_index: u32,
        limit_value: i64,
    },
    TurnBelowSlot {
        variable_slot: u16,
        limit_slot: u16,
        turn_index: u32,
        end_index: u32,
    },
    /// `$step++`, then a [`NumberStep::TurnBelowNumber`].
    StepThenTurn {
        step_slot: u16,
        variable_slot: u16,
        turn_index: u32,
        end_index: u32,
        limit_value: i64,
    },
}

const _: () = assert!(size_of::<NumberStep>() == 24);

/// The [`NumberStep`]s of a block, from the first step its loops of whole
/// numbers turn to, up to the last step they have.
#[derive(Debug, Default)]
struct NumberProgram {
    first_index: u32,
    number_steps: Box<[NumberStep]>,
}

/// The [`NumberProgram`] of each block, made when a loop of whole numbers
/// first turns in it: a program with none has no more than this.
#[derive(Debug)]
pub(super) struct NumberProgramList {
    block_count: usize,
    program_items: OnceCell<Box<[OnceCell<NumberProgram>]>>,
}

impl NumberProgramList {
    pub(super) fn create_list(block_count: usize) -> NumberProgramList {
        NumberProgramList {
            block_count,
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
            size_of::<OnceCell<NumberProgram>>() + number_range.len() * size_of::<NumberStep>()
        })
    }

    #[inline(always)]
    fn find_program(&self, block_index: usize, step_items: &[RunInstruction]) -> &NumberProgram {
        if let Some(program_items) = self.program_items.get()
            && let Some(number_program) = program_items.get(block_index).and_then(OnceCell::get)
        {
            return number_program;
        }
        self.add_program(block_index, step_items)
    }

    #[cold]
    #[inline(never)]
    fn add_program(&self, block_index: usize, step_items: &[RunInstruction]) -> &NumberProgram {
        let program_items = self
            .program_items
            .get_or_init(|| (0..self.block_count).map(|_| OnceCell::new()).collect());
        program_items[block_index].get_or_init(|| {
            let number_range = find_number_range(step_items).unwrap_or_default();
            let first_index = number_range.start as u32;
            NumberProgram {
                first_index,
                number_steps: number_range
                    .map(|step_index| create_number_step(step_items, step_index, first_index))
                    .collect(),
            }
        })
    }
}

/// The steps from the first one a marked loop turns to
/// ([`mark_number_loops`]) to the last loop's end; `None` with no such
/// loop.
fn find_number_range(step_items: &[RunInstruction]) -> Option<core::ops::Range<usize>> {
    let mut number_range: Option<core::ops::Range<usize>> = None;
    for (step_index, run_instruction) in step_items.iter().enumerate() {
        if let RunInstruction::IncrementJumpIfBelow {
            target_index,
            compare_index: last_index,
            turns_numbers: true,
            ..
        }
        | RunInstruction::IncrementJumpSlots {
            target_index,
            compare_index: last_index,
            turns_numbers: true,
            ..
        }
        | RunInstruction::StepThenLoop {
            target_index,
            compare_index: last_index,
            turns_numbers: true,
            ..
        }
        | RunInstruction::AddTwiceLoop {
            target_index,
            end_index: last_index,
            turns_numbers: true,
            ..
        } = *run_instruction
        {
            let (range_start, range_end) = number_range.map_or((usize::MAX, 0), |number_range| {
                (number_range.start, number_range.end)
            });
            number_range = Some(
                range_start.min(target_index as usize)
                    ..range_end
                        .max(step_index + 1)
                        .max((last_index as usize + 1).min(step_items.len())),
            );
        }
    }
    number_range
}

/// A slot's number, when it fits a [`NumberStep`].
fn find_slots<const SLOT_COUNT: usize>(slot_items: [u32; SLOT_COUNT]) -> Option<[u16; SLOT_COUNT]> {
    let mut small_slots = [0; SLOT_COUNT];
    for (small_slot, slot_index) in small_slots.iter_mut().zip(slot_items) {
        *small_slot = u16::try_from(slot_index).ok()?;
    }
    Some(small_slots)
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
        None => NumberStep::LeaveLoop,
    }
}

/// Whether [`run_aside_step`] knows a step.
fn is_aside_step(run_instruction: &RunInstruction) -> bool {
    matches!(
        run_instruction,
        RunInstruction::CopyConstant { .. }
            | RunInstruction::CopyConstantTo { .. }
            | RunInstruction::JoinTextSlot { .. }
            | RunInstruction::NotSlot { .. }
            | RunInstruction::JumpCompareText { .. }
            | RunInstruction::JumpJoinedText { .. }
            | RunInstruction::JumpTwice { .. }
            | RunInstruction::JumpLoopEnd {
                is_turning: false,
                ..
            }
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
    Some(match *step_items.get(step_index)? {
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
        } => {
            let [target_slot] = find_slots([target_slot])?;
            NumberStep::RandomFrom {
                target_slot,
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
        RunInstruction::JumpAlways { target_index } => NumberStep::GoTo {
            next_index: find_index(target_index),
        },
        RunInstruction::SkipStep => NumberStep::GoTo { next_index },
        RunInstruction::JumpIfBelow {
            variable_slot,
            limit_value,
            target_index,
        } => NumberStep::JumpBelowNumber {
            left_slot: find_slots([variable_slot])?[0],
            below_index: find_index(target_index),
            other_index: next_index,
            right_number: limit_value,
        },
        RunInstruction::JumpCompareNumber {
            jump_mask,
            variable_slot,
            right_number,
            target_index,
            ..
        } => create_number_jump(
            jump_mask,
            find_slots([variable_slot])?[0],
            right_number,
            [find_index(target_index), next_index],
        )?,
        RunInstruction::JumpCompareSlots {
            jump_mask,
            left_slot,
            right_slot,
            target_index,
            ..
        } => create_value_jump(
            jump_mask,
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
            compare_test.jump_mask,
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
            compare_test.jump_mask,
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
    [target_slot, left_slot]: [u16; 2],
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
    [target_slot, left_slot, right_slot]: [u16; 3],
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
    [target_slot, left_slot]: [u16; 2],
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
/// `jump_mask` has the answer ([`super::create_jump_mask`]), else to the
/// second. One of two comparisons, `<` and `==`, does for all six: the
/// others turn the sides or the indexes round.
fn create_value_jump(
    jump_mask: u8,
    left_slot: u32,
    right_value: ComparedValue,
    [taken_index, other_index]: [u32; 2],
) -> Option<NumberStep> {
    let right_slot = match right_value {
        ComparedValue::SlotValue(right_slot) => right_slot,
        ComparedValue::WholeNumber(right_number) => {
            return create_number_jump(
                jump_mask,
                find_slots([left_slot])?[0],
                i64::from(right_number),
                [taken_index, other_index],
            );
        }
        ComparedValue::ConstantText(_) => return None,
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
    jump_mask: u8,
    left_slot: u16,
    right_number: i64,
    [taken_index, other_index]: [u32; 2],
) -> Option<NumberStep> {
    let create_below = |right_number, below_index, other_index| {
        Some(NumberStep::JumpBelowNumber {
            left_slot,
            below_index,
            other_index,
            right_number,
        })
    };
    let create_equal = |equal_index, other_index| {
        Some(NumberStep::JumpEqualNumber {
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

/// Marks the ends of the loops whose turns start with many steps of
/// [`run_number_steps`]'s kinds: they go there.
pub(super) fn mark_number_loops(
    step_items: &mut [RunInstruction],
    joined_range: &core::ops::Range<usize>,
) {
    for end_index in joined_range.clone() {
        let (RunInstruction::IncrementJumpIfBelow { target_index, .. }
        | RunInstruction::IncrementJumpSlots { target_index, .. }
        | RunInstruction::StepThenLoop { target_index, .. }
        | RunInstruction::AddTwiceLoop { target_index, .. }) = step_items[end_index]
        else {
            continue;
        };
        let is_long = starts_with_numbers(step_items, target_index as usize);
        if let RunInstruction::IncrementJumpIfBelow { turns_numbers, .. }
        | RunInstruction::IncrementJumpSlots { turns_numbers, .. }
        | RunInstruction::StepThenLoop { turns_numbers, .. }
        | RunInstruction::AddTwiceLoop { turns_numbers, .. } = &mut step_items[end_index]
        {
            *turns_numbers = is_long;
        }
    }
}

/// Whether the steps from `start_index` on are all of this loop's kinds,
/// up to a loop's end or [`LEAST_NUMBER_STEPS`].
fn starts_with_numbers(step_items: &[RunInstruction], start_index: usize) -> bool {
    let mut step_index = start_index;
    let (mut number_count, mut aside_count) = (0, 0);
    for _ in 0..2 * LEAST_NUMBER_STEPS {
        if let Some(RunInstruction::AddTwiceLoop { .. }) = step_items.get(step_index) {
            return true;
        }
        let number_step = create_number_step(step_items, step_index, 0);
        if number_count == LEAST_NUMBER_STEPS {
            return true;
        }
        if number_step == NumberStep::RunAside {
            aside_count += 1;
        } else {
            number_count += 1;
        }
        step_index = match number_step {
            NumberStep::LeaveLoop => return false,
            NumberStep::TurnBelowNumber { .. }
            | NumberStep::TurnBelowSlot { .. }
            | NumberStep::StepThenTurn { .. } => return 2 * aside_count < number_count,
            NumberStep::RandomAdd { .. }
            | NumberStep::AddTwiceTo { .. }
            | NumberStep::CopyTwoSlots { .. } => step_index + 2,
            NumberStep::AddChain { slot_count, .. } => step_index + slot_count as usize - 1,
            NumberStep::AddTwice { next_index, .. }
            | NumberStep::CopyNumber { next_index, .. }
            | NumberStep::CopySlot { next_index, .. }
            | NumberStep::KeepConstant { next_index, .. }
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
            _ => step_index + 1,
        };
    }
    false
}

/// Out of the loop: the old value may be a string to free.
#[cold]
#[inline(never)]
fn replace_value(slot_cell: &mut ScriptValue, new_value: ScriptValue) {
    *slot_cell = new_value;
}

/// A number as a float; `None` for any other value.
#[inline(always)]
fn read_as_float(slot_cells: &[ScriptValue], slot_index: u16) -> Option<f64> {
    match slot_cells.get(usize::from(slot_index)) {
        Some(ScriptValue::FloatNumber(slot_float)) => Some(*slot_float),
        Some(ScriptValue::IntegerNumber(slot_number)) => Some(*slot_number as f64),
        _ => None,
    }
}

/// The sum of an [`NumberStep::AddChain`] with a float in it. Out of the
/// loop, which has no room for what it keeps.
#[inline(never)]
fn add_chain_numbers(slot_cells: &[ScriptValue], slot_items: &[u16]) -> Option<NumberValue> {
    let mut wide_slots = [0; MAX_CHAIN_SLOTS];
    for (wide_slot, &slot_index) in wide_slots.iter_mut().zip(slot_items) {
        *wide_slot = u32::from(slot_index);
    }
    add_slot_numbers(slot_cells, wide_slots.get(..slot_items.len())?)
}

/// Out of the loop, so that no step pays for it: `target = $left
/// <operator> $right` with `true` or `false` on a side, which count as 1
/// and 0, with no message; `false`, with nothing done, for what the
/// interpreter's loop has to do.
#[cold]
#[inline(never)]
fn compute_other_values(
    slot_cells: &mut [ScriptValue],
    arithmetic_operator: ArithmeticOperator,
    [target_slot, left_slot, right_slot]: [u16; 3],
) -> bool {
    let (Some(left_number), Some(right_number)) = (
        read_whole_value(&slot_cells[usize::from(left_slot)]),
        read_whole_value(&slot_cells[usize::from(right_slot)]),
    ) else {
        return false;
    };
    let Some(number_value) = compute_integers(arithmetic_operator, left_number, right_number)
    else {
        return false;
    };
    slot_cells[usize::from(target_slot)] = create_number_value(number_value);
    true
}

/// What [`run_aside_step`] needs of the block.
struct AsideSource<'run> {
    step_items: &'run [RunInstruction],
    constant_values: &'run [ScriptValue],
    /// [`NumberProgram::first_index`].
    first_index: usize,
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
    let compare_cells =
        |slot_cells: &[ScriptValue], comparison_operator, left_slot: u32, right_slot: u32| {
            compare_any_cells(
                comparison_operator,
                &slot_cells[left_slot as usize],
                &slot_cells[right_slot as usize],
            )
        };
    let (is_taken, taken_index, other_index) = match *aside_source.step_items.get(own_index)? {
        RunInstruction::CopyConstant {
            target_slot,
            constant_index,
        } => {
            copy_constant_into(slot_cells, constant_values, target_slot, constant_index);
            return Some(step_index + 1);
        }
        RunInstruction::CopyConstantTo {
            target_slot,
            constant_index,
            next_index,
        } => {
            copy_constant_into(slot_cells, constant_values, target_slot, constant_index);
            return (next_index as usize).checked_sub(aside_source.first_index);
        }
        RunInstruction::JoinTextSlot {
            target_slot,
            constant_index,
            right_slot,
        } => {
            let ScriptValue::IntegerNumber(right_number) = slot_cells[right_slot as usize] else {
                return None;
            };
            if !join_number_into(
                slot_cells,
                constant_values,
                (target_slot, constant_index),
                right_number,
            ) {
                let ScriptValue::TextString(left_text) = &constant_values[constant_index as usize]
                else {
                    return None;
                };
                let left_bytes = left_text.find_bytes();
                let mut integer_buffer = [0; 20];
                let right_bytes = format_integer(right_number, &mut integer_buffer);
                if !write_joined_text(
                    &mut slot_cells[target_slot as usize],
                    &[left_bytes, right_bytes],
                    left_bytes.len() + right_bytes.len(),
                ) {
                    return None;
                }
            }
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
            slot_cells[target_slot as usize] = ScriptValue::BooleanValue(is_false);
            return Some(step_index + 1);
        }
        RunInstruction::CompareSlotsInto {
            comparison_operator,
            target_slot,
            left_slot,
            right_slot,
            ..
        } => {
            let is_true = compare_cells(slot_cells, comparison_operator, left_slot, right_slot)?;
            slot_cells[target_slot as usize] = ScriptValue::BooleanValue(is_true);
            return Some(step_index + 1);
        }
        RunInstruction::JumpCompareText {
            comparison_operator,
            jump_when,
            left_slot,
            constant_index,
            target_index,
        } => {
            let is_true = compare_any_cells(
                comparison_operator,
                &slot_cells[left_slot as usize],
                &constant_values[constant_index as usize],
            )?;
            (is_true == jump_when, target_index as usize, own_index + 1)
        }
        RunInstruction::JumpCompareSlots {
            comparison_operator,
            jump_when,
            left_slot,
            right_slot,
            target_index,
            ..
        } => {
            let is_true = compare_cells(slot_cells, comparison_operator, left_slot, right_slot)?;
            (is_true == jump_when, target_index as usize, own_index + 1)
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
        _ => return None,
    };
    let found_index = if is_taken { taken_index } else { other_index };
    // Going back is for the loops' ends, which look at the time.
    (found_index > own_index).then(|| found_index - aside_source.first_index)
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
        _ => compare_present_cells(comparison_operator, left_cell, right_cell),
    }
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
        NumberValue::FloatNumber(left_number as f64 / right_number as f64)
    })
}

/// Runs the loop's steps from the one at `start_index` on, up to one that
/// isn't of its kinds, or whose values aren't: gives that one and those
/// after it, with nothing of it done. So it does before a jump too when a
/// script may have passed its time limit, which the interpreter's loop
/// looks at: where the script stops is that loop's to find.
#[inline(always)]
pub(super) fn run_number_steps<'run>(
    slot_cells: &mut [ScriptValue],
    random_source: &mut RandomSource,
    (program_list, block_index): (&NumberProgramList, usize),
    (step_items, constant_values): (&'run [RunInstruction], &[ScriptValue]),
    start_index: u32,
) -> &'run [RunInstruction] {
    let number_program = program_list.find_program(block_index, step_items);
    let left_index = turn_number_steps(
        slot_cells,
        &number_program.number_steps,
        start_index.wrapping_sub(number_program.first_index) as usize,
        random_source,
        &AsideSource {
            step_items,
            constant_values,
            first_index: number_program.first_index as usize,
        },
    );
    // An index before the first step wrapped: it wraps back.
    let left_index = (left_index as u32).wrapping_add(number_program.first_index);
    step_items.get(left_index as usize..).unwrap_or_default()
}

/// The loop of [`run_number_steps`]: the index of the step it leaves at.
/// On its own, so that it has nothing to keep but what every step needs:
/// with the rest beside them, those waited on the stack.
#[inline(never)]
fn turn_number_steps(
    slot_cells: &mut [ScriptValue],
    number_steps: &[NumberStep],
    mut step_index: usize,
    random_source: &mut RandomSource,
    aside_source: &AsideSource<'_>,
) -> usize {
    let mut step_source = random_source.clone();
    'step_loop: while let Some(number_step) = number_steps.get(step_index) {
        /// A slot's whole number, or out of the loop.
        macro_rules! read_whole {
            ($slot_index:expr) => {{
                let Some(&ScriptValue::IntegerNumber(slot_number)) =
                    slot_cells.get(usize::from($slot_index))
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
                match slot_cells.get_mut(usize::from($slot_index)) {
                    Some(ScriptValue::IntegerNumber(slot_number)) => *slot_number = new_number,
                    Some(slot_cell) => {
                        replace_value(slot_cell, ScriptValue::IntegerNumber(new_number));
                    }
                    None => break 'step_loop,
                }
            }};
        }
        macro_rules! write_truth {
            ($slot_index:expr, $is_true:expr) => {{
                let is_true = $is_true;
                match slot_cells.get_mut(usize::from($slot_index)) {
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
                match slot_cells.get_mut(usize::from($slot_index)) {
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
                let slot_items: [u16; 3] = $slots;
                if let Some(&ScriptValue::IntegerNumber(left_number)) =
                    slot_cells.get(usize::from(slot_items[1]))
                    && let Some(&ScriptValue::IntegerNumber(right_number)) =
                        slot_cells.get(usize::from(slot_items[2]))
                {
                    write_whole!(
                        slot_items[0],
                        unwrap_number!($compute(left_number, right_number))
                    );
                } else if let Some(left_float) = read_as_float(slot_cells, slot_items[1])
                    && let Some(right_float) = read_as_float(slot_cells, slot_items[2])
                {
                    write_float!(slot_items[0], left_float $sign right_float);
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
                    step_index = $first_index as usize;
                    continue 'step_loop;
                }
                core::hint::cold_path();
                step_index = $second_index as usize;
                continue 'step_loop;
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
        /// The step as a function outside the loop runs it, or out of the
        /// loop.
        macro_rules! run_aside {
            () => {{
                step_index = unwrap_number!(run_aside_step(slot_cells, aside_source, step_index));
                continue 'step_loop;
            }};
        }
        match *number_step {
            NumberStep::LeaveLoop => break,
            NumberStep::RunAside => run_aside!(),
            NumberStep::RandomFrom {
                target_slot,
                low_value,
                range_size,
            } => {
                let picked_number = step_source.pick_from(low_value, range_size);
                write_whole!(target_slot, picked_number);
            }
            NumberStep::RandomAdd {
                target_slot,
                left_slot,
                random_slot,
                low_value,
                range_size,
            } => {
                let picked_number = step_source.pick_from(low_value, range_size);
                write_whole!(random_slot, picked_number);
                // The number is picked once: another value goes on at the
                // addition.
                step_index += 1;
                if let Some(&ScriptValue::FloatNumber(left_float)) =
                    slot_cells.get(usize::from(left_slot))
                {
                    write_float!(target_slot, left_float + picked_number as f64);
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
                if let Some(&ScriptValue::IntegerNumber(left_number)) =
                    slot_cells.get(usize::from(left_slot))
                    && let Some(&ScriptValue::IntegerNumber(right_number)) =
                        slot_cells.get(usize::from(right_slot))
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
                    unwrap_number!(compute_integers(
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
                    unwrap_number!(compute_integers(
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
                if let Some(&ScriptValue::IntegerNumber(left_number)) =
                    slot_cells.get(usize::from(left_slot))
                    && let Some(sum_number) = left_number.checked_add(right_number)
                {
                    write_whole!(target_slot, sum_number);
                } else {
                    // A float, or a sum past 64 bits, which is one.
                    let left_float = unwrap_number!(read_as_float(slot_cells, left_slot));
                    write_float!(target_slot, left_float + right_number as f64);
                }
            }
            NumberStep::MultiplyNumber {
                target_slot,
                left_slot,
                right_number,
            } => {
                if let Some(&ScriptValue::IntegerNumber(left_number)) =
                    slot_cells.get(usize::from(left_slot))
                    && let Some(product_number) = left_number.checked_mul(right_number)
                {
                    write_whole!(target_slot, product_number);
                } else {
                    let left_float = unwrap_number!(read_as_float(slot_cells, left_slot));
                    write_float!(target_slot, left_float * right_number as f64);
                }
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
                if let Some(&ScriptValue::FloatNumber(left_float)) =
                    slot_cells.get(usize::from(left_slot))
                {
                    write_float!(target_slot, left_float / f64::from(divisor_number));
                    step_index += 1;
                    continue;
                }
                let left_number = read_whole!(left_slot);
                write_number!(
                    target_slot,
                    unwrap_number!(divide_number(left_number, divisor_number, divisor_magic))
                );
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
                    whole_sum = match slot_cells.get(usize::from(added_slot)) {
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
                step_index += usize::from(slot_count) - 1;
                continue;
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
                step_index += 2;
                continue;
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
                step_index += 1;
                if !add_to_slot(slot_cells, u32::from(second_slot), second_number) {
                    break;
                }
                step_index = next_index as usize;
                continue;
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
                    slot_cells.get(usize::from(left_slot))
                    && let Some(&ScriptValue::IntegerNumber(right_number)) =
                        slot_cells.get(usize::from(right_slot))
                {
                    is_jump_taken(true_mask, left_number, right_number)
                } else {
                    run_aside!()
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
                step_index = next_index as usize;
                continue;
            }
            NumberStep::CopySlot {
                target_slot,
                source_slot,
                next_index,
            } => {
                match slot_cells.get(usize::from(source_slot)) {
                    Some(&ScriptValue::IntegerNumber(copied_number)) => {
                        write_whole!(target_slot, copied_number);
                    }
                    Some(&ScriptValue::FloatNumber(copied_float)) => {
                        write_float!(target_slot, copied_float);
                    }
                    _ => break,
                }
                step_index = next_index as usize;
                continue;
            }
            NumberStep::KeepConstant {
                target_slot,
                constant_index,
                next_index,
            } => {
                if let Some(ScriptValue::TextString(held_text)) =
                    slot_cells.get(usize::from(target_slot))
                    && let Some(ScriptValue::TextString(copied_text)) =
                        aside_source.constant_values.get(constant_index as usize)
                    && held_text.is_same_block(copied_text)
                {
                    step_index = next_index as usize;
                    continue;
                }
                run_aside!()
            }
            NumberStep::CopyTwoSlots {
                first_target,
                first_source,
                second_target,
                second_source,
            } => {
                let first_number = read_whole!(first_source);
                write_whole!(first_target, first_number);
                // The second step, as it is, for another value.
                step_index += 1;
                let second_number = read_whole!(second_source);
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
                step_index = next_index as usize;
                continue;
            }
            NumberStep::JumpBelowNumber {
                left_slot,
                below_index,
                other_index,
                right_number,
            } => {
                check_time!();
                let left_number = read_whole!(left_slot);
                go_to_either!(left_number < right_number, below_index, other_index)
            }
            NumberStep::JumpEqualNumber {
                left_slot,
                equal_index,
                other_index,
                right_number,
            } => {
                check_time!();
                let left_number = read_whole!(left_slot);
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
                    slot_cells.get(usize::from(left_slot))
                    && let Some(&ScriptValue::IntegerNumber(right_number)) =
                        slot_cells.get(usize::from(right_slot))
                {
                    left_number < right_number
                } else {
                    run_aside!()
                };
                go_to_either!(is_below, below_index, other_index)
            }
            NumberStep::JumpEqualSlot {
                left_slot,
                right_slot,
                equal_index,
                other_index,
            } => {
                check_time!();
                let is_equal = if let Some(&ScriptValue::IntegerNumber(left_number)) =
                    slot_cells.get(usize::from(left_slot))
                    && let Some(&ScriptValue::IntegerNumber(right_number)) =
                        slot_cells.get(usize::from(right_slot))
                {
                    left_number == right_number
                } else {
                    run_aside!()
                };
                go_to_either!(is_equal, equal_index, other_index)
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
                    slot_cells.get_mut(usize::from(variable_slot))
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
                    slot_cells.get_mut(usize::from(variable_slot))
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
                let step_number = unwrap_number!(read_whole!(step_slot).checked_add(1));
                let new_number = unwrap_number!(read_whole!(variable_slot).checked_add(1));
                write_whole!(step_slot, step_number);
                write_whole!(variable_slot, new_number);
                go_to_either!(new_number < limit_value, turn_index, end_index)
            }
        }
        step_index += 1;
    }
    *random_source = step_source;
    step_index
}
