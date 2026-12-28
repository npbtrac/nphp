//! The slots of the steps of the loop of numbers (`number_steps.rs`), and
//! the function's variables as that loop reads them.

use super::ScriptValue;

/// The slot a step reads or writes, in 2 bytes: the number of the slot
/// twice, so that the processor finds a value of 16 bytes in one
/// addressing (`base + 8 * number`), with no shift and no addition before
/// it. A loop of numbers has a step for every two or three of them, and
/// what it runs in a turn has to fit the processor's cache of decoded
/// instructions, which is 1,024 pieces of 6 on AMD's Zen 5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct StepSlot(u16);

impl StepSlot {
    /// No slot of a function's.
    pub(super) const NO_SLOT: StepSlot = StepSlot(u16::MAX - 1);

    /// `None` for a slot this has no room for: the interpreter's own loop
    /// runs the steps of a function with that many.
    #[inline(always)]
    pub(super) fn create_slot(slot_index: u32) -> Option<StepSlot> {
        if slot_index < u32::from(Self::NO_SLOT.0 / 2) {
            Some(StepSlot((slot_index * 2) as u16))
        } else {
            None
        }
    }

    /// The slot after it: an array gone through has its place there.
    #[inline(always)]
    pub(super) fn find_next(self) -> StepSlot {
        StepSlot(self.0 + 2)
    }
}

impl From<StepSlot> for usize {
    #[inline(always)]
    fn from(step_slot: StepSlot) -> usize {
        usize::from(step_slot.0 / 2)
    }
}

impl From<StepSlot> for u32 {
    #[inline(always)]
    fn from(step_slot: StepSlot) -> u32 {
        u32::from(step_slot.0 / 2)
    }
}

/// The variables and temporary values of the function that runs, for the
/// loop of numbers alone: [`LoopSlots::get`] and [`LoopSlots::get_mut`]
/// don't ask whether a slot is one of the function's, which took one
/// instruction in fifteen. A step has its slots from the bytecode compiler,
/// which gives a function's frame room for each slot it hands out, as
/// compiled programs rely on too; builds with debug assertions check it.
/// Everything else reads and writes them as the slice they are.
#[repr(transparent)]
pub(super) struct LoopSlots([ScriptValue]);

/// A [`StepSlot`] counts in pieces of 8 bytes.
const _: () = assert!(size_of::<ScriptValue>() == 16);

impl LoopSlots {
    #[inline(always)]
    pub(super) fn create_slots(slot_cells: &mut [ScriptValue]) -> &mut LoopSlots {
        // Safety: it is that slice and nothing else (`repr(transparent)`).
        unsafe { &mut *(core::ptr::from_mut(slot_cells) as *mut LoopSlots) }
    }

    /// Always `Some`: an `Option` as the slice's own `get` gives, whose
    /// other uses stay as they are.
    #[inline(always)]
    pub(super) fn get(&self, step_slot: StepSlot) -> Option<&ScriptValue> {
        debug_assert!(
            usize::from(step_slot) < self.0.len(),
            "a slot of the function's"
        );
        let first_word = self.0.as_ptr().cast::<u64>();
        // Safety: a step's slot, which its function's frame has.
        Some(unsafe {
            &*first_word
                .add(usize::from(step_slot.0))
                .cast::<ScriptValue>()
        })
    }

    /// [`LoopSlots::get`] of a slot by its number, as an operand of the
    /// interpreter's own steps has it.
    #[inline(always)]
    pub(super) fn get_operand(&self, slot_index: u32) -> Option<&ScriptValue> {
        debug_assert!(
            (slot_index as usize) < self.0.len(),
            "a slot of the function's"
        );
        // Safety: as in [`LoopSlots::get`].
        Some(unsafe { self.0.get_unchecked(slot_index as usize) })
    }

    /// As [`LoopSlots::get`].
    #[inline(always)]
    pub(super) fn get_mut(&mut self, step_slot: StepSlot) -> Option<&mut ScriptValue> {
        debug_assert!(
            usize::from(step_slot) < self.0.len(),
            "a slot of the function's"
        );
        let first_word = self.0.as_mut_ptr().cast::<u64>();
        // Safety: as in [`LoopSlots::get`].
        Some(unsafe {
            &mut *first_word
                .add(usize::from(step_slot.0))
                .cast::<ScriptValue>()
        })
    }
}

impl core::ops::Deref for LoopSlots {
    type Target = [ScriptValue];

    #[inline(always)]
    fn deref(&self) -> &[ScriptValue] {
        &self.0
    }
}

impl core::ops::DerefMut for LoopSlots {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut [ScriptValue] {
        &mut self.0
    }
}
