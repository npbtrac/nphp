//! The code of files included again by a path worked out while the script
//! runs, kept ready to run: PHP's OPcache keeps it for every request,
//! this only until the script ends. A file is kept from its second include on,
//! so a file included once takes no memory here, and each include asks
//! Linux first whether the file is still what was read.

use crate::scope_names::ScopeNames;
use crate::script_program::NameMap;
use crate::source_files::FileCheck;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

/// How many pieces of code are kept; one more takes the oldest's place.
const MAX_KEPT_PIECES: usize = 256;
/// How many bytes the files of the kept code have in all, at most.
const MAX_KEPT_BYTES: usize = 128 * 1024;
/// In how many scopes the code of one file is kept.
const MAX_FILE_PIECES: usize = 8;
/// Where there is no room, one in so many newcomers takes a place: a loop
/// over more files than fit still finds most of them, and the code of
/// files no longer included goes in the end.
const PASSED_PER_KEPT: u32 = 16;

/// What makes a file's code the same, besides its bytes.
#[derive(Clone, Copy)]
pub(crate) struct IncludedPlace<'place> {
    /// The path it is opened at.
    pub(crate) file_path: &'place str,
    /// The name messages give it.
    pub(crate) file_name: &'place str,
    pub(crate) real_path: &'place str,
    /// The variables of the scope that includes it, by slot.
    pub(crate) scope_names: &'place Rc<ScopeNames>,
    /// Whether its steps look for a reference in the scope's variables.
    pub(crate) is_linked: bool,
}

struct KeptPiece<CodeKind> {
    file_name: String,
    real_path: Rc<str>,
    scope_names: Rc<ScopeNames>,
    is_linked: bool,
    file_check: FileCheck,
    byte_count: usize,
    /// Grows with each piece kept: the oldest has the lowest.
    kept_number: u64,
    kept_code: Rc<CodeKind>,
}

pub(crate) struct IncludedCode<CodeKind> {
    /// The code of each file, by the path it is opened at.
    piece_map: NameMap<String, Vec<KeptPiece<CodeKind>>>,
    piece_count: usize,
    byte_count: usize,
    last_number: u64,
    /// Whether the last piece kept took another's place.
    is_full: bool,
    passed_count: u32,
}

impl<CodeKind> Default for IncludedCode<CodeKind> {
    fn default() -> IncludedCode<CodeKind> {
        IncludedCode {
            piece_map: NameMap::default(),
            piece_count: 0,
            byte_count: 0,
            last_number: 0,
            is_full: false,
            passed_count: 0,
        }
    }
}

impl<CodeKind> IncludedCode<CodeKind> {
    /// The code kept for a file that has not changed since it was read.
    /// Once it has, nothing kept for it is any use.
    pub(crate) fn find_code(&mut self, included_place: IncludedPlace<'_>) -> Option<Rc<CodeKind>> {
        let file_pieces = self.piece_map.get_mut(included_place.file_path)?;
        let kept_piece = file_pieces.iter_mut().find(|kept_piece| {
            (Rc::ptr_eq(&kept_piece.scope_names, included_place.scope_names)
                || kept_piece.scope_names == *included_place.scope_names)
                && kept_piece.is_linked == included_place.is_linked
                && kept_piece.file_name == included_place.file_name
                && *kept_piece.real_path == *included_place.real_path
        })?;
        if kept_piece.file_check.is_unchanged(included_place.file_path) {
            return Some(Rc::clone(&kept_piece.kept_code));
        }
        for old_piece in self
            .piece_map
            .remove(included_place.file_path)
            .into_iter()
            .flatten()
        {
            self.count_out(old_piece.byte_count);
        }
        self.is_full = false;
        None
    }

    /// Whether the code of the file at `file_path`, not found here, should
    /// be kept now.
    pub(crate) fn has_place(&mut self, file_path: &str) -> bool {
        let file_pieces = self.piece_map.get(file_path);
        if !self.is_full
            && file_pieces.is_none_or(|file_pieces| file_pieces.len() < MAX_FILE_PIECES)
        {
            return true;
        }
        self.passed_count = (self.passed_count + 1) % PASSED_PER_KEPT;
        self.passed_count == 0
    }

    /// Keeps the code of a file of `byte_count` bytes, which `file_check`
    /// read.
    pub(crate) fn keep_code(
        &mut self,
        included_place: IncludedPlace<'_>,
        (file_check, byte_count): (FileCheck, usize),
        kept_code: &Rc<CodeKind>,
    ) {
        if byte_count > MAX_KEPT_BYTES {
            return;
        }
        let file_pieces = self.piece_map.get(included_place.file_path);
        if file_pieces.is_some_and(|file_pieces| file_pieces.len() >= MAX_FILE_PIECES) {
            self.drop_oldest(Some(included_place.file_path));
        }
        while self.piece_count >= MAX_KEPT_PIECES || self.byte_count + byte_count > MAX_KEPT_BYTES {
            self.drop_oldest(None);
            self.is_full = true;
        }
        self.last_number += 1;
        self.piece_count += 1;
        self.byte_count += byte_count;
        self.piece_map
            .entry(included_place.file_path.into())
            .or_default()
            .push(KeptPiece {
                file_name: included_place.file_name.into(),
                real_path: included_place.real_path.into(),
                scope_names: Rc::clone(included_place.scope_names),
                is_linked: included_place.is_linked,
                file_check,
                byte_count,
                kept_number: self.last_number,
                kept_code: Rc::clone(kept_code),
            });
    }

    /// Frees the oldest piece, of the file at `file_path` or of all. A
    /// file's pieces are in the order they were kept.
    fn drop_oldest(&mut self, file_path: Option<&str>) {
        let oldest_path = match file_path {
            Some(file_path) => Some(String::from(file_path)),
            None => self
                .piece_map
                .iter()
                .min_by_key(|(_, file_pieces)| {
                    file_pieces
                        .first()
                        .map_or(u64::MAX, |kept_piece| kept_piece.kept_number)
                })
                .map(|(oldest_path, _)| oldest_path.clone()),
        };
        let Some(oldest_path) = oldest_path else {
            return;
        };
        let Some(file_pieces) = self.piece_map.get_mut(&oldest_path) else {
            return;
        };
        let old_piece = file_pieces.remove(0);
        if file_pieces.is_empty() {
            self.piece_map.remove(&oldest_path);
        }
        self.count_out(old_piece.byte_count);
    }

    fn count_out(&mut self, byte_count: usize) {
        self.piece_count -= 1;
        self.byte_count -= byte_count;
    }
}

#[cfg(test)]
mod included_code_tests {
    use super::{
        IncludedCode, IncludedPlace, MAX_FILE_PIECES, MAX_KEPT_BYTES, MAX_KEPT_PIECES,
        PASSED_PER_KEPT,
    };
    use crate::scope_names::ScopeNames;
    use crate::source_files::{FileCheck, OpenedFile, read_file_second};
    use std::rc::Rc;

    fn list_scopes(scope_count: usize) -> Vec<Rc<ScopeNames>> {
        (0..scope_count)
            .map(|scope_index| {
                let mut scope_names = ScopeNames::default();
                scope_names.add_name(&format!("name{scope_index}"));
                Rc::new(scope_names)
            })
            .collect()
    }

    /// The code is kept for its file, its name and its scope, until the
    /// file changes, and never more of it than the limits.
    #[test]
    fn keeps_code_within_limits() {
        let test_path =
            std::env::temp_dir().join(format!("nphp-included-code-{}.php", std::process::id()));
        let file_path = test_path.to_str().expect("a path in UTF-8").to_string();
        std::fs::write(&test_path, "first").expect("test file");
        let scope_items = list_scopes(MAX_FILE_PIECES + 1);
        let place_in = |scope_index: usize| IncludedPlace {
            file_path: &file_path,
            file_name: "part.php",
            real_path: &file_path,
            scope_names: &scope_items[scope_index],
            is_linked: false,
        };
        let read_check = || {
            let open_file = || OpenedFile::open_file(&file_path).ok();
            FileCheck::read_file(&file_path, read_file_second(), open_file)
                .expect("a file")
                .0
        };
        let mut included_code = IncludedCode::default();
        for scope_index in 0..=MAX_FILE_PIECES {
            included_code.keep_code(
                place_in(scope_index),
                (read_check(), 5),
                &Rc::new(scope_index),
            );
        }
        assert_eq!(included_code.piece_count, MAX_FILE_PIECES);
        assert_eq!(included_code.find_code(place_in(0)), None);
        assert_eq!(included_code.find_code(place_in(1)), Some(Rc::new(1)));
        let other_name = IncludedPlace {
            file_name: "other.php",
            ..place_in(1)
        };
        assert_eq!(included_code.find_code(other_name), None);
        // The same names in another list are the same scope.
        let same_scopes = list_scopes(2);
        let same_place = IncludedPlace {
            scope_names: &same_scopes[1],
            ..place_in(1)
        };
        assert_eq!(included_code.find_code(same_place), Some(Rc::new(1)));
        std::fs::write(&test_path, "other").expect("test file");
        assert_eq!(included_code.find_code(place_in(1)), None);
        assert_eq!(
            (included_code.piece_count, included_code.byte_count),
            (0, 0)
        );

        // The oldest goes first, by count and by bytes.
        let path_items: Vec<String> = (0..=MAX_KEPT_PIECES)
            .map(|path_index| format!("{file_path}/../{path_index}"))
            .collect();
        let place_at = |path_index: usize| IncludedPlace {
            file_path: &path_items[path_index],
            ..place_in(0)
        };
        for path_index in 0..=MAX_KEPT_PIECES {
            included_code.keep_code(
                place_at(path_index),
                (read_check(), 1),
                &Rc::new(path_index),
            );
        }
        assert_eq!(included_code.piece_count, MAX_KEPT_PIECES);
        assert!(!included_code.piece_map.contains_key(&path_items[0]));
        assert!(included_code.piece_map.contains_key(&path_items[1]));
        let placed_count = (0..10 * PASSED_PER_KEPT)
            .filter(|_| included_code.has_place(&path_items[0]))
            .count();
        assert_eq!(placed_count, 10);
        included_code.keep_code(place_at(0), (read_check(), MAX_KEPT_BYTES), &Rc::new(0));
        assert_eq!(included_code.piece_count, 1);
        included_code.keep_code(place_at(1), (read_check(), MAX_KEPT_BYTES + 1), &Rc::new(0));
        assert_eq!(included_code.piece_count, 1);
        let _ = std::fs::remove_file(&test_path);
    }
}
