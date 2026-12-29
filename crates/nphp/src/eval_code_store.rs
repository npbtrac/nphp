//! The code `eval` ran, kept ready to run again until the script ends:
//! PHP reads the code of each `eval` again, so a loop that gives the same
//! text to `eval` many times reads it only once here. The code is kept by
//! its text, its place (file and line) and the variables of the scope
//! that runs it, so the same text elsewhere is read again. Nothing it does
//! when it runs is kept: its functions are declared, and its messages
//! given, each time it runs.
//!
//! Texts put together at one place often differ only in a whole number
//! (`return 12;`, `return 34;`). Such texts share one program, their
//! shape, and each keeps only its numbers, which are written into the
//! program before it runs.

use crate::scope_names::ScopeNames;
use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

/// How many bytes the kept code holds in all, at most, with its texts.
const MAX_KEPT_BYTES: usize = 512 * 1024;
/// The longest text kept: longer code is read each time.
const MAX_PIECE_BYTES: usize = 4096;
/// How many places with `eval` keep code; code from more is read each time.
const MAX_KEPT_PLACES: usize = 64;
/// How many of a place's shapes, the last kept, new code is compared with.
const MAX_COMPARED_SHAPES: usize = 4;
/// Where there is no room, one in so many newcomers takes a place: a loop
/// over more texts than fit still finds most of them, and texts no longer
/// given go in the end.
const PASSED_PER_KEPT: u32 = 16;
/// What a text takes besides its bytes, its numbers and its shape: the
/// table's room for it.
const PIECE_ROOM_BYTES: usize = 80;
// A piece's shape and its index in the table are numbers of 16 bits.
const _: () = assert!(MAX_KEPT_BYTES / PIECE_ROOM_BYTES < u16::MAX as usize);
const _: () = assert!(MAX_PIECE_BYTES <= u16::MAX as usize);

/// Code this store can keep.
pub(crate) trait KeptCode {
    /// Whether it is `other_code` but for the whole numbers in its steps.
    fn is_same_shape(&self, other_code: &Self) -> bool;
    /// The whole numbers in its steps, in order.
    fn list_step_numbers(&self) -> Box<[i64]>;
    /// Writes them into its steps: those of code of the same shape.
    fn put_step_numbers(&mut self, step_numbers: StepNumbers<'_>);
    /// Frees the room it has for more, and shares what it can with
    /// `last_code`, read at the same place; gives how many bytes it holds.
    fn shrink_to_keep(&mut self, last_code: Option<&Self>) -> usize;
}

/// Where an `eval` runs: what makes its code the same, besides its text.
#[derive(Clone, Copy)]
pub(crate) struct EvalSpot<'spot> {
    pub(crate) file_name: &'spot str,
    pub(crate) file_path: &'spot str,
    pub(crate) line_number: u32,
    /// A number only this file and line have; 0 for none known.
    pub(crate) site_number: usize,
    /// The variables of the scope that runs it, by slot.
    pub(crate) scope_names: &'spot Rc<ScopeNames>,
    /// Whether its steps look for a reference in the scope's variables.
    pub(crate) is_linked: bool,
}

struct KeptPlace<CodeKind> {
    file_name: String,
    file_path: String,
    line_number: u32,
    is_linked: bool,
    scope_names: Rc<ScopeNames>,
    /// The code of each text.
    piece_table: PieceTable,
    /// The index of the text found last, which a loop often gives again.
    last_piece: usize,
    /// The programs of the texts, by [`KeptPiece::shape_index`]; `None`
    /// for one no text has any more.
    shape_items: Vec<Option<KeptShape<CodeKind>>>,
}

/// A text and its code: its place's shape with these numbers in it.
/// A loop over a thousand texts keeps a thousand of them, so all of it is
/// in 24 bytes and one block of memory.
struct KeptPiece {
    /// The text, then its numbers as [`StepNumbers`] reads them.
    piece_bytes: Box<[u8]>,
    text_key: u32,
    code_length: u16,
    shape_index: u16,
}

const _: () = assert!(size_of::<KeptPiece>() == 24);

impl KeptPiece {
    fn create_piece(code_bytes: &[u8], step_numbers: &[i64], shape_index: u16) -> KeptPiece {
        let number_length: usize = step_numbers
            .iter()
            .map(|&step_number| (70 - (fold_sign(step_number) | 1).leading_zeros() as usize) / 7)
            .sum();
        let mut piece_bytes = Vec::with_capacity(code_bytes.len() + number_length);
        piece_bytes.extend_from_slice(code_bytes);
        for &step_number in step_numbers {
            let mut number_rest = fold_sign(step_number);
            while number_rest >= 0x80 {
                piece_bytes.push(number_rest as u8 | 0x80);
                number_rest >>= 7;
            }
            piece_bytes.push(number_rest as u8);
        }
        KeptPiece {
            piece_bytes: piece_bytes.into_boxed_slice(),
            text_key: find_whole_key(code_bytes),
            code_length: code_bytes.len() as u16,
            shape_index,
        }
    }

    fn view_code(&self) -> &[u8] {
        &self.piece_bytes[..usize::from(self.code_length)]
    }

    fn view_numbers(&self) -> StepNumbers<'_> {
        StepNumbers {
            number_bytes: self.piece_bytes[usize::from(self.code_length)..].iter(),
        }
    }

    /// What a piece takes, about.
    fn count_bytes(&self) -> usize {
        self.piece_bytes.len().next_multiple_of(16) + PIECE_ROOM_BYTES
    }
}

/// A number near 0, below it or above, as a small one: 0, -1, 1, -2, ...
/// are 0, 1, 2, 3, ...
fn fold_sign(step_number: i64) -> u64 {
    (step_number << 1 ^ step_number >> 63) as u64
}

/// The numbers of a text: each in groups of 7 bits, the lowest first, a
/// byte each, with the byte's highest bit set when another follows.
pub(crate) struct StepNumbers<'piece> {
    number_bytes: core::slice::Iter<'piece, u8>,
}

impl Iterator for StepNumbers<'_> {
    type Item = i64;

    fn next(&mut self) -> Option<i64> {
        let mut next_byte = *self.number_bytes.next()?;
        let mut folded_number = u64::from(next_byte & 0x7F);
        let mut bit_place = 7;
        while next_byte >= 0x80 {
            next_byte = *self.number_bytes.next()?;
            folded_number |= u64::from(next_byte & 0x7F) << bit_place;
            bit_place += 7;
        }
        Some((folded_number >> 1) as i64 ^ -((folded_number & 1) as i64))
    }
}

/// The pieces of a place, found by their texts: a list of them, and a
/// table of where each is in it, by its text's key. (A compiled program
/// has no hash map, and its ordered map takes many steps to find one of a
/// thousand texts that start the same.)
#[derive(Default)]
struct PieceTable {
    piece_items: Vec<KeptPiece>,
    /// Each piece's index plus 1, at its key or in the next free places
    /// after it; 0 in a free place. A power of two long, and at least
    /// half of it free.
    index_items: Vec<u16>,
}

impl PieceTable {
    #[cfg_attr(not(nphp_runtime), inline(always))]
    fn find_piece(&self, code_bytes: &[u8]) -> Option<usize> {
        if self.index_items.is_empty() {
            return None;
        }
        let text_key = find_whole_key(code_bytes);
        let place_mask = self.index_items.len() - 1;
        let mut table_place = text_key as usize & place_mask;
        loop {
            let piece_number = self.index_items[table_place];
            // 0, a free place, is no piece's number: the text isn't here.
            let piece_index = (piece_number as usize).wrapping_sub(1);
            let kept_piece = self.piece_items.get(piece_index)?;
            if kept_piece.text_key == text_key && has_same_bytes(kept_piece.view_code(), code_bytes)
            {
                return Some(piece_index);
            }
            table_place = (table_place + 1) & place_mask;
        }
    }

    /// Adds the piece of a text that isn't here.
    fn add_piece(&mut self, kept_piece: KeptPiece) {
        let text_key = kept_piece.text_key;
        self.piece_items.push(kept_piece);
        if self.piece_items.len() * 2 > self.index_items.len() {
            self.index_items = Vec::new();
            self.index_items
                .resize((self.piece_items.len() * 2).next_power_of_two().max(8), 0);
            for piece_index in 0..self.piece_items.len() {
                self.note_index(self.piece_items[piece_index].text_key, piece_index);
            }
        } else {
            self.note_index(text_key, self.piece_items.len() - 1);
        }
    }

    /// Writes a piece's index in the first free place from its key's on.
    fn note_index(&mut self, text_key: u32, piece_index: usize) {
        let place_mask = self.index_items.len() - 1;
        let mut table_place = text_key as usize & place_mask;
        while self.index_items[table_place] != 0 {
            table_place = (table_place + 1) & place_mask;
        }
        self.index_items[table_place] = piece_index as u16 + 1;
    }

    /// Takes the piece at `piece_index` out; the last piece gets its index.
    fn take_piece(&mut self, piece_index: usize) -> KeptPiece {
        let place_mask = self.index_items.len() - 1;
        let last_index = self.piece_items.len() - 1;
        let last_place = self.find_place_of(last_index);
        let mut free_place = self.find_place_of(piece_index);
        self.index_items[last_place] = piece_index as u16 + 1;
        // Those after it move up, so that no search ends at its place too
        // soon.
        let mut next_place = free_place;
        loop {
            self.index_items[free_place] = 0;
            loop {
                next_place = (next_place + 1) & place_mask;
                let piece_number = self.index_items[next_place];
                if piece_number == 0 {
                    return self.piece_items.swap_remove(piece_index);
                }
                // The last piece has its new index already.
                let read_index = match piece_number as usize - 1 {
                    next_index if next_index == piece_index => last_index,
                    next_index => next_index,
                };
                let key_place = self.piece_items[read_index].text_key as usize & place_mask;
                let key_distance = next_place.wrapping_sub(key_place) & place_mask;
                let free_distance = next_place.wrapping_sub(free_place) & place_mask;
                if key_distance >= free_distance {
                    self.index_items[free_place] = piece_number;
                    free_place = next_place;
                    break;
                }
            }
        }
    }

    /// Where the index of the piece at `piece_index` is in the table.
    fn find_place_of(&self, piece_index: usize) -> usize {
        let place_mask = self.index_items.len() - 1;
        let mut table_place = self.piece_items[piece_index].text_key as usize & place_mask;
        while self.index_items[table_place] != piece_index as u16 + 1 {
            table_place = (table_place + 1) & place_mask;
        }
        table_place
    }
}

/// The last 8 bytes of a text of that many or more, some of which may be
/// in its last whole word too; a shorter text's bytes, with zeros before
/// them. So that no loop runs as often as the length says, which the
/// processor can't guess from one text to the next.
#[inline(always)]
fn read_last_bytes(text_bytes: &[u8]) -> u64 {
    match text_bytes.last_chunk::<8>() {
        Some(last_word) => u64::from_le_bytes(*last_word),
        None => text_bytes.iter().fold(0, |last_number, &last_byte| {
            last_number << 8 | u64::from(last_byte)
        }),
    }
}

/// A key of all the bytes of a text: texts put together at one place
/// often start and end the same.
#[inline(always)]
fn find_whole_key(code_bytes: &[u8]) -> u32 {
    let add_number = |text_key: u64, next_number: u64| {
        (text_key.rotate_left(23) ^ next_number).wrapping_mul(0x9E37_79B9_7F4A_7C15)
    };
    let text_key = code_bytes
        .as_chunks::<8>()
        .0
        .iter()
        .fold(code_bytes.len() as u64, |text_key, word_bytes| {
            add_number(text_key, u64::from_le_bytes(*word_bytes))
        });
    (add_number(text_key, read_last_bytes(code_bytes)) >> 32) as u32
}

/// Whether two texts are the same, 8 bytes at a time and with no call:
/// each `eval` compares its code and its place's names with those kept.
#[inline(always)]
fn has_same_bytes(left_bytes: &[u8], right_bytes: &[u8]) -> bool {
    left_bytes.len() == right_bytes.len()
        && read_last_bytes(left_bytes) == read_last_bytes(right_bytes)
        && core::iter::zip(
            left_bytes.as_chunks::<8>().0,
            right_bytes.as_chunks::<8>().0,
        )
        .all(|(left_word, right_word)| {
            u64::from_le_bytes(*left_word) == u64::from_le_bytes(*right_word)
        })
}

struct KeptShape<CodeKind> {
    /// The program, with the numbers of the text that ran last.
    shape_code: Rc<CodeKind>,
    /// How many texts have it.
    piece_count: usize,
    byte_count: usize,
    /// Where the text is whose numbers `shape_code` has now; 0 for one not
    /// known.
    number_address: usize,
}

pub(crate) struct EvalCodeStore<CodeKind> {
    place_items: Vec<KeptPlace<CodeKind>>,
    piece_count: usize,
    byte_count: usize,
    passed_count: u32,
    /// The place found last, and its [`EvalSpot::site_number`]: a loop
    /// runs the same `eval` again.
    last_place: usize,
    last_site: usize,
}

impl<CodeKind> Default for EvalCodeStore<CodeKind> {
    fn default() -> EvalCodeStore<CodeKind> {
        EvalCodeStore {
            place_items: Vec::new(),
            piece_count: 0,
            byte_count: 0,
            passed_count: 0,
            last_place: 0,
            last_site: 0,
        }
    }
}

impl<CodeKind: KeptCode> EvalCodeStore<CodeKind> {
    /// The code kept for `code_bytes` at `eval_spot`, to run now. `None`
    /// too when its program runs already with other numbers (an `eval`
    /// inside itself): the text is read again then.
    #[cfg_attr(not(nphp_runtime), inline(always))]
    pub(crate) fn find_code(
        &mut self,
        code_bytes: &[u8],
        eval_spot: EvalSpot<'_>,
    ) -> Option<Rc<CodeKind>> {
        let place_index = self.find_place(eval_spot)?;
        let kept_place = &mut self.place_items[place_index];
        let piece_items = &kept_place.piece_table.piece_items;
        let kept_piece = match piece_items.get(kept_place.last_piece) {
            Some(last_piece) if has_same_bytes(last_piece.view_code(), code_bytes) => last_piece,
            _ => {
                let piece_index = kept_place.piece_table.find_piece(code_bytes)?;
                kept_place.last_piece = piece_index;
                &piece_items[piece_index]
            }
        };
        let kept_shape = kept_place.shape_items[kept_piece.shape_index as usize].as_mut()?;
        let shape_code = &mut kept_shape.shape_code;
        let piece_address = kept_piece.piece_bytes.as_ptr().addr();
        // The same text again has its numbers there.
        if kept_piece.piece_bytes.len() > code_bytes.len()
            && kept_shape.number_address != piece_address
        {
            if let Some(idle_code) = Rc::get_mut(shape_code) {
                idle_code.put_step_numbers(kept_piece.view_numbers());
                kept_shape.number_address = piece_address;
            } else if !kept_piece.view_numbers().eq(shape_code.list_step_numbers()) {
                return None;
            }
        }
        Some(Rc::clone(shape_code))
    }

    /// Whether code read from a text of `code_length` bytes, not found
    /// here, should be kept: where there is no room, only one newcomer in
    /// [`PASSED_PER_KEPT`] is, so the others aren't made ready for it.
    pub(crate) fn has_room(&mut self, code_length: usize) -> bool {
        if code_length > MAX_PIECE_BYTES {
            return false;
        }
        if self.byte_count + code_length + PIECE_ROOM_BYTES * 8 <= MAX_KEPT_BYTES {
            return true;
        }
        self.passed_count = (self.passed_count + 1) % PASSED_PER_KEPT;
        self.passed_count == 0
    }

    /// Keeps `read_code`, read from `code_bytes` at `eval_spot`, when
    /// there is room for it, and gives it back to run.
    pub(crate) fn keep_code(
        &mut self,
        code_bytes: &[u8],
        eval_spot: EvalSpot<'_>,
        mut read_code: CodeKind,
    ) -> Rc<CodeKind> {
        let place_index = match self.find_place(eval_spot) {
            Some(place_index) => place_index,
            None if self.place_items.len() < MAX_KEPT_PLACES => {
                self.place_items.push(KeptPlace {
                    file_name: eval_spot.file_name.into(),
                    file_path: eval_spot.file_path.into(),
                    line_number: eval_spot.line_number,
                    is_linked: eval_spot.is_linked,
                    scope_names: Rc::clone(eval_spot.scope_names),
                    piece_table: PieceTable::default(),
                    last_piece: 0,
                    shape_items: Vec::new(),
                });
                self.place_items.len() - 1
            }
            None => return Rc::new(read_code),
        };
        let kept_place = &mut self.place_items[place_index];
        // It is there when its program runs with other numbers.
        if code_bytes.len() > MAX_PIECE_BYTES
            || kept_place.piece_table.find_piece(code_bytes).is_some()
        {
            return Rc::new(read_code);
        }
        let mut last_shapes = kept_place
            .shape_items
            .iter_mut()
            .enumerate()
            .rev()
            .filter_map(|(shape_index, kept_shape)| Some((shape_index, kept_shape.as_mut()?)))
            .take(MAX_COMPARED_SHAPES);
        let step_numbers = read_code.list_step_numbers();
        let same_shape = last_shapes
            .find(|(_, kept_shape)| read_code.is_same_shape(&kept_shape.shape_code))
            .map(|(shape_index, kept_shape)| {
                kept_shape.piece_count += 1;
                shape_index
            });
        let (shape_index, shape_bytes, read_code) = match same_shape {
            Some(shape_index) => (shape_index, 0, Rc::new(read_code)),
            None => {
                let last_shape = kept_place.shape_items.iter().rev().flatten().next();
                let shape_bytes =
                    read_code.shrink_to_keep(last_shape.map(|kept_shape| &*kept_shape.shape_code));
                if shape_bytes > MAX_KEPT_BYTES / 64 {
                    return Rc::new(read_code);
                }
                let read_code = Rc::new(read_code);
                let kept_shape = Some(KeptShape {
                    shape_code: Rc::clone(&read_code),
                    piece_count: 1,
                    byte_count: shape_bytes,
                    number_address: 0,
                });
                let shape_items = &mut kept_place.shape_items;
                let shape_index = match shape_items.iter().position(Option::is_none) {
                    Some(free_index) => {
                        shape_items[free_index] = kept_shape;
                        free_index
                    }
                    None => {
                        shape_items.push(kept_shape);
                        shape_items.len() - 1
                    }
                };
                (shape_index, shape_bytes, read_code)
            }
        };
        let kept_piece = KeptPiece::create_piece(code_bytes, &step_numbers, shape_index as u16);
        let added_bytes = shape_bytes + kept_piece.count_bytes();
        while self.piece_count > 0 && self.byte_count + added_bytes > MAX_KEPT_BYTES {
            self.drop_some_text(code_bytes.len());
        }
        self.piece_count += 1;
        self.byte_count += added_bytes;
        self.place_items[place_index]
            .piece_table
            .add_piece(kept_piece);
        read_code
    }

    #[inline(always)]
    fn find_place(&mut self, eval_spot: EvalSpot<'_>) -> Option<usize> {
        if eval_spot.site_number != 0
            && eval_spot.site_number == self.last_site
            && let Some(last_place) = self.place_items.get(self.last_place)
            && last_place.is_linked == eval_spot.is_linked
            && Rc::ptr_eq(&last_place.scope_names, eval_spot.scope_names)
        {
            return Some(self.last_place);
        }
        let place_index = self.look_for_place(eval_spot)?;
        self.last_place = place_index;
        self.last_site = eval_spot.site_number;
        Some(place_index)
    }

    fn look_for_place(&self, eval_spot: EvalSpot<'_>) -> Option<usize> {
        self.place_items.iter().position(|kept_place| {
            kept_place.line_number == eval_spot.line_number
                && kept_place.is_linked == eval_spot.is_linked
                && (Rc::ptr_eq(&kept_place.scope_names, eval_spot.scope_names)
                    || kept_place.scope_names == *eval_spot.scope_names)
                && has_same_bytes(
                    kept_place.file_path.as_bytes(),
                    eval_spot.file_path.as_bytes(),
                )
                && has_same_bytes(
                    kept_place.file_name.as_bytes(),
                    eval_spot.file_name.as_bytes(),
                )
        })
    }

    /// Frees the code of one text, picked by how many there are (no order
    /// is kept, so a piece costs no more than its text and its numbers),
    /// and its shape when no other text has it.
    fn drop_some_text(&mut self, seed_number: usize) {
        let mut piece_index = (self.piece_count ^ seed_number) % self.piece_count.max(1);
        for kept_place in &mut self.place_items {
            let place_count = kept_place.piece_table.piece_items.len();
            if piece_index >= place_count {
                piece_index -= place_count;
                continue;
            }
            let kept_piece = kept_place.piece_table.take_piece(piece_index);
            self.piece_count -= 1;
            self.byte_count -= kept_piece.count_bytes();
            let shape_place = &mut kept_place.shape_items[kept_piece.shape_index as usize];
            if let Some(kept_shape) = shape_place {
                kept_shape.piece_count -= 1;
                // Another text may get its address.
                kept_shape.number_address = 0;
                if kept_shape.piece_count == 0 {
                    self.byte_count -= kept_shape.byte_count;
                    *shape_place = None;
                }
            }
            return;
        }
    }
}

#[cfg(test)]
mod eval_code_store_tests {
    use super::{
        EvalCodeStore, EvalSpot, KeptCode, KeptPiece, PieceTable, StepNumbers, find_whole_key,
        has_same_bytes,
    };
    use super::{MAX_KEPT_BYTES, MAX_KEPT_PLACES, MAX_PIECE_BYTES, PIECE_ROOM_BYTES};
    use crate::scope_names::ScopeNames;
    use std::rc::Rc;

    /// Code with one number in its steps, that holds `byte_count` bytes.
    #[derive(Debug, PartialEq)]
    struct SmallCode {
        shape_name: String,
        step_number: i64,
        byte_count: usize,
    }

    impl KeptCode for SmallCode {
        fn is_same_shape(&self, other_code: &SmallCode) -> bool {
            self.shape_name == other_code.shape_name
        }

        fn list_step_numbers(&self) -> Box<[i64]> {
            Box::new([self.step_number])
        }

        fn put_step_numbers(&mut self, mut step_numbers: StepNumbers<'_>) {
            self.step_number = step_numbers.next().expect("one number");
        }

        fn shrink_to_keep(&mut self, _last_code: Option<&SmallCode>) -> usize {
            self.byte_count
        }
    }

    fn make_code(shape_name: &str, step_number: i64) -> SmallCode {
        SmallCode {
            shape_name: shape_name.into(),
            step_number,
            byte_count: 900,
        }
    }

    fn make_spot(scope_names: &Rc<ScopeNames>, line_number: u32) -> EvalSpot<'_> {
        EvalSpot {
            file_name: "a.php",
            file_path: "/site/a.php",
            line_number,
            site_number: line_number as usize,
            scope_names,
            is_linked: false,
        }
    }

    /// What the store says it holds, counted again.
    fn count_all_bytes(code_store: &EvalCodeStore<SmallCode>) -> usize {
        let mut byte_count = 0;
        for kept_place in &code_store.place_items {
            for kept_piece in &kept_place.piece_table.piece_items {
                byte_count += kept_piece.count_bytes();
            }
            for kept_shape in kept_place.shape_items.iter().flatten() {
                byte_count += kept_shape.byte_count;
            }
        }
        byte_count
    }

    #[test]
    fn finds_code_only_at_its_place() {
        let scope_names = Rc::new(ScopeNames::default());
        let mut other_names = ScopeNames::default();
        other_names.add_name("other_name");
        let other_names = Rc::new(other_names);
        let mut code_store = EvalCodeStore::default();
        code_store.keep_code(
            b"return 1;",
            make_spot(&scope_names, 3),
            make_code("return", 1),
        );
        assert_eq!(
            code_store
                .find_code(b"return 1;", make_spot(&scope_names, 3))
                .as_deref(),
            Some(&make_code("return", 1))
        );
        for (code_text, eval_spot) in [
            (b"return 1;", make_spot(&scope_names, 4)),
            (b"return 1;", make_spot(&other_names, 3)),
            (b"return 2;", make_spot(&scope_names, 3)),
        ] {
            assert_eq!(code_store.find_code(code_text, eval_spot), None);
        }
    }

    /// The place and the text found last are looked at first, whatever ran
    /// in between and whatever went.
    #[test]
    fn finds_code_found_last() {
        let scope_names = Rc::new(ScopeNames::default());
        let mut code_store = EvalCodeStore::default();
        let place_spots = [1, 2, 3].map(|line_number| make_spot(&scope_names, line_number));
        for (eval_spot, step_number) in place_spots.into_iter().zip(1..) {
            code_store.keep_code(b"a", eval_spot, make_code("a", step_number));
            code_store.keep_code(b"b", eval_spot, make_code("a", step_number * 10));
        }
        for turn_number in 0..40_usize {
            let place_index = turn_number * 7 % 5 % 3;
            let step_number = place_index as i64 + 1;
            let (code_text, step_number) = match turn_number % 3 {
                0 => (b"b", step_number * 10),
                _ => (b"a", step_number),
            };
            assert_eq!(
                code_store
                    .find_code(code_text, place_spots[place_index])
                    .as_deref(),
                Some(&make_code("a", step_number)),
                "{turn_number}"
            );
        }
        // Another place for the same step of the script, as in a function
        // that is called with other variables.
        let mut other_names = ScopeNames::default();
        other_names.add_name("other_name");
        let other_names = Rc::new(other_names);
        assert_eq!(code_store.find_code(b"a", make_spot(&other_names, 1)), None);
    }

    #[test]
    fn shares_programs_that_differ_in_numbers() {
        let scope_names = Rc::new(ScopeNames::default());
        let eval_spot = make_spot(&scope_names, 1);
        let mut code_store = EvalCodeStore::default();
        for (code_text, shape_name, step_number) in [
            ("return 1;", "return", 1),
            ("echo 1;", "echo", 1),
            ("return 2;", "return", 2),
            ("echo 2;", "echo", 2),
        ] {
            let read_code = make_code(shape_name, step_number);
            let run_code = code_store.keep_code(code_text.as_bytes(), eval_spot, read_code);
            assert_eq!(*run_code, make_code(shape_name, step_number));
        }
        assert_eq!(code_store.place_items[0].shape_items.len(), 2);
        assert_eq!(count_all_bytes(&code_store), code_store.byte_count);
        for (code_text, shape_name, step_number) in [
            ("return 1;", "return", 1),
            ("return 2;", "return", 2),
            ("echo 1;", "echo", 1),
            ("return 1;", "return", 1),
        ] {
            assert_eq!(
                code_store
                    .find_code(code_text.as_bytes(), eval_spot)
                    .as_deref(),
                Some(&make_code(shape_name, step_number))
            );
        }
        // While a program runs, only the text it runs for is found.
        let running_code = code_store.find_code(b"return 1;", eval_spot);
        assert!(code_store.find_code(b"return 1;", eval_spot).is_some());
        assert_eq!(code_store.find_code(b"return 2;", eval_spot), None);
        // Read again then, it is kept once.
        code_store.keep_code(b"return 2;", eval_spot, make_code("return", 2));
        assert_eq!(code_store.piece_count, 4);
        assert_eq!(running_code.as_deref(), Some(&make_code("return", 1)));
        drop(running_code);
        assert!(code_store.find_code(b"return 2;", eval_spot).is_some());
    }

    #[test]
    fn keeps_numbers_of_every_size() {
        let mut step_numbers = vec![0, 1, -1, 63, 64, -64, -65, 1000, i64::MAX, i64::MIN];
        step_numbers.extend((0..63).flat_map(|bit_place| {
            let power_number = 1_i64 << bit_place;
            [power_number, -power_number, power_number - 1]
        }));
        let kept_piece = KeptPiece::create_piece(b"return 1;", &step_numbers, 7);
        assert_eq!(kept_piece.view_code(), b"return 1;");
        assert!(kept_piece.view_numbers().eq(step_numbers));
        let kept_piece = KeptPiece::create_piece(b"return 1;", &[1000], 7);
        assert_eq!(kept_piece.piece_bytes.len(), 9 + 2);
        let kept_piece = KeptPiece::create_piece(b"", &[], 7);
        assert_eq!(kept_piece.view_code(), b"");
        assert_eq!(kept_piece.view_numbers().next(), None);
    }

    /// Every text left is found, and no other, whatever goes in between,
    /// with keys that are often the same.
    #[test]
    fn finds_pieces_after_others_go() {
        let mut piece_table = PieceTable::default();
        let mut left_numbers: Vec<u16> = Vec::new();
        let mut random_state = 7_u32;
        for turn_number in 0..4000_u32 {
            random_state = random_state
                .wrapping_mul(1_103_515_245)
                .wrapping_add(12_345);
            let random_number = (random_state >> 8) as usize;
            // It fills, then empties.
            if left_numbers.is_empty()
                || random_number % 10 < if turn_number < 2000 { 7 } else { 3 }
            {
                let code_text = turn_number.to_string();
                piece_table.add_piece(KeptPiece::create_piece(
                    code_text.as_bytes(),
                    &[],
                    turn_number as u16,
                ));
                left_numbers.push(turn_number as u16);
            } else {
                let piece_index = random_number % left_numbers.len();
                let taken_piece = piece_table.take_piece(piece_index);
                assert_eq!(
                    taken_piece.shape_index,
                    left_numbers.swap_remove(piece_index)
                );
                let taken_text = taken_piece.shape_index.to_string();
                assert!(piece_table.find_piece(taken_text.as_bytes()).is_none());
            }
            if turn_number % 50 == 0 {
                for piece_number in &left_numbers {
                    let code_text = piece_number.to_string();
                    let found_piece = piece_table.find_piece(code_text.as_bytes());
                    assert_eq!(
                        found_piece
                            .map(|piece_index| piece_table.piece_items[piece_index].shape_index),
                        Some(*piece_number)
                    );
                }
            }
            let used_count = piece_table
                .index_items
                .iter()
                .filter(|&&piece_number| piece_number != 0)
                .count();
            assert_eq!(used_count, left_numbers.len());
        }
    }

    #[test]
    fn keeps_code_within_limits() {
        let scope_names = Rc::new(ScopeNames::default());
        let long_code = vec![b' '; MAX_PIECE_BYTES + 1];
        // With a shape for each text, and with one for all of them.
        for (has_own_shapes, piece_limit) in [
            (true, MAX_KEPT_BYTES / 1000),
            (false, MAX_KEPT_BYTES / PIECE_ROOM_BYTES),
        ] {
            let mut code_store = EvalCodeStore::default();
            code_store.keep_code(&long_code, make_spot(&scope_names, 1), make_code("long", 0));
            assert_eq!(code_store.piece_count, 0);
            for code_number in 0..piece_limit * 3 {
                let code_text = format!("return {code_number};");
                let shape_name = if has_own_shapes { &code_text } else { "return" };
                code_store.keep_code(
                    code_text.as_bytes(),
                    make_spot(&scope_names, 1),
                    make_code(shape_name, code_number as i64),
                );
                assert!(code_store.byte_count <= MAX_KEPT_BYTES);
            }
            // Some newcomers found room once it was full.
            let late_count = (piece_limit * 2..piece_limit * 3)
                .filter(|code_number| {
                    let code_text = format!("return {code_number};");
                    code_store
                        .find_code(code_text.as_bytes(), make_spot(&scope_names, 1))
                        .is_some_and(|found_code| found_code.step_number == *code_number as i64)
                })
                .count();
            assert!(late_count > 0);
            assert_eq!(count_all_bytes(&code_store), code_store.byte_count);
            // Code from too many places is read each time.
            for line_number in 2..MAX_KEPT_PLACES as u32 + 10 {
                code_store.keep_code(
                    b"return 0;",
                    make_spot(&scope_names, line_number),
                    make_code("return", 0),
                );
            }
            assert_eq!(code_store.place_items.len(), MAX_KEPT_PLACES);
        }
    }

    /// Texts of each length around the 8 bytes compared at a time, and
    /// each with one byte changed, at every place.
    #[test]
    fn compare_texts_of_each_length() {
        for text_length in 0..40_usize {
            let first_text: Vec<u8> = (0..text_length).map(|index| index as u8 * 5 + 1).collect();
            let same_text = first_text.clone();
            assert!(has_same_bytes(&first_text, &same_text));
            assert_eq!(find_whole_key(&first_text), find_whole_key(&same_text));
            let mut longer_text = first_text.clone();
            longer_text.push(0);
            assert!(!has_same_bytes(&first_text, &longer_text));
            for changed_index in 0..text_length {
                let mut other_text = first_text.clone();
                other_text[changed_index] ^= 0x80;
                assert!(!has_same_bytes(&first_text, &other_text));
                assert_ne!(find_whole_key(&first_text), find_whole_key(&other_text));
            }
        }
    }
}
