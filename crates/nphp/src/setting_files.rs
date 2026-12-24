//! The settings a script starts with (epic 16, #126, story 4): PHP's
//! built-in values, then an ini file (`-c`, or `PHPRC`), the ini files
//! of the folders `PHP_INI_SCAN_DIR` names, and `-d name=value`, as
//! `php` reads them; `-n` reads no ini file. Interpreter mode reads them
//! when the script starts; `nphp compile` when it compiles, and writes
//! them into the program, which reads no ini file when it runs.
//!
//! An ini file is read as PHP reads one: `name = value` lines, comments
//! after `;`, sections, quoted strings, `${VARIABLE}`, the words `On`,
//! `Off`, `yes`, `no`, `true`, `false`, `none` and `null`, and the
//! constants `E_ALL` and the others of `error_reporting` with `|`, `&`,
//! `^`, `~`, `!` and parentheses. A line nphp can't read yet (an array,
//! `name[] = ...`, or another constant of PHP's) stops nphp with its
//! message, and so does a setting of PHP's that nphp doesn't have yet
//! given a value other than PHP's built-in one (epic 30, #140).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::php_messages::find_level_constant;
use nphp_extension::SettingDescription;

use crate::php_settings::{
    CLI_CONFIG_ITEMS, CLI_FIRST_COUNT, OWN_SETTING_COUNT, OwnSetting, check_same_value,
    find_php_setting, read_int_number, write_settings_record,
};

/// The names of PHP 8.5.13's constants, one a line, sorted.
const PHP_CONSTANT_NAMES: &str = include_str!("php_constant_names.txt");

/// The options of the command line about settings: `-n`, `-c <path>`,
/// `-d name=value`, in the order given.
#[derive(Debug, Default, Clone)]
pub struct SettingOptions {
    pub ignores_files: bool,
    pub ini_path: Option<String>,
    pub define_items: Vec<String>,
}

impl SettingOptions {
    /// Takes the option `argument_text` (with its value, which may be the
    /// next argument): `Ok(true)` when it is one of these, `Ok(false)`
    /// when not, `Err` with nphp's message when its value is missing.
    pub fn take_option(
        &mut self,
        argument_text: &str,
        next_argument: &mut impl Iterator<Item = String>,
    ) -> Result<bool, String> {
        let (option_name, attached_value) = match argument_text {
            "-n" | "--no-php-ini" => {
                self.ignores_files = true;
                return Ok(true);
            }
            "-c" | "--php-ini" | "-d" | "--define" => (argument_text, None),
            _ if argument_text.starts_with("-c") => ("-c", Some(&argument_text[2..])),
            _ if argument_text.starts_with("-d") => ("-d", Some(&argument_text[2..])),
            _ => return Ok(false),
        };
        let option_value = match attached_value {
            Some(attached_value) => attached_value.to_string(),
            None => next_argument
                .next()
                .ok_or_else(|| format!("nphp: {option_name} takes a value"))?,
        };
        if matches!(option_name, "-c" | "--php-ini") {
            self.ini_path = Some(option_value);
        } else {
            self.define_items.push(option_value);
        }
        Ok(true)
    }
}

/// The settings a script starts with.
#[derive(Debug, Clone, PartialEq)]
pub struct StartSettings {
    /// The values of the settings nphp has itself, by [`OwnSetting`].
    pub own_values: [Option<Vec<u8>>; OWN_SETTING_COUNT],
    /// The configuration's entries, in the order read (the last of a
    /// name counts): what `get_cfg_var` gives.
    pub entry_items: Vec<(Vec<u8>, Vec<u8>)>,
    /// PHP's warnings about the settings, printed when the script starts
    /// ("in Unknown on line 0"): a `memory_limit` not well written, or
    /// below the memory a script holds at its start (then PHP's built-in
    /// limit stays).
    pub start_warning_items: Vec<String>,
    /// The ini file read, as a full path (`php_ini_loaded_file`).
    pub loaded_file: Option<String>,
    /// The files of the scanned folders, as `php_ini_scanned_files`
    /// gives them.
    pub scanned_files: Option<String>,
}

/// The settings of this run, read once when nphp starts.
static START_SETTINGS: OnceLock<StartSettings> = OnceLock::new();

/// Keeps the settings of this run (the first time only).
pub fn keep_start_settings(start_settings: StartSettings) {
    let _ = START_SETTINGS.set(start_settings);
}

/// The settings of this run: PHP's built-in ones when nothing was read.
pub fn find_start_settings() -> &'static StartSettings {
    START_SETTINGS.get_or_init(StartSettings::create_built_in)
}

impl StartSettings {
    /// PHP's settings on the command line with no ini file (`php -n`).
    pub fn create_built_in() -> StartSettings {
        let mut start_settings = StartSettings {
            own_values: Default::default(),
            entry_items: Vec::new(),
            start_warning_items: Vec::new(),
            loaded_file: None,
            scanned_files: None,
        };
        start_settings.add_cli_entries(&CLI_CONFIG_ITEMS[..CLI_FIRST_COUNT]);
        start_settings.add_cli_entries(&CLI_CONFIG_ITEMS[CLI_FIRST_COUNT..]);
        start_settings.apply_entries();
        start_settings
    }

    /// Adds these of [`CLI_CONFIG_ITEMS`] to the configuration.
    fn add_cli_entries(&mut self, cli_items: &[(&str, &str)]) {
        for (entry_name, entry_value) in cli_items {
            self.entry_items.push((
                entry_name.as_bytes().to_vec(),
                entry_value.as_bytes().to_vec(),
            ));
        }
    }

    /// Reads the settings as `php` does with these options and this
    /// environment; `Err` with nphp's message for what it can't read.
    pub fn read_settings(setting_options: &SettingOptions) -> Result<StartSettings, String> {
        let mut start_settings = StartSettings {
            own_values: Default::default(),
            entry_items: Vec::new(),
            start_warning_items: Vec::new(),
            loaded_file: None,
            scanned_files: None,
        };
        start_settings.add_cli_entries(&CLI_CONFIG_ITEMS[..CLI_FIRST_COUNT]);
        if !setting_options.ignores_files {
            let ini_place = setting_options.ini_path.clone().or_else(|| {
                std::env::var("PHPRC")
                    .ok()
                    .filter(|place| !place.is_empty())
            });
            if let Some(ini_file) = ini_place.as_deref().and_then(find_ini_file) {
                // A file that can't be read is left out, as PHP does.
                if let Ok(file_bytes) = std::fs::read(&ini_file) {
                    let loaded_file = expand_file_path(&ini_file);
                    start_settings.read_ini_text(&file_bytes, &loaded_file)?;
                    start_settings
                        .entry_items
                        .push((b"cfg_file_path".to_vec(), loaded_file.clone().into_bytes()));
                    start_settings.loaded_file = Some(loaded_file);
                }
            }
            start_settings.read_scanned_files()?;
        }
        start_settings.add_cli_entries(&CLI_CONFIG_ITEMS[CLI_FIRST_COUNT..]);
        let mut define_text = Vec::new();
        for define_item in &setting_options.define_items {
            append_define_line(define_item, &mut define_text);
        }
        start_settings.read_ini_text(&define_text, "-d")?;
        start_settings.apply_entries();
        start_settings.check_fixed_settings()?;
        Ok(start_settings)
    }

    /// The value of the configuration's entry `entry_name`.
    pub fn find_entry(&self, entry_name: &[u8]) -> Option<&[u8]> {
        self.entry_items
            .iter()
            .rev()
            .find(|(item_name, _)| item_name == entry_name)
            .map(|(_, entry_value)| entry_value.as_slice())
    }

    /// The value a setting of an extension starts with: the last one the
    /// configuration gives that the setting takes, or its own.
    pub fn find_extension_value(
        &'static self,
        setting_description: &SettingDescription,
    ) -> Option<&'static [u8]> {
        self.entry_items
            .iter()
            .rev()
            .find(|(entry_name, _)| entry_name == setting_description.setting_name.as_bytes())
            .map(|(_, entry_value)| entry_value.as_slice())
            .filter(|entry_value| setting_description.takes_value(entry_value))
            .or(setting_description.default_value)
    }

    /// The block a compiled program carries
    /// ([`crate::php_settings::SettingsBlock`]).
    pub fn write_block(&self) -> Vec<u8> {
        let mut block_bytes = Vec::new();
        let mut add_bytes = |added_bytes: &[u8]| block_bytes.extend_from_slice(added_bytes);
        for own_value in &self.own_values {
            write_settings_record(own_value.as_deref(), &mut add_bytes);
        }
        write_settings_record(
            self.loaded_file.as_deref().map(str::as_bytes),
            &mut add_bytes,
        );
        write_settings_record(
            self.scanned_files.as_deref().map(str::as_bytes),
            &mut add_bytes,
        );
        for (entry_name, entry_value) in &self.entry_items {
            write_settings_record(Some(entry_name), &mut add_bytes);
            write_settings_record(Some(entry_value), &mut add_bytes);
        }
        block_bytes
    }

    /// Whether these are PHP's built-in settings, so a compiled program
    /// needs no block.
    pub fn is_built_in(&self) -> bool {
        *self == StartSettings::create_built_in()
    }

    /// The values of nphp's own settings, from the entries.
    fn apply_entries(&mut self) {
        for own_setting in OwnSetting::ALL_SETTINGS {
            self.own_values[own_setting as usize] = self
                .find_entry(own_setting.find_setting_name().as_bytes())
                .map(<[u8]>::to_vec)
                .or_else(|| own_setting.find_built_in_value().map(<[u8]>::to_vec));
        }
        self.start_warning_items.clear();
        let Some(limit_value) = self
            .find_entry(OwnSetting::MemoryLimit.find_setting_name().as_bytes())
            .map(<[u8]>::to_vec)
        else {
            return;
        };
        let limit_value = limit_value.as_slice();
        let (limit_bytes, quantity_warning) =
            crate::php_settings::read_quantity(limit_value, false);
        let mut warning_text = String::new();
        if let Some(quantity_warning) = quantity_warning {
            let _ = crate::php_settings::write_limit_warning(
                quantity_warning,
                limit_value,
                &mut warning_text,
            );
            self.start_warning_items
                .push(core::mem::take(&mut warning_text));
        }
        let usage_bytes = crate::script_memory::MEMORY_CHUNK_SIZE;
        if limit_bytes != u64::MAX && limit_bytes < usage_bytes {
            let _ = crate::php_settings::write_failed_limit(
                limit_bytes,
                usage_bytes,
                &mut warning_text,
            );
            self.start_warning_items.push(warning_text);
            self.own_values[OwnSetting::MemoryLimit as usize] = OwnSetting::MemoryLimit
                .find_built_in_value()
                .map(<[u8]>::to_vec);
        }
    }

    /// Refuses a setting of PHP's that nphp doesn't have yet, given a
    /// value other than PHP's built-in one.
    fn check_fixed_settings(&self) -> Result<(), String> {
        for (entry_name, entry_value) in &self.entry_items {
            if OwnSetting::find_own_setting(entry_name).is_some() {
                continue;
            }
            let Some(php_setting) = find_php_setting(entry_name) else {
                continue;
            };
            if !check_same_value(php_setting.built_in_value, entry_value) {
                return Err(format!(
                    "nphp: error: the setting \"{}\" with the value \"{}\" is not supported by nphp yet: nphp has PHP's built-in value of it",
                    String::from_utf8_lossy(entry_name),
                    String::from_utf8_lossy(entry_value),
                ));
            }
        }
        Ok(())
    }

    /// Reads the ini files of the folders `PHP_INI_SCAN_DIR` names (`:`
    /// between them), each folder's in the order of their names.
    fn read_scanned_files(&mut self) -> Result<(), String> {
        let Ok(scan_folders) = std::env::var("PHP_INI_SCAN_DIR") else {
            return Ok(());
        };
        let mut scanned_text = String::new();
        for scan_folder in scan_folders.split(':').filter(|folder| !folder.is_empty()) {
            let Ok(folder_entries) = std::fs::read_dir(scan_folder) else {
                continue;
            };
            let mut file_names: Vec<Vec<u8>> = folder_entries
                .filter_map(Result::ok)
                .map(|folder_entry| {
                    use std::os::unix::ffi::OsStrExt as _;
                    folder_entry.file_name().as_bytes().to_vec()
                })
                .filter(|file_name| file_name.ends_with(b".ini"))
                .collect();
            file_names.sort();
            for file_name in file_names {
                let file_path = format!("{scan_folder}/{}", String::from_utf8_lossy(&file_name));
                if !Path::new(&file_path).is_file() {
                    continue;
                }
                let Ok(file_bytes) = std::fs::read(&file_path) else {
                    continue;
                };
                self.read_ini_text(&file_bytes, &file_path)?;
                if !scanned_text.is_empty() {
                    scanned_text.push_str(",\n");
                }
                scanned_text.push_str(&file_path);
            }
        }
        if !scanned_text.is_empty() {
            scanned_text.push('\n');
            self.scanned_files = Some(scanned_text);
        }
        Ok(())
    }

    /// Reads the entries of an ini file's text (`file_label` names it in
    /// nphp's messages).
    fn read_ini_text(&mut self, ini_text: &[u8], file_label: &str) -> Result<(), String> {
        let mut ini_reader = IniReader {
            ini_text,
            byte_offset: 0,
            line_number: 1,
        };
        let mut is_skipped_section = false;
        loop {
            ini_reader.skip_spaces(true);
            let Some(first_byte) = ini_reader.peek_byte() else {
                return Ok(());
            };
            let statement_line = ini_reader.line_number;
            let refuse_line = |line_number: u32| {
                format!(
                    "nphp: error: nphp can't read this line of an ini file yet in {file_label} on line {line_number}"
                )
            };
            match first_byte {
                b';' => ini_reader.skip_line(),
                b'[' => {
                    let section_line = ini_reader.take_line();
                    let section_text = section_line
                        .split(|&line_byte| line_byte == b';')
                        .next()
                        .unwrap_or_default()
                        .trim_ascii();
                    let Some(section_name) = section_text
                        .strip_prefix(b"[")
                        .and_then(|section_rest| section_rest.strip_suffix(b"]"))
                    else {
                        return Err(refuse_line(statement_line));
                    };
                    // The sections of a folder or a host are for PHP's
                    // web servers, not its command line.
                    let lower_name = section_name.to_ascii_lowercase();
                    is_skipped_section =
                        lower_name.starts_with(b"path=") || lower_name.starts_with(b"host=");
                }
                _ => {
                    let line_start = ini_reader.byte_offset;
                    let entry_name = ini_reader.take_entry_name();
                    // PHP's syntax error: a byte a name can't have.
                    let name_bytes = ini_reader.ini_text[line_start..]
                        .split(|name_byte| b"=;\n".contains(name_byte))
                        .next()
                        .unwrap_or_default();
                    if name_bytes
                        .iter()
                        .any(|name_byte| b"\"(){}$!~&|^[]".contains(name_byte))
                    {
                        return Err(refuse_line(statement_line));
                    }
                    let Some(entry_name) = entry_name else {
                        // A line with no `=`: nothing to set.
                        continue;
                    };
                    if entry_name.is_empty() {
                        return Err(refuse_line(statement_line));
                    }
                    let entry_value = ini_reader
                        .take_entry_value()
                        .ok_or_else(|| refuse_line(statement_line))?;
                    if !is_skipped_section {
                        self.entry_items.push((entry_name, entry_value));
                    }
                }
            }
        }
    }
}

/// The ini file `-c` or `PHPRC` gives: the file, or in a folder
/// `php-cli.ini`, else `php.ini`.
fn find_ini_file(ini_place: &str) -> Option<PathBuf> {
    let place_path = Path::new(ini_place);
    if place_path.is_dir() {
        ["php-cli.ini", "php.ini"]
            .iter()
            .map(|file_name| place_path.join(file_name))
            .find(|file_path| file_path.is_file())
    } else if place_path.is_file() {
        Some(place_path.to_path_buf())
    } else {
        None
    }
}

/// A file's full path, as PHP names the ini file it read: from the
/// working folder, with `.` and `..` worked out, links kept.
fn expand_file_path(file_path: &Path) -> String {
    let full_path = if file_path.is_absolute() {
        file_path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|working_folder| working_folder.join(file_path))
            .unwrap_or_else(|_| file_path.to_path_buf())
    };
    let mut part_items: Vec<String> = Vec::new();
    for path_part in full_path.to_string_lossy().split('/') {
        match path_part {
            "" | "." => {}
            ".." => {
                part_items.pop();
            }
            path_part => part_items.push(path_part.to_string()),
        }
    }
    format!("/{}", part_items.join("/"))
}

/// The line PHP's command line makes of `-d name=value`: `name=1` for a
/// name alone; the value in quotes when it starts with a byte that is
/// not a letter, a digit or a quote.
fn append_define_line(define_item: &str, define_text: &mut Vec<u8>) {
    match define_item.split_once('=') {
        Some((setting_name, setting_value)) => {
            define_text.extend_from_slice(setting_name.as_bytes());
            define_text.push(b'=');
            let is_quoted = setting_value.bytes().next().is_some_and(|first_byte| {
                !first_byte.is_ascii_alphanumeric() && first_byte != b'"' && first_byte != b'\''
            });
            if is_quoted {
                define_text.push(b'"');
            }
            define_text.extend_from_slice(setting_value.as_bytes());
            if is_quoted {
                define_text.push(b'"');
            }
        }
        None => {
            define_text.extend_from_slice(define_item.as_bytes());
            define_text.extend_from_slice(b"=1");
        }
    }
    define_text.push(b'\n');
}

/// A piece of a value: text (quoted or not), or an operator of an
/// expression.
#[derive(Debug)]
enum ValuePiece {
    Text(Vec<u8>, bool),
    Operator(u8),
}

/// Reads an ini file's text.
struct IniReader<'text> {
    ini_text: &'text [u8],
    byte_offset: usize,
    line_number: u32,
}

impl IniReader<'_> {
    fn peek_byte(&self) -> Option<u8> {
        self.ini_text.get(self.byte_offset).copied()
    }

    fn take_byte(&mut self) -> Option<u8> {
        let taken_byte = self.peek_byte()?;
        self.byte_offset += 1;
        if taken_byte == b'\n' {
            self.line_number += 1;
        }
        Some(taken_byte)
    }

    /// Skips spaces and tabs, and the ends of lines too when
    /// `takes_lines`.
    fn skip_spaces(&mut self, takes_lines: bool) {
        while let Some(next_byte) = self.peek_byte() {
            match next_byte {
                b' ' | b'\t' | b'\r' => {}
                b'\n' if takes_lines => {}
                _ => return,
            }
            self.take_byte();
        }
    }

    fn skip_line(&mut self) {
        let _ = self.take_line();
    }

    /// The rest of the line, which is taken with its end.
    fn take_line(&mut self) -> &[u8] {
        let line_start = self.byte_offset;
        while let Some(next_byte) = self.peek_byte()
            && next_byte != b'\n'
        {
            self.take_byte();
        }
        let line_end = self.byte_offset;
        self.take_byte();
        &self.ini_text[line_start..line_end]
    }

    /// The name before `=`, trimmed; `None` for a line with no `=`,
    /// which is taken.
    fn take_entry_name(&mut self) -> Option<Vec<u8>> {
        let name_start = self.byte_offset;
        while let Some(next_byte) = self.peek_byte() {
            match next_byte {
                b'=' => {
                    let entry_name = self.ini_text[name_start..self.byte_offset].trim_ascii();
                    self.take_byte();
                    return Some(entry_name.to_vec());
                }
                b'\n' | b';' => break,
                _ => {
                    self.take_byte();
                }
            }
        }
        self.skip_line();
        None
    }

    /// The value after `=`, to the end of the line (a quoted string may
    /// go on over lines) or a comment; `None` for one nphp can't read.
    fn take_entry_value(&mut self) -> Option<Vec<u8>> {
        let mut value_pieces = Vec::new();
        loop {
            self.skip_spaces(false);
            match self.peek_byte() {
                None => break,
                Some(b'\n') => {
                    self.take_byte();
                    break;
                }
                Some(b';') => {
                    self.skip_line();
                    break;
                }
                Some(b'"') => {
                    self.take_byte();
                    value_pieces.push(ValuePiece::Text(self.take_double_quoted()?, true));
                }
                Some(b'\'') => {
                    self.take_byte();
                    let text_start = self.byte_offset;
                    while self.peek_byte()? != b'\'' {
                        self.take_byte();
                    }
                    let quoted_text = self.ini_text[text_start..self.byte_offset].to_vec();
                    self.take_byte();
                    value_pieces.push(ValuePiece::Text(quoted_text, true));
                }
                Some(operator_byte @ (b'|' | b'&' | b'^' | b'~' | b'!' | b'(' | b')')) => {
                    self.take_byte();
                    value_pieces.push(ValuePiece::Operator(operator_byte));
                }
                Some(b'=') => return None,
                Some(_) => value_pieces.push(ValuePiece::Text(self.take_raw_text()?, false)),
            }
        }
        create_entry_value(value_pieces)
    }

    /// Text that is not quoted, to a quote, an operator, a comment or the
    /// line's end, with its spaces at the end taken off and
    /// `${VARIABLE}` worked out.
    fn take_raw_text(&mut self) -> Option<Vec<u8>> {
        let mut raw_text = Vec::new();
        while let Some(next_byte) = self.peek_byte() {
            match next_byte {
                b'\n' | b';' | b'"' | b'\'' | b'|' | b'&' | b'^' | b'~' | b'!' | b'(' | b')'
                | b'=' => break,
                b'$' if self.ini_text.get(self.byte_offset + 1) == Some(&b'{') => {
                    raw_text.extend_from_slice(&self.take_variable()?);
                }
                _ => {
                    self.take_byte();
                    raw_text.push(next_byte);
                }
            }
        }
        let trimmed_length = raw_text.trim_ascii_end().len();
        raw_text.truncate(trimmed_length);
        Some(raw_text)
    }

    /// A string in double quotes, after its first quote: `\"` and `\\`
    /// give the second byte, `${VARIABLE}` is worked out.
    fn take_double_quoted(&mut self) -> Option<Vec<u8>> {
        let mut quoted_text = Vec::new();
        loop {
            match self.peek_byte()? {
                b'"' => {
                    self.take_byte();
                    return Some(quoted_text);
                }
                b'\\' if matches!(self.ini_text.get(self.byte_offset + 1), Some(b'"' | b'\\')) => {
                    self.take_byte();
                    quoted_text.push(self.take_byte()?);
                }
                b'$' if self.ini_text.get(self.byte_offset + 1) == Some(&b'{') => {
                    quoted_text.extend_from_slice(&self.take_variable()?);
                }
                _ => quoted_text.push(self.take_byte()?),
            }
        }
    }

    /// `${NAME}` or `${NAME:-default}`: the environment variable's value
    /// (the default, or nothing, when it has none).
    fn take_variable(&mut self) -> Option<Vec<u8>> {
        self.byte_offset += 2;
        let name_start = self.byte_offset;
        while self.peek_byte()? != b'}' {
            if self.peek_byte()? == b'\n' {
                return None;
            }
            self.take_byte();
        }
        let variable_text = &self.ini_text[name_start..self.byte_offset];
        self.take_byte();
        let (variable_name, default_value) = match variable_text
            .windows(2)
            .position(|byte_pair| byte_pair == b":-")
        {
            Some(split_offset) => (
                &variable_text[..split_offset],
                Some(&variable_text[split_offset + 2..]),
            ),
            None => (variable_text, None),
        };
        use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
        let variable_value = std::env::var_os(std::ffi::OsStr::from_bytes(variable_name))
            .map(std::ffi::OsString::into_vec)
            .filter(|variable_value| default_value.is_none() || !variable_value.is_empty());
        Some(
            variable_value
                .or_else(|| default_value.map(<[u8]>::to_vec))
                .unwrap_or_default(),
        )
    }
}

/// The value the pieces after `=` give: an expression's number, a word
/// of PHP's (`On`, `none`) or a constant, or the texts one after the
/// other; `None` for one nphp can't read.
fn create_entry_value(value_pieces: Vec<ValuePiece>) -> Option<Vec<u8>> {
    if value_pieces
        .iter()
        .any(|value_piece| matches!(value_piece, ValuePiece::Operator(_)))
    {
        let mut piece_index = 0;
        let expression_number = evaluate_expression(&value_pieces, &mut piece_index, 0)?;
        if piece_index != value_pieces.len() {
            return None;
        }
        return Some(expression_number.to_string().into_bytes());
    }
    if let [ValuePiece::Text(raw_text, false)] = value_pieces.as_slice() {
        let lower_text = raw_text.to_ascii_lowercase();
        match lower_text.as_slice() {
            b"on" | b"yes" | b"true" => return Some(b"1".to_vec()),
            b"off" | b"no" | b"false" | b"none" | b"null" => return Some(Vec::new()),
            _ => {}
        }
        if let Some(constant_number) = read_constant(raw_text)? {
            return Some(constant_number.to_string().into_bytes());
        }
    }
    let mut entry_value = Vec::new();
    for value_piece in value_pieces {
        if let ValuePiece::Text(piece_text, _) = value_piece {
            entry_value.extend_from_slice(&piece_text);
        }
    }
    Some(entry_value)
}

/// A constant's number for an ini file: `Some(Some(n))` for those of
/// `error_reporting`, `Some(None)` for a word that is no constant,
/// `None` for another constant of PHP's, which nphp can't read yet.
fn read_constant(word_bytes: &[u8]) -> Option<Option<i64>> {
    if let Some(level_number) = find_level_constant(word_bytes) {
        return Some(Some(level_number));
    }
    if crate::value_rules::find_sorted_line(PHP_CONSTANT_NAMES, word_bytes) {
        return None;
    }
    Some(None)
}

/// An expression of an ini file, from `value_pieces[*piece_index]`: its
/// operators `|`, `&` and `^` all bind alike, from the left, as PHP's;
/// the number is kept in a C `int`.
fn evaluate_expression(
    value_pieces: &[ValuePiece],
    piece_index: &mut usize,
    nesting_depth: u32,
) -> Option<i64> {
    let mut left_number = evaluate_operand(value_pieces, piece_index, nesting_depth)?;
    while let Some(ValuePiece::Operator(operator_byte @ (b'|' | b'&' | b'^'))) =
        value_pieces.get(*piece_index)
    {
        *piece_index += 1;
        let right_number = evaluate_operand(value_pieces, piece_index, nesting_depth)?;
        left_number = match operator_byte {
            b'|' => left_number | right_number,
            b'&' => left_number & right_number,
            _ => left_number ^ right_number,
        };
    }
    Some(i64::from(left_number as i32))
}

/// The deepest an expression nests (`(`, `~`, `!`): deeper is refused,
/// where PHP runs out of memory, so that a hostile ini file can't use up
/// nphp's stack.
const MAX_NESTING_DEPTH: u32 = 1_000;

fn evaluate_operand(
    value_pieces: &[ValuePiece],
    piece_index: &mut usize,
    nesting_depth: u32,
) -> Option<i64> {
    if nesting_depth >= MAX_NESTING_DEPTH {
        return None;
    }
    let inner_depth = nesting_depth + 1;
    let value_piece = value_pieces.get(*piece_index)?;
    *piece_index += 1;
    match value_piece {
        ValuePiece::Operator(b'~') => Some(i64::from(
            !(evaluate_operand(value_pieces, piece_index, inner_depth)? as i32),
        )),
        ValuePiece::Operator(b'!') => Some(i64::from(
            evaluate_operand(value_pieces, piece_index, inner_depth)? == 0,
        )),
        ValuePiece::Operator(b'(') => {
            let inner_number = evaluate_expression(value_pieces, piece_index, inner_depth)?;
            match value_pieces.get(*piece_index) {
                Some(ValuePiece::Operator(b')')) => {
                    *piece_index += 1;
                    Some(inner_number)
                }
                _ => None,
            }
        }
        ValuePiece::Operator(_) => None,
        ValuePiece::Text(operand_text, is_quoted) => {
            if !is_quoted && let Some(constant_number) = read_constant(operand_text)? {
                return Some(constant_number);
            }
            Some(read_int_number(operand_text))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_entries(ini_text: &str) -> Result<Vec<(String, String)>, String> {
        let mut start_settings = StartSettings::create_built_in();
        let built_in_count = start_settings.entry_items.len();
        start_settings.read_ini_text(ini_text.as_bytes(), "test.ini")?;
        Ok(start_settings.entry_items[built_in_count..]
            .iter()
            .map(|(entry_name, entry_value)| {
                (
                    String::from_utf8_lossy(entry_name).into_owned(),
                    String::from_utf8_lossy(entry_value).into_owned(),
                )
            })
            .collect())
    }

    #[test]
    fn read_values_as_php_does() {
        let entry_items = read_entries(
            "; comment\n[PHP]\nmemory_limit = 64M ; trailing\nerror_reporting = E_ALL & ~E_DEPRECATED\ndisplay_errors = Off\nraw = hello world  \ndq = \"quoted ; value\"\nsq = 'single ; q'\non = yes\nnone = none\nnum = -1\nexpr = 1 | 4 & 2\nnot = ~E_ALL\nparen = (1|2)&2\nunknown = FOO_BAR | 1\ncat = a \"b\" c\nesc = \"a\\\"b\\\\c\\n\"\nmulti = \"x\ny\"\nnoeq\n[PATH=/x]\nskipped = 1\n[other]\nafter = 2\n",
        )
        .expect("the file is read");
        let expected_items = [
            ("memory_limit", "64M"),
            ("error_reporting", "22527"),
            ("display_errors", ""),
            ("raw", "hello world"),
            ("dq", "quoted ; value"),
            ("sq", "single ; q"),
            ("on", "1"),
            ("none", ""),
            ("num", "-1"),
            ("expr", "0"),
            ("not", "-30720"),
            ("paren", "2"),
            ("unknown", "1"),
            ("cat", "abc"),
            ("esc", "a\"b\\c\\n"),
            ("multi", "x\ny"),
            ("after", "2"),
        ];
        let found_items: Vec<(&str, &str)> = entry_items
            .iter()
            .map(|(entry_name, entry_value)| (entry_name.as_str(), entry_value.as_str()))
            .collect();
        assert_eq!(found_items, expected_items);
    }

    #[test]
    fn refuse_what_nphp_cant_read() {
        for ini_text in [
            "a[] = 1\n",
            "a = PHP_INT_MAX\n",
            "a = b = c\n",
            "a = \"open\n",
            "a = (1\n",
            "[open\n",
            "= 1\n",
        ] {
            assert!(read_entries(ini_text).is_err(), "{ini_text:?}");
        }
    }

    #[test]
    fn quote_define_values_as_php_does() {
        let mut define_text = Vec::new();
        for define_item in ["a=1", "b=-1", "c", "d=E_ALL&~E_NOTICE", "e="] {
            append_define_line(define_item, &mut define_text);
        }
        assert_eq!(
            String::from_utf8_lossy(&define_text),
            "a=1\nb=\"-1\"\nc=1\nd=E_ALL&~E_NOTICE\ne=\n"
        );
    }
}
