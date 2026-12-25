//! `nphp check <folder>`: what a site needs of PHP that nphp doesn't have
//! yet (epic 34, story 2). It reads every PHP file below the folder and
//! runs none of them ([`crate::site_reader`] reads one), looks each of
//! PHP's names up in [`crate::php_name_catalogue`], and prints the list.
//!
//! `dev-docs/09-site-check.md` says what is on the list, and what can't
//! be seen this way.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::io::{Read, Write as _};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use crate::php_name_catalogue::{NameCatalogue, PhpNameKind, PhpNameNumber};
use crate::site_reader::{FileFindings, MODE_USE_COUNT, read_site_file};

/// The largest file it reads: ten times those anyone wrote.
const MAX_SITE_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// The exit code when the list has something: a name nphp lacks, or a
/// file that couldn't be read.
const FOUND_EXIT_CODE: u8 = 1;

/// The names of [`crate::site_reader::ModeUse`], in its order.
const MODE_USE_NAMES: [&str; MODE_USE_COUNT] = ["eval", "include with a worked-out path", "$$name"];

/// What `nphp check` was given.
pub struct CheckOptions {
    /// With every link followed.
    folder_path: PathBuf,
    /// Below the folder, from it.
    left_out_folders: Vec<PathBuf>,
    prints_json: bool,
}

/// `check`'s arguments, in any order: the folder, `--leave-out <folder>`
/// as often as needed, and `--format text` or `json`; `Err` says what is
/// wrong with them.
pub fn read_check_options(argument_items: &[String]) -> Result<CheckOptions, String> {
    let mut folder_path = None;
    let mut left_out_texts = Vec::new();
    let mut format_name = None;
    let mut argument_iterator = argument_items.iter();
    while let Some(argument_text) = argument_iterator.next() {
        match argument_text.as_str() {
            "--leave-out" => left_out_texts.push(
                argument_iterator
                    .next()
                    .ok_or("--leave-out takes a folder")?,
            ),
            "--format" => {
                let format_text = argument_iterator.next().map(String::as_str);
                if !matches!(format_text, Some("text" | "json"))
                    || format_name.replace(format_text).is_some()
                {
                    return Err("--format takes text or json, once".to_string());
                }
            }
            option_text if option_text.starts_with('-') => {
                return Err(format!("check has no option {option_text:?}"));
            }
            _ => {
                if folder_path.replace(argument_text).is_some() {
                    return Err("check takes one folder".to_string());
                }
            }
        }
    }
    let folder_text = folder_path.ok_or("check takes a folder")?;
    let folder_path = std::fs::canonicalize(folder_text)
        .ok()
        .filter(|canonical_path| canonical_path.is_dir())
        .ok_or_else(|| format!("{folder_text} is not a folder"))?;
    let mut left_out_folders = Vec::new();
    for left_out_text in left_out_texts {
        left_out_folders.push(
            find_left_out_folder(&folder_path, left_out_text).ok_or_else(|| {
                format!("--leave-out: {left_out_text} is not a folder below {folder_text}")
            })?,
        );
    }
    Ok(CheckOptions {
        folder_path,
        left_out_folders,
        prints_json: format_name == Some(Some("json")),
    })
}

/// Checks the folder and prints the list.
pub fn check_site_folder(check_options: &CheckOptions) -> ExitCode {
    let name_catalogue = NameCatalogue::read_catalogue();
    let mut folder_walk = FolderWalk {
        folder_path: &check_options.folder_path,
        left_out_folders: &check_options.left_out_folders,
        file_paths: Vec::new(),
        unread_items: Vec::new(),
    };
    folder_walk.walk_whole_folder();
    let FolderWalk {
        mut file_paths,
        mut unread_items,
        ..
    } = folder_walk;
    // By their bytes: the same order on every machine.
    file_paths.sort_by(|left_path, right_path| {
        left_path
            .as_os_str()
            .as_bytes()
            .cmp(right_path.as_os_str().as_bytes())
    });
    let mut file_items = Vec::with_capacity(file_paths.len());
    for file_path in file_paths {
        match read_file_code(&check_options.folder_path.join(&file_path)) {
            Ok(code_bytes) => {
                let mut file_findings = read_site_file(&code_bytes, &name_catalogue);
                if let Some((line_number, fault_text)) = file_findings.file_fault.take() {
                    unread_items.push(UnreadItem {
                        file_path: file_path.clone(),
                        line_number: Some(line_number),
                        reason_text: fault_text,
                    });
                }
                file_items.push((file_path, file_findings));
            }
            Err(reason_text) => unread_items.push(UnreadItem {
                file_path,
                line_number: None,
                reason_text,
            }),
        }
    }
    unread_items.sort_by(|left_item, right_item| {
        left_item
            .file_path
            .as_os_str()
            .as_bytes()
            .cmp(right_item.file_path.as_os_str().as_bytes())
    });
    let site_report = SiteReport::create_report(&name_catalogue, &file_items, unread_items);
    let report_text = if check_options.prints_json {
        site_report.write_json_text(&name_catalogue)
    } else {
        site_report.write_plain_text(&name_catalogue)
    };
    // A reader that went away (`nphp check . | head`) is not an error.
    if let Err(io_error) = std::io::stdout().write_all(report_text.as_bytes())
        && io_error.kind() != std::io::ErrorKind::BrokenPipe
    {
        eprintln!("nphp: cannot write the list: {io_error}");
        return ExitCode::from(FOUND_EXIT_CODE);
    }
    if site_report.missing_items.is_empty() && site_report.unread_items.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(FOUND_EXIT_CODE)
    }
}

/// The folder `--leave-out` names, from the checked one: written from
/// there, or as a full path; `.` and `..` are worked out in the text, so
/// that a link can be left out itself.
fn find_left_out_folder(folder_path: &Path, left_out_text: &str) -> Option<PathBuf> {
    let mut whole_path = PathBuf::new();
    for path_part in folder_path.join(left_out_text).components() {
        match path_part {
            Component::CurDir => {}
            Component::ParentDir => {
                whole_path.pop();
            }
            _ => whole_path.push(path_part),
        }
    }
    // A full path may go through a link above the checked folder.
    let inner_path = match whole_path.strip_prefix(folder_path) {
        Ok(inner_path) => inner_path.to_path_buf(),
        Err(_) => std::fs::canonicalize(&whole_path)
            .ok()?
            .strip_prefix(folder_path)
            .ok()?
            .to_path_buf(),
    };
    let is_whole_folder = inner_path.as_os_str().is_empty();
    (!is_whole_folder && folder_path.join(&inner_path).is_dir()).then_some(inner_path)
}

/// A file or a folder that couldn't be read, or only a part of it.
struct UnreadItem {
    file_path: PathBuf,
    line_number: Option<u32>,
    reason_text: String,
}

/// Finds the PHP files below a folder. It follows no link: what a link
/// leads to in the folder is read where it is, and what is outside the
/// folder is named, not read.
struct FolderWalk<'options> {
    folder_path: &'options Path,
    left_out_folders: &'options [PathBuf],
    file_paths: Vec<PathBuf>,
    unread_items: Vec<UnreadItem>,
}

impl FolderWalk<'_> {
    fn walk_whole_folder(&mut self) {
        let mut waiting_folders = vec![PathBuf::new()];
        while let Some(inner_folder) = waiting_folders.pop() {
            let folder_entries = match std::fs::read_dir(self.folder_path.join(&inner_folder)) {
                Ok(folder_entries) => folder_entries,
                Err(io_error) => {
                    self.note_unread(
                        inner_folder,
                        format!("the folder can't be read: {io_error}"),
                    );
                    continue;
                }
            };
            for folder_entry in folder_entries {
                let folder_entry = match folder_entry {
                    Ok(folder_entry) => folder_entry,
                    Err(io_error) => {
                        let reason_text = format!("the folder can't be read: {io_error}");
                        self.note_unread(inner_folder.clone(), reason_text);
                        break;
                    }
                };
                let inner_path = inner_folder.join(folder_entry.file_name());
                if self.left_out_folders.contains(&inner_path) {
                    continue;
                }
                match folder_entry.file_type() {
                    Ok(entry_type) if entry_type.is_dir() => waiting_folders.push(inner_path),
                    Ok(entry_type) if entry_type.is_symlink() => self.look_at_link(inner_path),
                    Ok(entry_type) if entry_type.is_file() => {
                        if self.is_php_file(&inner_path) {
                            self.file_paths.push(inner_path);
                        }
                    }
                    Ok(_) if has_php_ending(&inner_path) => {
                        self.note_unread(inner_path, "it is not a file".to_string());
                    }
                    Ok(_) => {}
                    Err(io_error) => self.note_unread(inner_path, io_error.to_string()),
                }
            }
        }
    }

    /// A link in the folder.
    fn look_at_link(&mut self, inner_path: PathBuf) {
        let Ok(target_path) = std::fs::canonicalize(self.folder_path.join(&inner_path)) else {
            if has_php_ending(&inner_path) {
                self.note_unread(inner_path, "it is a link to nothing".to_string());
            }
            return;
        };
        match target_path.strip_prefix(self.folder_path) {
            Ok(target_inner) => {
                // Read where it is, unless only the link has PHP's ending.
                if target_path.is_file()
                    && has_php_ending(&inner_path)
                    && !self.is_php_file(target_inner)
                {
                    self.file_paths.push(inner_path);
                }
            }
            Err(_) => {
                if target_path.is_dir() || has_php_ending(&inner_path) {
                    self.note_unread(
                        inner_path,
                        "it is a link that leads out of the folder".to_string(),
                    );
                }
            }
        }
    }

    /// Whether a file holds PHP: by its ending, or, when it has none, by
    /// its start (Laravel's `artisan`).
    fn is_php_file(&self, inner_path: &Path) -> bool {
        if has_php_ending(inner_path) {
            return true;
        }
        const START_LENGTH: u64 = 128;
        if inner_path.extension().is_some() {
            return false;
        }
        let mut start_bytes = Vec::new();
        let start_reading = std::fs::File::open(self.folder_path.join(inner_path))
            .and_then(|code_file| code_file.take(START_LENGTH).read_to_end(&mut start_bytes));
        if start_reading.is_err() {
            return false;
        }
        let first_line = start_bytes
            .split(|&start_byte| start_byte == b'\n')
            .next()
            .unwrap_or_default();
        first_line.starts_with(b"<?php")
            || (first_line.starts_with(b"#!")
                && first_line.windows(3).any(|line_part| line_part == b"php"))
    }

    fn note_unread(&mut self, file_path: PathBuf, reason_text: String) {
        self.unread_items.push(UnreadItem {
            file_path,
            line_number: None,
            reason_text,
        });
    }
}

/// `.php`, `.inc` and `.phtml`, in any case.
fn has_php_ending(file_path: &Path) -> bool {
    file_path.extension().is_some_and(|file_ending| {
        ["php", "inc", "phtml"]
            .iter()
            .any(|php_ending| file_ending.eq_ignore_ascii_case(OsStr::new(php_ending)))
    })
}

fn read_file_code(file_path: &Path) -> Result<Vec<u8>, String> {
    let mut code_bytes = Vec::new();
    std::fs::File::open(file_path)
        .and_then(|code_file| {
            code_file
                .take(MAX_SITE_FILE_BYTES + 1)
                .read_to_end(&mut code_bytes)
        })
        .map_err(|io_error| format!("it can't be read: {io_error}"))?;
    if code_bytes.len() as u64 > MAX_SITE_FILE_BYTES {
        return Err(format!(
            "it is larger than {} MiB",
            MAX_SITE_FILE_BYTES / 1024 / 1024
        ));
    }
    Ok(code_bytes)
}

/// A place in the site: a file, by its place in the list, and a line.
#[derive(Debug, Clone, Copy)]
struct SitePlace {
    file_index: usize,
    line_number: u32,
}

/// How the site uses one name, or one part of [`MODE_USE_NAMES`].
#[derive(Debug, Clone, Copy)]
struct SiteUse {
    file_count: u32,
    first_place: SitePlace,
    /// The first use with no check before it.
    first_open_place: Option<SitePlace>,
}

/// Why the site has another way when a name is missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OtherWay {
    BehindCheck,
    DeclaredHere,
}

/// What the check found.
struct SiteReport<'site> {
    file_items: &'site [(PathBuf, FileFindings)],
    missing_items: Vec<(PhpNameNumber, SiteUse)>,
    optional_items: Vec<(PhpNameNumber, SiteUse, OtherWay)>,
    mode_items: Vec<(&'static str, SiteUse)>,
    unread_items: Vec<UnreadItem>,
}

impl<'site> SiteReport<'site> {
    fn create_report(
        name_catalogue: &NameCatalogue,
        file_items: &'site [(PathBuf, FileFindings)],
        unread_items: Vec<UnreadItem>,
    ) -> SiteReport<'site> {
        let mut site_report = SiteReport {
            file_items,
            missing_items: Vec::new(),
            optional_items: Vec::new(),
            mode_items: Vec::new(),
            unread_items,
        };
        let declared_numbers: HashSet<PhpNameNumber> = file_items
            .iter()
            .flat_map(|(_, file_findings)| file_findings.declared_numbers.iter().copied())
            .collect();
        for (name_number, site_use) in collect_site_uses(name_catalogue, file_items) {
            if declared_numbers.contains(&name_number) {
                site_report
                    .optional_items
                    .push((name_number, site_use, OtherWay::DeclaredHere));
            } else if site_use.first_open_place.is_none() {
                site_report
                    .optional_items
                    .push((name_number, site_use, OtherWay::BehindCheck));
            } else {
                site_report.missing_items.push((name_number, site_use));
            }
        }
        for (mode_index, mode_name) in MODE_USE_NAMES.into_iter().enumerate() {
            let mut mode_places =
                file_items
                    .iter()
                    .enumerate()
                    .filter_map(|(file_index, (_, file_findings))| {
                        let line_number = file_findings.mode_lines[mode_index]?;
                        Some(SitePlace {
                            file_index,
                            line_number,
                        })
                    });
            if let Some(first_place) = mode_places.next() {
                let site_use = SiteUse {
                    file_count: 1 + mode_places.count() as u32,
                    first_place,
                    first_open_place: Some(first_place),
                };
                site_report.mode_items.push((mode_name, site_use));
            }
        }
        site_report
    }

    fn write_plain_text(&self, name_catalogue: &NameCatalogue) -> String {
        let mut report_text = String::new();
        if self.missing_items.is_empty() {
            report_text.push_str("nphp has every name of PHP the files need.\n");
        } else {
            let missing_numbers = self
                .missing_items
                .iter()
                .map(|(name_number, _)| *name_number);
            let _ = writeln!(
                report_text,
                "Missing in nphp: {}",
                write_kind_counts(name_catalogue, missing_numbers)
            );
            self.write_name_lines(
                name_catalogue,
                self.missing_items
                    .iter()
                    .map(|(name_number, site_use)| (*name_number, *site_use, "")),
                &mut report_text,
            );
        }
        if !self.optional_items.is_empty() {
            let optional_numbers = self
                .optional_items
                .iter()
                .map(|(name_number, ..)| *name_number);
            let _ = writeln!(
                report_text,
                "\nMissing in nphp, and the files have another way: {}",
                write_kind_counts(name_catalogue, optional_numbers)
            );
            self.write_name_lines(
                name_catalogue,
                self.optional_items
                    .iter()
                    .map(|(name_number, site_use, other_way)| {
                        let way_text = match other_way {
                            OtherWay::BehindCheck => " (only behind a check)",
                            OtherWay::DeclaredHere => " (the files declare it)",
                        };
                        (*name_number, *site_use, way_text)
                    }),
                &mut report_text,
            );
        }
        if !self.mode_items.is_empty() {
            report_text.push_str(
                "\nFor compiler mode (dev-docs/00-overview.md, \"Which mode to choose\"):\n",
            );
            for (mode_name, site_use) in &self.mode_items {
                let _ = writeln!(
                    report_text,
                    "  {mode_name}: {}",
                    self.write_use_text(site_use)
                );
            }
        }
        if !self.unread_items.is_empty() {
            report_text.push_str("\nNot read, or not to the end:\n");
            for unread_item in &self.unread_items {
                let _ = write!(report_text, "  {}", show_path(&unread_item.file_path));
                if let Some(line_number) = unread_item.line_number {
                    let _ = write!(report_text, ":{line_number}");
                }
                let _ = writeln!(report_text, ": {}", unread_item.reason_text);
            }
        }
        let _ = writeln!(
            report_text,
            "\n{} read.",
            write_file_count(self.file_items.len() as u32)
        );
        report_text
    }

    /// A line for each name, below its extension.
    fn write_name_lines<'way>(
        &self,
        name_catalogue: &NameCatalogue,
        name_items: impl Iterator<Item = (PhpNameNumber, SiteUse, &'way str)>,
        report_text: &mut String,
    ) {
        let mut last_extension = None;
        for (name_number, site_use, way_text) in name_items {
            let catalogue_name = name_catalogue.get_name(name_number);
            if last_extension.replace(catalogue_name.extension_number)
                != Some(catalogue_name.extension_number)
            {
                let _ = writeln!(
                    report_text,
                    "{}:",
                    name_catalogue.extension_names[catalogue_name.extension_number as usize]
                );
            }
            let _ = writeln!(
                report_text,
                "  {} {}: {}{way_text}",
                catalogue_name.name_kind.find_kind_word(),
                catalogue_name.php_name,
                self.write_use_text(&site_use)
            );
        }
    }

    fn write_use_text(&self, site_use: &SiteUse) -> String {
        let shown_place = site_use.first_open_place.unwrap_or(site_use.first_place);
        format!(
            "{}, first {}:{}",
            write_file_count(site_use.file_count),
            show_path(&self.file_items[shown_place.file_index].0),
            shown_place.line_number
        )
    }

    fn write_json_text(&self, name_catalogue: &NameCatalogue) -> String {
        let write_name = |name_number: PhpNameNumber, site_use: &SiteUse| {
            let catalogue_name = name_catalogue.get_name(name_number);
            format!(
                "{{\"name\": {}, \"kind\": \"{}\", \"extension\": \"{}\", {}",
                write_json_string(catalogue_name.php_name),
                catalogue_name.name_kind.find_kind_word(),
                name_catalogue.extension_names[catalogue_name.extension_number as usize],
                self.write_json_use(site_use)
            )
        };
        let missing_texts = self
            .missing_items
            .iter()
            .map(|(name_number, site_use)| write_name(*name_number, site_use) + "}");
        let optional_texts =
            self.optional_items
                .iter()
                .map(|(name_number, site_use, other_way)| {
                    let way_name = match other_way {
                        OtherWay::BehindCheck => "check",
                        OtherWay::DeclaredHere => "declared",
                    };
                    write_name(*name_number, site_use)
                        + &format!(", \"other_way\": \"{way_name}\"}}")
                });
        let mode_texts = self.mode_items.iter().map(|(mode_name, site_use)| {
            format!(
                "{{\"name\": {}, {}}}",
                write_json_string(mode_name),
                self.write_json_use(site_use)
            )
        });
        let unread_texts = self.unread_items.iter().map(|unread_item| {
            format!(
                "{{\"file\": {}, \"line\": {}, \"reason\": {}}}",
                write_json_string(&unread_item.file_path.to_string_lossy()),
                unread_item
                    .line_number
                    .map_or("null".to_string(), |line_number| line_number.to_string()),
                write_json_string(&unread_item.reason_text)
            )
        });
        let mut json_text = format!("{{\n  \"files_read\": {},\n", self.file_items.len());
        for (list_name, item_texts, list_end) in [
            ("missing", missing_texts.collect::<Vec<_>>(), ","),
            ("missing_with_another_way", optional_texts.collect(), ","),
            ("compiler_mode", mode_texts.collect(), ","),
            ("not_read", unread_texts.collect(), ""),
        ] {
            let _ = write!(json_text, "  \"{list_name}\": [");
            for (item_index, item_text) in item_texts.iter().enumerate() {
                let item_start = if item_index == 0 { "\n    " } else { ",\n    " };
                let _ = write!(json_text, "{item_start}{item_text}");
            }
            let inner_end = if item_texts.is_empty() { "" } else { "\n  " };
            let _ = writeln!(json_text, "{inner_end}]{list_end}");
        }
        json_text.push_str("}\n");
        json_text
    }

    fn write_json_use(&self, site_use: &SiteUse) -> String {
        let shown_place = site_use.first_open_place.unwrap_or(site_use.first_place);
        format!(
            "\"files\": {}, \"first_file\": {}, \"first_line\": {}",
            site_use.file_count,
            write_json_string(&self.file_items[shown_place.file_index].0.to_string_lossy()),
            shown_place.line_number
        )
    }
}

/// How the site uses each of PHP's names that nphp lacks, in the
/// catalogue's order.
fn collect_site_uses(
    name_catalogue: &NameCatalogue,
    file_items: &[(PathBuf, FileFindings)],
) -> BTreeMap<PhpNameNumber, SiteUse> {
    let scoped_declarations: HashSet<&(PhpNameKind, Vec<u8>)> = file_items
        .iter()
        .flat_map(|(_, file_findings)| &file_findings.declared_scoped_names)
        .collect();
    let mut presence_map = HashMap::new();
    let mut site_uses: BTreeMap<PhpNameNumber, SiteUse> = BTreeMap::new();
    for (file_index, (_, file_findings)) in file_items.iter().enumerate() {
        let mut counted_numbers = HashSet::new();
        for name_use in &file_findings.name_uses {
            let name_number = name_use.name_number;
            let is_site_name = name_use.scoped_number.is_some_and(|scoped_number| {
                scoped_declarations.contains(&file_findings.scoped_names[scoped_number as usize])
            });
            if is_site_name
                || *presence_map
                    .entry(name_number)
                    .or_insert_with(|| name_catalogue.is_name_present(name_number))
            {
                continue;
            }
            let create_place = |line_number| SitePlace {
                file_index,
                line_number,
            };
            let first_place = create_place(name_use.first_line);
            let first_open_place = name_use.first_open_line.map(create_place);
            let site_use = site_uses.entry(name_number).or_insert(SiteUse {
                file_count: 0,
                first_place,
                first_open_place,
            });
            if counted_numbers.insert(name_number) {
                site_use.file_count += 1;
            }
            // The same name twice in a file, once with its namespace.
            site_use.first_place = find_earlier_place(site_use.first_place, first_place);
            site_use.first_open_place = match (site_use.first_open_place, first_open_place) {
                (Some(known_place), Some(new_place)) => {
                    Some(find_earlier_place(known_place, new_place))
                }
                (known_place, new_place) => known_place.or(new_place),
            };
        }
    }
    site_uses
}

fn find_earlier_place(known_place: SitePlace, new_place: SitePlace) -> SitePlace {
    if (new_place.file_index, new_place.line_number)
        < (known_place.file_index, known_place.line_number)
    {
        new_place
    } else {
        known_place
    }
}

/// `3 functions, 1 class`.
fn write_kind_counts(
    name_catalogue: &NameCatalogue,
    name_numbers: impl Iterator<Item = PhpNameNumber>,
) -> String {
    let mut kind_counts = [0_u32; PhpNameKind::ALL_KINDS.len()];
    for name_number in name_numbers {
        kind_counts[name_catalogue.get_name(name_number).name_kind as usize] += 1;
    }
    PhpNameKind::ALL_KINDS
        .into_iter()
        .zip(kind_counts)
        .filter(|(_, kind_count)| *kind_count > 0)
        .map(|(name_kind, kind_count)| {
            let kind_word = if kind_count == 1 {
                name_kind.find_kind_word()
            } else {
                name_kind.find_plural_word()
            };
            format!("{kind_count} {kind_word}")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn write_file_count(file_count: u32) -> String {
    if file_count == 1 {
        "1 file".to_string()
    } else {
        format!("{file_count} files")
    }
}

/// A path as text for a terminal: no byte of a hostile name does anything
/// there.
fn show_path(file_path: &Path) -> String {
    if file_path.as_os_str().is_empty() {
        return ".".to_string();
    }
    let mut path_text = String::new();
    for path_character in file_path.to_string_lossy().chars() {
        if path_character.is_control() {
            path_text.extend(path_character.escape_default());
        } else {
            path_text.push(path_character);
        }
    }
    path_text
}

fn write_json_string(plain_text: &str) -> String {
    let mut json_string = String::from("\"");
    for text_character in plain_text.chars() {
        match text_character {
            '"' | '\\' => {
                json_string.push('\\');
                json_string.push(text_character);
            }
            '\0'..='\u{1f}' => {
                let _ = write!(json_string, "\\u{:04x}", text_character as u32);
            }
            _ => json_string.push(text_character),
        }
    }
    json_string.push('"');
    json_string
}
