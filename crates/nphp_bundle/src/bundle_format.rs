//! The bundle file layout, its writer and its reader.
//!
//! A bundle is laid out so that it is used in place, straight from the
//! file's bytes (or a read-only memory map of them), with no pointers to
//! fix up: every reference is an offset from the start of the file.
//! Numbers are little-endian.
//!
//! ```text
//! preamble (48 bytes)
//!   magic "NPHPBNDL"            8 bytes
//!   format version              u32
//!   reserved, 0                 u32
//!   header offset, length       u64, u64
//!   entry table offset, count   u64, u64
//! header                         what the files were compiled with:
//!   nphp version                u32 length + bytes
//!   PHP version                 u32 length + bytes
//!   unit format version         u32
//!   compile settings            u32 count, then name and value, each
//!                               u32 length + bytes, sorted by name
//! entry table (56 bytes each, sorted by path, paths unique)
//!   path offset, length         u64, u64
//!   kind                        u64: 1 a PHP file, 2 another file
//!   source offset, length       u64, u64: the file's original bytes
//!   unit offset, length         u64, u64: its compiled unit (none for 2)
//! paths, sources and units       each starting on an 8-byte boundary
//! content hash                   SHA-256 of every byte before it
//! ```
//!
//! The same files and settings always give byte-identical bundles: the
//! entries are sorted, and nothing that varies between builds (a time, a
//! machine, an absolute path) is written.

use std::collections::BTreeMap;

use nphp_compiler::bytecode::CompiledScript;
use nphp_compiler::unit_file::{
    UNIT_FORMAT_VERSION, UnitSetting, load_compiled_script, save_compiled_script,
};
use sha2::{Digest, Sha256};

/// The version of the bundle layout; raise it when the layout changes.
pub const BUNDLE_FORMAT_VERSION: u32 = 1;

/// The first bytes of a bundle.
const BUNDLE_MAGIC: &[u8; 8] = b"NPHPBNDL";
const PREAMBLE_SIZE: usize = 48;
const ENTRY_SIZE: usize = 56;
const HASH_SIZE: usize = 32;
const SCRIPT_KIND_TAG: u64 = 1;
const DATA_KIND_TAG: u64 = 2;

/// What every file of a bundle was compiled with. Bundles are only used
/// together, and by an nphp, when these agree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleSetting {
    pub nphp_version: String,
    /// The PHP version the files were parsed as (`8.5`).
    pub php_version: String,
    /// `nphp_compiler::unit_file::UNIT_FORMAT_VERSION`.
    pub unit_format_version: u32,
    /// The settings that change how a file compiles (`short_open_tag`),
    /// as name and value, sorted by name.
    pub compile_setting_items: Vec<(String, String)>,
}

impl BundleSetting {
    /// This nphp's settings, for the given PHP version.
    pub fn create_current(php_version: &str) -> Self {
        let unit_setting = UnitSetting::create_current(php_version);
        Self {
            nphp_version: unit_setting.nphp_version,
            php_version: unit_setting.php_version,
            unit_format_version: UNIT_FORMAT_VERSION,
            // nphp always reads `<?` as PHP's default `short_open_tag=1`
            // does.
            compile_setting_items: vec![("short_open_tag".to_string(), "1".to_string())],
        }
    }

    /// The settings a saved unit of this bundle was compiled with.
    pub fn create_unit_setting(&self) -> UnitSetting {
        UnitSetting {
            nphp_version: self.nphp_version.clone(),
            php_version: self.php_version.clone(),
        }
    }

    /// How `other_setting` differs from this one, or `None` when they
    /// agree: the first difference, for a message.
    pub fn describe_difference(&self, other_setting: &BundleSetting) -> Option<String> {
        if self.nphp_version != other_setting.nphp_version {
            return Some(format!(
                "nphp {}, not {}",
                other_setting.nphp_version, self.nphp_version
            ));
        }
        if self.php_version != other_setting.php_version {
            return Some(format!(
                "PHP {}, not {}",
                other_setting.php_version, self.php_version
            ));
        }
        if self.unit_format_version != other_setting.unit_format_version {
            return Some(format!(
                "bytecode format {}, not {}",
                other_setting.unit_format_version, self.unit_format_version
            ));
        }
        if self.compile_setting_items != other_setting.compile_setting_items {
            for (setting_name, own_value) in &self.compile_setting_items {
                let other_value = other_setting
                    .compile_setting_items
                    .iter()
                    .find(|(other_name, _)| other_name == setting_name)
                    .map(|(_, other_value)| other_value.as_str());
                if other_value != Some(own_value.as_str()) {
                    return Some(format!(
                        "{setting_name}={}, not {setting_name}={own_value}",
                        other_value.unwrap_or("(unset)")
                    ));
                }
            }
            let (setting_name, other_value) =
                other_setting
                    .compile_setting_items
                    .iter()
                    .find(|(other_name, _)| {
                        !self
                            .compile_setting_items
                            .iter()
                            .any(|(own_name, _)| own_name == other_name)
                    })?;
            return Some(format!(
                "{setting_name}={other_value}, which is not set here"
            ));
        }
        None
    }
}

/// Why a bundle couldn't be written or read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleError {
    pub error_message: String,
}

impl BundleError {
    pub fn create_error(error_message: impl Into<String>) -> Self {
        Self {
            error_message: error_message.into(),
        }
    }
}

impl std::fmt::Display for BundleError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.error_message)
    }
}

impl std::error::Error for BundleError {}

/// What a file of a bundle is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// A PHP file: its source and its compiled unit.
    ScriptFile,
    /// Another file (an image, a stylesheet, a translation): its bytes.
    DataFile,
}

/// Collects the files of a bundle, then writes it.
pub struct BundleBuilder {
    bundle_setting: BundleSetting,
    pending_entry_map: BTreeMap<Vec<u8>, PendingEntry>,
}

impl BundleBuilder {
    pub fn new(bundle_setting: BundleSetting) -> Self {
        Self {
            bundle_setting,
            pending_entry_map: BTreeMap::new(),
        }
    }

    /// Adds a PHP file: its path relative to the compiled folder, its
    /// original bytes and its compiled unit.
    pub fn add_script_entry(
        &mut self,
        relative_path: &[u8],
        source_bytes: Vec<u8>,
        compiled_script: &CompiledScript,
    ) -> Result<(), BundleError> {
        let unit_bytes =
            save_compiled_script(compiled_script, &self.bundle_setting.create_unit_setting());
        self.add_pending_entry(
            relative_path,
            PendingEntry {
                entry_kind: EntryKind::ScriptFile,
                source_bytes,
                unit_bytes,
            },
        )
    }

    /// Adds a file that is not compiled, with its bytes.
    pub fn add_data_entry(
        &mut self,
        relative_path: &[u8],
        source_bytes: Vec<u8>,
    ) -> Result<(), BundleError> {
        self.add_pending_entry(
            relative_path,
            PendingEntry {
                entry_kind: EntryKind::DataFile,
                source_bytes,
                unit_bytes: Vec::new(),
            },
        )
    }

    pub fn count_entries(&self) -> usize {
        self.pending_entry_map.len()
    }

    /// The bundle's bytes.
    pub fn write_bundle_bytes(self) -> Vec<u8> {
        let mut header_bytes = Vec::new();
        push_length_bytes(
            &mut header_bytes,
            self.bundle_setting.nphp_version.as_bytes(),
        );
        push_length_bytes(
            &mut header_bytes,
            self.bundle_setting.php_version.as_bytes(),
        );
        header_bytes.extend_from_slice(&self.bundle_setting.unit_format_version.to_le_bytes());
        let mut setting_items = self.bundle_setting.compile_setting_items.clone();
        setting_items.sort();
        header_bytes.extend_from_slice(&(setting_items.len() as u32).to_le_bytes());
        for (setting_name, setting_value) in &setting_items {
            push_length_bytes(&mut header_bytes, setting_name.as_bytes());
            push_length_bytes(&mut header_bytes, setting_value.as_bytes());
        }

        let entry_count = self.pending_entry_map.len();
        let header_offset = PREAMBLE_SIZE;
        let table_offset = align_offset(header_offset + header_bytes.len());
        let mut blob_offset = table_offset + entry_count * ENTRY_SIZE;
        let mut table_bytes = Vec::with_capacity(entry_count * ENTRY_SIZE);
        let mut blob_part_items: Vec<&[u8]> = Vec::with_capacity(entry_count * 3);
        let reserve_blob = |part_bytes: &'_ [u8], blob_offset: &mut usize| {
            let part_offset = align_offset(*blob_offset);
            *blob_offset = part_offset + part_bytes.len();
            part_offset
        };
        for (relative_path, pending_entry) in &self.pending_entry_map {
            let path_offset = reserve_blob(relative_path, &mut blob_offset);
            let source_offset = reserve_blob(&pending_entry.source_bytes, &mut blob_offset);
            let unit_offset = reserve_blob(&pending_entry.unit_bytes, &mut blob_offset);
            let kind_tag = match pending_entry.entry_kind {
                EntryKind::ScriptFile => SCRIPT_KIND_TAG,
                EntryKind::DataFile => DATA_KIND_TAG,
            };
            for field_value in [
                path_offset as u64,
                relative_path.len() as u64,
                kind_tag,
                source_offset as u64,
                pending_entry.source_bytes.len() as u64,
                unit_offset as u64,
                pending_entry.unit_bytes.len() as u64,
            ] {
                table_bytes.extend_from_slice(&field_value.to_le_bytes());
            }
            blob_part_items.push(relative_path);
            blob_part_items.push(&pending_entry.source_bytes);
            blob_part_items.push(&pending_entry.unit_bytes);
        }

        let mut bundle_bytes = Vec::with_capacity(blob_offset + HASH_SIZE);
        bundle_bytes.extend_from_slice(BUNDLE_MAGIC);
        bundle_bytes.extend_from_slice(&BUNDLE_FORMAT_VERSION.to_le_bytes());
        bundle_bytes.extend_from_slice(&0u32.to_le_bytes());
        for field_value in [
            header_offset as u64,
            header_bytes.len() as u64,
            table_offset as u64,
            entry_count as u64,
        ] {
            bundle_bytes.extend_from_slice(&field_value.to_le_bytes());
        }
        bundle_bytes.extend_from_slice(&header_bytes);
        bundle_bytes.resize(table_offset, 0);
        bundle_bytes.extend_from_slice(&table_bytes);
        for part_bytes in blob_part_items {
            bundle_bytes.resize(align_offset(bundle_bytes.len()), 0);
            bundle_bytes.extend_from_slice(part_bytes);
        }
        let content_hash = Sha256::digest(&bundle_bytes);
        bundle_bytes.extend_from_slice(&content_hash);
        bundle_bytes
    }

    fn add_pending_entry(
        &mut self,
        relative_path: &[u8],
        pending_entry: PendingEntry,
    ) -> Result<(), BundleError> {
        check_relative_path(relative_path).map_err(BundleError::create_error)?;
        if self.pending_entry_map.contains_key(relative_path) {
            return Err(BundleError::create_error(format!(
                "{} is added twice",
                String::from_utf8_lossy(relative_path)
            )));
        }
        self.pending_entry_map
            .insert(relative_path.to_vec(), pending_entry);
        Ok(())
    }
}

/// A file of an open bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundleEntry<'a> {
    /// Its path relative to the compiled folder, `/`-separated.
    pub relative_path: &'a [u8],
    pub entry_kind: EntryKind,
    /// Its original bytes.
    pub source_bytes: &'a [u8],
    /// Its saved compiled unit; empty for [`EntryKind::DataFile`].
    pub unit_bytes: &'a [u8],
}

impl BundleEntry<'_> {
    /// The file's compiled unit, loaded from the bundle.
    pub fn load_compiled_script(
        &self,
        unit_setting: &UnitSetting,
    ) -> Result<CompiledScript, BundleError> {
        if self.entry_kind != EntryKind::ScriptFile {
            return Err(BundleError::create_error(format!(
                "{} is not a PHP file of the bundle",
                String::from_utf8_lossy(self.relative_path)
            )));
        }
        load_compiled_script(self.unit_bytes, unit_setting).map_err(|format_error| {
            BundleError::create_error(format!(
                "{}: {}",
                String::from_utf8_lossy(self.relative_path),
                format_error.error_message
            ))
        })
    }
}

/// An open bundle, read in place from its bytes. Everything in it was
/// checked by [`open_bundle`].
#[derive(Debug, Clone)]
pub struct BundleView<'a> {
    bundle_bytes: &'a [u8],
    bundle_setting: BundleSetting,
    table_offset: usize,
    entry_count: usize,
}

impl<'a> BundleView<'a> {
    /// The bundle's bytes, whole.
    pub fn get_bundle_bytes(&self) -> &'a [u8] {
        self.bundle_bytes
    }

    pub fn get_setting(&self) -> &BundleSetting {
        &self.bundle_setting
    }

    pub fn count_entries(&self) -> usize {
        self.entry_count
    }

    /// The entry at `entry_index` (in path order).
    pub fn read_entry(&self, entry_index: usize) -> Option<BundleEntry<'a>> {
        if entry_index >= self.entry_count {
            return None;
        }
        let field_offset = self.table_offset + entry_index * ENTRY_SIZE;
        let read_field = |field_index: usize| {
            read_u64_at(self.bundle_bytes, field_offset + field_index * 8)
                .and_then(|field_value| usize::try_from(field_value).ok())
        };
        let slice_range = |offset_index: usize| {
            let part_offset = read_field(offset_index)?;
            let part_length = read_field(offset_index + 1)?;
            self.bundle_bytes
                .get(part_offset..part_offset.checked_add(part_length)?)
        };
        let entry_kind = match read_field(2)? as u64 {
            SCRIPT_KIND_TAG => EntryKind::ScriptFile,
            _ => EntryKind::DataFile,
        };
        Some(BundleEntry {
            relative_path: slice_range(0)?,
            entry_kind,
            source_bytes: slice_range(3)?,
            unit_bytes: slice_range(5)?,
        })
    }

    /// The entry for `relative_path`, if the bundle holds that file.
    pub fn find_entry(&self, relative_path: &[u8]) -> Option<BundleEntry<'a>> {
        self.read_entry(self.find_entry_index(relative_path)?)
    }

    /// The index of the entry for `relative_path`, if the bundle holds
    /// that file.
    pub fn find_entry_index(&self, relative_path: &[u8]) -> Option<usize> {
        let entry_index = self.find_lower_bound(relative_path);
        let found_entry = self.read_entry(entry_index)?;
        (found_entry.relative_path == relative_path).then_some(entry_index)
    }

    /// Whether `folder_path` (relative, `/`-separated) is a folder of the
    /// bundle: some file's path starts with it and a `/`. The empty path
    /// is the bundle's top folder.
    pub fn is_folder_path(&self, folder_path: &[u8]) -> bool {
        if folder_path.is_empty() {
            return true;
        }
        let folder_prefix = [folder_path, b"/"].concat();
        self.read_entry(self.find_lower_bound(&folder_prefix))
            .is_some_and(|bundle_entry| bundle_entry.relative_path.starts_with(&folder_prefix))
    }

    /// The names directly in the folder `folder_path` (empty for the top
    /// folder), files and folders, sorted and each once.
    pub fn list_folder_names(&self, folder_path: &[u8]) -> Vec<Vec<u8>> {
        let folder_prefix = if folder_path.is_empty() {
            Vec::new()
        } else {
            [folder_path, b"/"].concat()
        };
        let mut name_items: Vec<Vec<u8>> = Vec::new();
        let mut entry_index = self.find_lower_bound(&folder_prefix);
        while let Some(bundle_entry) = self.read_entry(entry_index) {
            let Some(rest_path) = bundle_entry.relative_path.strip_prefix(&folder_prefix[..])
            else {
                break;
            };
            let child_name = match rest_path.iter().position(|path_byte| *path_byte == b'/') {
                Some(slash_index) => &rest_path[..slash_index],
                None => rest_path,
            };
            if name_items.last().map(Vec::as_slice) != Some(child_name) {
                name_items.push(child_name.to_vec());
            }
            entry_index += 1;
        }
        // `a.txt` sorts between the files of folder `a` (`a/x`) and `a0`,
        // so a name can come back after another one; keep each once.
        name_items.sort();
        name_items.dedup();
        name_items
    }

    /// Every entry, in path order.
    pub fn list_entries(&self) -> impl Iterator<Item = BundleEntry<'a>> + '_ {
        (0..self.entry_count).filter_map(|entry_index| self.read_entry(entry_index))
    }

    /// The SHA-256 of the bundle's content, which ends the file.
    pub fn get_content_hash(&self) -> &'a [u8] {
        &self.bundle_bytes[self.bundle_bytes.len() - HASH_SIZE..]
    }

    /// [`Self::get_content_hash`] in lowercase hexadecimal.
    pub fn format_content_hash(&self) -> String {
        self.get_content_hash()
            .iter()
            .map(|hash_byte| format!("{hash_byte:02x}"))
            .collect()
    }

    /// An error unless the bundle was compiled with `expected_setting`.
    pub fn check_setting(&self, expected_setting: &BundleSetting) -> Result<(), BundleError> {
        match expected_setting.describe_difference(&self.bundle_setting) {
            None => Ok(()),
            Some(difference_text) => Err(BundleError::create_error(format!(
                "the bundle was compiled with {difference_text}; compile it again"
            ))),
        }
    }
}

impl<'a> BundleView<'a> {
    /// A view of bytes [`open_bundle`] already checked, from what it read
    /// from them (see [`Self::get_table_layout`]), without checking them
    /// again.
    pub(crate) fn create_checked_view(
        bundle_bytes: &'a [u8],
        bundle_setting: BundleSetting,
        table_layout: (usize, usize),
    ) -> BundleView<'a> {
        BundleView {
            bundle_bytes,
            bundle_setting,
            table_offset: table_layout.0,
            entry_count: table_layout.1,
        }
    }

    /// Where the entry table starts, and how many entries it has.
    pub(crate) fn get_table_layout(&self) -> (usize, usize) {
        (self.table_offset, self.entry_count)
    }

    /// The index of the first entry whose path is not less than
    /// `relative_path` (`entry_count` when there is none).
    fn find_lower_bound(&self, relative_path: &[u8]) -> usize {
        let mut low_index = 0;
        let mut high_index = self.entry_count;
        while low_index < high_index {
            let middle_index = low_index + (high_index - low_index) / 2;
            let is_less = self
                .read_entry(middle_index)
                .is_some_and(|middle_entry| middle_entry.relative_path < relative_path);
            if is_less {
                low_index = middle_index + 1;
            } else {
                high_index = middle_index;
            }
        }
        low_index
    }
}

/// Opens a bundle from its bytes, checking all of it: the format version,
/// the content hash, and that every offset, length and path is valid.
pub fn open_bundle(bundle_bytes: &[u8]) -> Result<BundleView<'_>, BundleError> {
    if bundle_bytes.len() < PREAMBLE_SIZE + HASH_SIZE || !bundle_bytes.starts_with(BUNDLE_MAGIC) {
        return Err(BundleError::create_error("not an nphp bundle"));
    }
    let format_version = read_u32_at(bundle_bytes, 8).unwrap_or(0);
    if format_version != BUNDLE_FORMAT_VERSION {
        return Err(BundleError::create_error(format!(
            "bundle format {format_version}, but this nphp reads format {BUNDLE_FORMAT_VERSION}; compile it again"
        )));
    }
    let content_end = bundle_bytes.len() - HASH_SIZE;
    if Sha256::digest(&bundle_bytes[..content_end]).as_slice() != &bundle_bytes[content_end..] {
        return Err(BundleError::create_error(
            "the bundle is damaged (its content hash doesn't match)",
        ));
    }
    let content_bytes = &bundle_bytes[..content_end];
    let damaged_error =
        |what_text: &str| BundleError::create_error(format!("the bundle is damaged ({what_text})"));
    let read_size = |field_offset: usize| {
        read_u64_at(content_bytes, field_offset)
            .and_then(|field_value| usize::try_from(field_value).ok())
    };
    let (Some(header_offset), Some(header_length), Some(table_offset), Some(entry_count)) =
        (read_size(16), read_size(24), read_size(32), read_size(40))
    else {
        return Err(damaged_error("a size is too large"));
    };
    let header_bytes = header_offset
        .checked_add(header_length)
        .filter(|_| header_offset >= PREAMBLE_SIZE)
        .and_then(|header_end| content_bytes.get(header_offset..header_end))
        .ok_or_else(|| damaged_error("the header is out of range"))?;
    let bundle_setting =
        read_bundle_setting(header_bytes).ok_or_else(|| damaged_error("the header"))?;
    let table_length = entry_count
        .checked_mul(ENTRY_SIZE)
        .ok_or_else(|| damaged_error("too many entries"))?;
    let table_end = table_offset
        .checked_add(table_length)
        .filter(|table_end| table_offset >= PREAMBLE_SIZE && *table_end <= content_end)
        .ok_or_else(|| damaged_error("the entry table is out of range"))?;
    let bundle_view = BundleView {
        bundle_bytes,
        bundle_setting,
        table_offset,
        entry_count,
    };
    let mut previous_path: Option<&[u8]> = None;
    for entry_index in 0..entry_count {
        let field_offset = table_offset + entry_index * ENTRY_SIZE;
        let kind_tag = read_u64_at(content_bytes, field_offset + 16).unwrap_or(0);
        if kind_tag != SCRIPT_KIND_TAG && kind_tag != DATA_KIND_TAG {
            return Err(damaged_error("an entry of an unknown kind"));
        }
        for range_index in [0usize, 3, 5] {
            let part_offset = read_size(field_offset + range_index * 8);
            let part_length = read_size(field_offset + range_index * 8 + 8);
            let is_in_range = match (part_offset, part_length) {
                (Some(part_offset), Some(part_length)) => part_offset
                    .checked_add(part_length)
                    .is_some_and(|part_end| part_offset >= table_end && part_end <= content_end),
                _ => false,
            };
            if !is_in_range {
                return Err(damaged_error("an entry is out of range"));
            }
        }
        let Some(bundle_entry) = bundle_view.read_entry(entry_index) else {
            return Err(damaged_error("an entry is out of range"));
        };
        if bundle_entry.entry_kind == EntryKind::DataFile && !bundle_entry.unit_bytes.is_empty() {
            return Err(damaged_error("a file that isn't PHP has a unit"));
        }
        check_relative_path(bundle_entry.relative_path)
            .map_err(|path_error| damaged_error(&path_error))?;
        if previous_path.is_some_and(|previous_path| previous_path >= bundle_entry.relative_path) {
            return Err(damaged_error("the entries are not sorted by path"));
        }
        previous_path = Some(bundle_entry.relative_path);
    }
    Ok(bundle_view)
}

/// An error unless `relative_path` is a path a bundle can hold: relative,
/// `/`-separated, with no empty, `.` or `..` part and no NUL byte.
pub fn check_relative_path(relative_path: &[u8]) -> Result<(), String> {
    let shown_path = String::from_utf8_lossy(relative_path);
    if relative_path.is_empty() {
        return Err("an empty path".to_string());
    }
    if relative_path.contains(&0) {
        return Err(format!("the path {shown_path:?} has a NUL byte"));
    }
    for path_part in relative_path.split(|path_byte| *path_byte == b'/') {
        if path_part.is_empty() || path_part == b"." || path_part == b".." {
            return Err(format!(
                "the path {shown_path:?} is not a plain relative path"
            ));
        }
    }
    Ok(())
}

struct PendingEntry {
    entry_kind: EntryKind,
    source_bytes: Vec<u8>,
    unit_bytes: Vec<u8>,
}

fn align_offset(byte_offset: usize) -> usize {
    byte_offset.div_ceil(8) * 8
}

fn push_length_bytes(output_bytes: &mut Vec<u8>, value_bytes: &[u8]) {
    output_bytes.extend_from_slice(&(value_bytes.len() as u32).to_le_bytes());
    output_bytes.extend_from_slice(value_bytes);
}

fn read_u32_at(input_bytes: &[u8], byte_offset: usize) -> Option<u32> {
    let field_bytes = input_bytes.get(byte_offset..byte_offset.checked_add(4)?)?;
    Some(u32::from_le_bytes(field_bytes.try_into().ok()?))
}

fn read_u64_at(input_bytes: &[u8], byte_offset: usize) -> Option<u64> {
    let field_bytes = input_bytes.get(byte_offset..byte_offset.checked_add(8)?)?;
    Some(u64::from_le_bytes(field_bytes.try_into().ok()?))
}

/// Reads the header; `None` when it is damaged.
fn read_bundle_setting(header_bytes: &[u8]) -> Option<BundleSetting> {
    let mut read_position = 0usize;
    let read_text = |read_position: &mut usize| -> Option<String> {
        let text_length = usize::try_from(read_u32_at(header_bytes, *read_position)?).ok()?;
        let text_start = *read_position + 4;
        let text_bytes = header_bytes.get(text_start..text_start.checked_add(text_length)?)?;
        *read_position = text_start + text_length;
        String::from_utf8(text_bytes.to_vec()).ok()
    };
    let nphp_version = read_text(&mut read_position)?;
    let php_version = read_text(&mut read_position)?;
    let unit_format_version = read_u32_at(header_bytes, read_position)?;
    let setting_count = read_u32_at(header_bytes, read_position + 4)?;
    read_position += 8;
    let mut compile_setting_items = Vec::new();
    for _ in 0..setting_count {
        // Each setting takes at least 8 bytes, so a huge count fails here
        // after reading what is there, never allocating for it.
        let setting_name = read_text(&mut read_position)?;
        let setting_value = read_text(&mut read_position)?;
        compile_setting_items.push((setting_name, setting_value));
    }
    if read_position != header_bytes.len() {
        return None;
    }
    Some(BundleSetting {
        nphp_version,
        php_version,
        unit_format_version,
        compile_setting_items,
    })
}
