//! The code `eval` ran, kept ready to run again until the script ends:
//! PHP reads the code of each `eval` again, so a loop that gives the same
//! text to `eval` many times reads it only once here. The code is kept by
//! its text, its place (file and line) and the variables of the scope
//! that runs it, so the same text elsewhere is read again. Nothing it does
//! when it runs is kept: its functions are declared, and its messages
//! given, each time it runs.

use crate::scope_names::ScopeNames;
use crate::script_program::NameMap;
use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

/// How many bytes the kept code holds in all, at most, with its texts: a
/// compiled program holds far less memory than the interpreter, so it
/// keeps more.
#[cfg(nphp_runtime)]
const MAX_KEPT_BYTES: usize = 1536 * 1024;
#[cfg(not(nphp_runtime))]
const MAX_KEPT_BYTES: usize = 512 * 1024;
/// The longest text kept: longer code is read each time.
const MAX_PIECE_BYTES: usize = 4096;
/// How many places with `eval` keep code; code from more is read each time.
const MAX_KEPT_PLACES: usize = 64;
/// Where there is no room, one in so many newcomers takes a place: a loop
/// over more texts than fit still finds most of them, and texts no longer
/// given go in the end.
const PASSED_PER_KEPT: u32 = 16;
/// What a text and its piece take besides the text and the code: the
/// map's room for them, and the list of the text's pieces.
const PIECE_ROOM_BYTES: usize = 64;

/// Where an `eval` runs: what makes its code the same, besides its text.
#[derive(Clone, Copy)]
pub(crate) struct EvalSpot<'spot> {
    pub(crate) file_name: &'spot str,
    pub(crate) file_path: &'spot str,
    pub(crate) line_number: u32,
    /// The variables of the scope that runs it, by slot.
    pub(crate) scope_names: &'spot Rc<ScopeNames>,
}

struct KeptPlace<CodeKind> {
    file_name: String,
    file_path: String,
    line_number: u32,
    scope_names: Rc<ScopeNames>,
    /// The last code kept for it, whose parts the next may share.
    last_code: Option<Rc<CodeKind>>,
}

struct KeptPiece<CodeKind> {
    /// Its place, by index in `place_items`.
    place_index: u32,
    /// What it takes, with its text.
    byte_count: u32,
    kept_code: Rc<CodeKind>,
}

pub(crate) struct EvalCodeStore<CodeKind> {
    /// The code of each text.
    piece_map: NameMap<Box<[u8]>, Vec<KeptPiece<CodeKind>>>,
    place_items: Vec<KeptPlace<CodeKind>>,
    piece_count: usize,
    byte_count: usize,
    passed_count: u32,
}

impl<CodeKind> Default for EvalCodeStore<CodeKind> {
    fn default() -> EvalCodeStore<CodeKind> {
        EvalCodeStore {
            piece_map: NameMap::default(),
            place_items: Vec::new(),
            piece_count: 0,
            byte_count: 0,
            passed_count: 0,
        }
    }
}

impl<CodeKind> EvalCodeStore<CodeKind> {
    /// The code kept for `code_bytes` at `eval_spot`.
    pub(crate) fn find_code(
        &self,
        code_bytes: &[u8],
        eval_spot: EvalSpot<'_>,
    ) -> Option<Rc<CodeKind>> {
        let code_pieces = self.piece_map.get(code_bytes)?;
        let kept_piece = code_pieces.iter().find(|kept_piece| {
            Self::is_same_place(
                &self.place_items[kept_piece.place_index as usize],
                eval_spot,
            )
        })?;
        Some(Rc::clone(&kept_piece.kept_code))
    }

    /// The last code kept at `eval_spot`: code read there again may share
    /// its parts.
    pub(crate) fn find_last_code(&self, eval_spot: EvalSpot<'_>) -> Option<&CodeKind> {
        self.place_items
            .iter()
            .find(|kept_place| Self::is_same_place(kept_place, eval_spot))?
            .last_code
            .as_deref()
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

    /// Keeps the code read from `code_bytes` at `eval_spot`, which takes
    /// `code_byte_count` bytes, when there is room for it.
    pub(crate) fn keep_code(
        &mut self,
        code_bytes: &[u8],
        eval_spot: EvalSpot<'_>,
        (kept_code, code_byte_count): (&Rc<CodeKind>, usize),
    ) {
        let byte_count = code_bytes.len() + code_byte_count + PIECE_ROOM_BYTES;
        if code_bytes.len() > MAX_PIECE_BYTES || byte_count > MAX_KEPT_BYTES / 64 {
            return;
        }
        let place_index = match self
            .place_items
            .iter()
            .position(|kept_place| Self::is_same_place(kept_place, eval_spot))
        {
            Some(place_index) => place_index,
            None if self.place_items.len() < MAX_KEPT_PLACES => {
                self.place_items.push(KeptPlace {
                    file_name: eval_spot.file_name.into(),
                    file_path: eval_spot.file_path.into(),
                    line_number: eval_spot.line_number,
                    scope_names: Rc::clone(eval_spot.scope_names),
                    last_code: None,
                });
                self.place_items.len() - 1
            }
            None => return,
        };
        while self.piece_count > 0 && self.byte_count + byte_count > MAX_KEPT_BYTES {
            self.drop_some_text(code_bytes.len());
        }
        self.place_items[place_index].last_code = Some(Rc::clone(kept_code));
        self.piece_count += 1;
        self.byte_count += byte_count;
        let kept_piece = KeptPiece {
            place_index: place_index as u32,
            byte_count: byte_count as u32,
            kept_code: Rc::clone(kept_code),
        };
        match self.piece_map.get_mut(code_bytes) {
            Some(code_pieces) => code_pieces.push(kept_piece),
            None => {
                self.piece_map
                    .insert(code_bytes.into(), Vec::from([kept_piece]));
            }
        }
    }

    fn is_same_place(kept_place: &KeptPlace<CodeKind>, eval_spot: EvalSpot<'_>) -> bool {
        kept_place.line_number == eval_spot.line_number
            && (Rc::ptr_eq(&kept_place.scope_names, eval_spot.scope_names)
                || kept_place.scope_names == *eval_spot.scope_names)
            && kept_place.file_path == eval_spot.file_path
            && kept_place.file_name == eval_spot.file_name
    }

    /// Frees the pieces of one text, picked by how many there are: no
    /// order is kept, so a piece costs no more than its text and its code.
    fn drop_some_text(&mut self, seed_number: usize) {
        let text_count = self.piece_map.len().max(1);
        let Some(dropped_text) = self
            .piece_map
            .keys()
            .nth((self.piece_count ^ seed_number) % text_count)
            .cloned()
        else {
            return;
        };
        for kept_piece in self.piece_map.remove(&dropped_text).into_iter().flatten() {
            self.piece_count -= 1;
            self.byte_count -= kept_piece.byte_count as usize;
        }
    }
}

#[cfg(test)]
mod eval_code_store_tests {
    use super::{EvalCodeStore, EvalSpot, MAX_KEPT_BYTES, MAX_KEPT_PLACES, MAX_PIECE_BYTES};
    use crate::scope_names::ScopeNames;
    use std::rc::Rc;

    fn make_spot(scope_names: &Rc<ScopeNames>, line_number: u32) -> EvalSpot<'_> {
        EvalSpot {
            file_name: "a.php",
            file_path: "/site/a.php",
            line_number,
            scope_names,
        }
    }

    #[test]
    fn finds_code_only_at_its_place() {
        let scope_names = Rc::new(ScopeNames::default());
        let mut other_names = ScopeNames::default();
        other_names.add_name("other_name");
        let other_names = Rc::new(other_names);
        let mut code_store = EvalCodeStore::default();
        code_store.keep_code(b"return 1;", make_spot(&scope_names, 3), (&Rc::new(7), 100));
        assert_eq!(
            code_store.find_code(b"return 1;", make_spot(&scope_names, 3)),
            Some(Rc::new(7))
        );
        assert_eq!(
            code_store.find_last_code(make_spot(&scope_names, 3)),
            Some(&7)
        );
        assert_eq!(
            code_store.find_code(b"return 1;", make_spot(&scope_names, 4)),
            None
        );
        assert_eq!(code_store.find_last_code(make_spot(&scope_names, 4)), None);
        assert_eq!(
            code_store.find_code(b"return 1;", make_spot(&other_names, 3)),
            None
        );
        assert_eq!(
            code_store.find_code(b"return 2;", make_spot(&scope_names, 3)),
            None
        );
    }

    #[test]
    fn keeps_code_within_limits() {
        let scope_names = Rc::new(ScopeNames::default());
        let mut code_store = EvalCodeStore::default();
        let long_code = vec![b' '; MAX_PIECE_BYTES + 1];
        code_store.keep_code(&long_code, make_spot(&scope_names, 1), (&Rc::new(0), 100));
        assert_eq!(code_store.piece_count, 0);
        let piece_limit = MAX_KEPT_BYTES / 1000;
        for code_number in 0..piece_limit * 3 {
            let code_text = format!("return {code_number};");
            code_store.keep_code(
                code_text.as_bytes(),
                make_spot(&scope_names, 1),
                (&Rc::new(code_number), 900),
            );
            assert!(code_store.byte_count <= MAX_KEPT_BYTES);
        }
        // Some newcomers found room once it was full.
        let late_count = (piece_limit * 2..piece_limit * 3)
            .filter(|code_number| {
                let code_text = format!("return {code_number};");
                code_store
                    .find_code(code_text.as_bytes(), make_spot(&scope_names, 1))
                    .is_some()
            })
            .count();
        assert!(late_count > 0);
        let byte_count: usize = code_store
            .piece_map
            .values()
            .flatten()
            .map(|kept_piece| kept_piece.byte_count as usize)
            .sum();
        assert_eq!(byte_count, code_store.byte_count);
        // Code from too many places is read each time.
        for line_number in 2..MAX_KEPT_PLACES as u32 + 10 {
            code_store.keep_code(
                b"return 0;",
                make_spot(&scope_names, line_number),
                (&Rc::new(0), 100),
            );
        }
        assert_eq!(code_store.place_items.len(), MAX_KEPT_PLACES);
    }
}
