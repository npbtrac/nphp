//! `getopt()`, ported from php-src's `PHP_FUNCTION(getopt)`
//! (`ext/standard/basic_functions.c`) and `php_getopt()` (`main/getopt.c`):
//! the options of `$_SERVER['argv']`.

use nphp_ext_api::nphp_runtime::{ArrayKey, PhpArray, PhpString, PhpValue};
use nphp_ext_api::{NativeContext, NativeContextShortcut, NativeResult};

/// `getopt(string $short_options, array $long_options = [], &$rest_index =
/// null): array|false`
pub fn run_getopt(native_context: &mut dyn NativeContext) -> NativeResult {
    let short_options = native_context.read_string_argument(0);
    let long_option_value = if native_context.is_argument_passed(1) {
        native_context.read_argument(1).resolve_reference()
    } else {
        PhpValue::Null
    };
    let has_rest_index = native_context.is_argument_passed(2);
    if has_rest_index {
        native_context.write_reference_argument(2, PhpValue::Int(1));
    }
    // The request's own $_SERVER['argv'] (PG(http_globals): what the script
    // assigns to $_SERVER doesn't change it), else the global $argv as it
    // is now. The command line has the first, when `variables_order` has
    // S; the web server has neither.
    let sapi_request = native_context
        .get_extension_state()
        .get_state::<nphp_ext_api::sapi_request::SapiState>()
        .sapi_request
        .clone();
    let has_server_argv = sapi_request.is_command_line()
        && native_context
            .read_ini_value("variables_order")
            .is_none_or(|variables_order| variables_order.get_byte_slice().contains(&b'S'));
    let server_argv = has_server_argv.then(|| {
        PhpValue::Array(PhpArray::create_list(
            sapi_request
                .argv_items
                .iter()
                .map(|argument_bytes| PhpValue::String(PhpString::from(argument_bytes.as_slice())))
                .collect(),
        ))
    });
    let argv_value = match server_argv {
        Some(argv_value) => argv_value,
        None => match native_context.read_global_variable(b"argv") {
            Some(argv_value) => argv_value.resolve_reference(),
            None => return Ok(PhpValue::Bool(false)),
        },
    };
    let PhpValue::Array(argv_array) = argv_value else {
        return Ok(PhpValue::Bool(false));
    };
    let mut argument_items = Vec::with_capacity(argv_array.get_length());
    for (_, argument_value) in argv_array.iterate_entry_items() {
        let argument_text =
            native_context.convert_to_string(&argument_value.resolve_reference())?;
        // estrdup(): a C string, up to its first NUL byte.
        let argument_bytes = argument_text.get_byte_slice();
        let text_end = argument_bytes
            .iter()
            .position(|argument_byte| *argument_byte == 0)
            .unwrap_or(argument_bytes.len());
        argument_items.push(argument_bytes[..text_end].to_vec());
    }
    let mut option_items = parse_short_options(short_options.get_byte_slice());
    if let PhpValue::Array(long_array) = &long_option_value {
        for (_, long_value) in long_array.iterate_entry_items() {
            let long_text = native_context.convert_to_string(&long_value.resolve_reference())?;
            let long_bytes = long_text.get_byte_slice();
            let text_end = long_bytes
                .iter()
                .position(|long_byte| *long_byte == 0)
                .unwrap_or(long_bytes.len());
            let mut option_name = long_bytes[..text_end].to_vec();
            let mut parameter_need = 0;
            if option_name.last() == Some(&b':') {
                parameter_need += 1;
                option_name.pop();
                if option_name.last() == Some(&b':') {
                    parameter_need += 1;
                    option_name.pop();
                }
            }
            option_items.push(OptionSpec {
                option_char: 0,
                option_name: Some(option_name),
                parameter_need,
            });
        }
    }
    let mut option_parser = OptionParser {
        argument_items: &argument_items,
        option_items: &option_items,
        argument_index: 1,
        char_index: 0,
        is_in_group: false,
        option_index: None,
    };
    let mut result_array = PhpArray::create_empty();
    loop {
        let (parsed_char, option_value) = match option_parser.parse_next_option() {
            ParsedOption::Finished => break,
            ParsedOption::Invalid => continue,
            ParsedOption::Found(parsed_char, option_value) => (parsed_char, option_value),
        };
        let option_name = if parsed_char == 0 {
            option_parser
                .option_index
                .and_then(|option_index| option_items[option_index].option_name.clone())
                .unwrap_or_default()
        } else if parsed_char == 1 {
            vec![b'-']
        } else {
            vec![parsed_char]
        };
        let entry_value = match option_value {
            Some(value_bytes) => PhpValue::String(PhpString::from(value_bytes)),
            None => PhpValue::Bool(false),
        };
        let entry_key = match parse_option_number(&option_name) {
            Some(option_number) => ArrayKey::Int(option_number),
            None => ArrayKey::String(PhpString::from(option_name)),
        };
        match result_array.get_value_mut(&entry_key) {
            Some(PhpValue::Array(existing_array)) => {
                let _ = existing_array.push_value(entry_value);
            }
            Some(existing_value) => {
                let mut value_list = PhpArray::create_empty();
                let _ = value_list.push_value(std::mem::take(existing_value));
                let _ = value_list.push_value(entry_value);
                *existing_value = PhpValue::Array(value_list);
            }
            None => result_array.set_value(entry_key, entry_value),
        }
    }
    if has_rest_index {
        native_context
            .write_reference_argument(2, PhpValue::Int(option_parser.argument_index as i64));
    }
    Ok(PhpValue::Array(result_array))
}

/// One option `php_getopt()` knows (php-src's `opt_struct`): a letter, or
/// a long name with `option_char` 0; `parameter_need` is 0 (no value), 1
/// (a value) or 2 (an optional value).
struct OptionSpec {
    option_char: u8,
    option_name: Option<Vec<u8>>,
    parameter_need: u8,
}

/// What one step of `php_getopt()` gives.
enum ParsedOption {
    Found(u8, Option<Vec<u8>>),
    /// `PHP_GETOPT_INVALID_ARG`: an unknown option or a missing value.
    Invalid,
    /// `EOF`: no more options.
    Finished,
}

/// php-src's `php_getopt()`, with its state (`optind`, `optchr`, `dash`
/// and `php_optidx`).
struct OptionParser<'parse> {
    argument_items: &'parse [Vec<u8>],
    option_items: &'parse [OptionSpec],
    argument_index: usize,
    char_index: usize,
    is_in_group: bool,
    option_index: Option<usize>,
}

impl OptionParser<'_> {
    fn parse_next_option(&mut self) -> ParsedOption {
        self.option_index = None;
        let argument_count = self.argument_items.len();
        if self.argument_index >= argument_count {
            return ParsedOption::Finished;
        }
        let current_argument = &self.argument_items[self.argument_index];
        let read_byte = |byte_index: usize| current_argument.get(byte_index).copied().unwrap_or(0);
        if !self.is_in_group && (read_byte(0) != b'-' || read_byte(1) == 0) {
            return ParsedOption::Finished;
        }
        let mut value_start;
        if read_byte(0) == b'-' && read_byte(1) == b'-' {
            // `--` alone ends the options.
            if read_byte(2) == 0 {
                self.argument_index += 1;
                return ParsedOption::Finished;
            }
            let long_text = &current_argument[2..];
            // php-src looks for the `=` before the last byte only: in
            // `--name=` the name is `name=`.
            let searched_text = &long_text[..long_text.len() - 1];
            let (name_length, has_equals) = match searched_text
                .iter()
                .position(|text_byte| *text_byte == b'=')
            {
                Some(equals_index) => (equals_index, true),
                None => (long_text.len(), false),
            };
            let name_bytes = &long_text[..name_length];
            let Some(option_index) = self
                .option_items
                .iter()
                .position(|option_spec| option_spec.option_name.as_deref() == Some(name_bytes))
            else {
                self.argument_index += 1;
                return ParsedOption::Invalid;
            };
            self.option_index = Some(option_index);
            self.char_index = 0;
            self.is_in_group = false;
            value_start = 2 + usize::from(has_equals) + name_length;
        } else {
            if !self.is_in_group {
                self.is_in_group = true;
                self.char_index = 1;
            }
            if read_byte(self.char_index) == b':' {
                self.is_in_group = false;
                self.argument_index += 1;
                return ParsedOption::Invalid;
            }
            value_start = 1 + self.char_index;
        }
        let option_index = match self.option_index {
            Some(option_index) => option_index,
            None => {
                let option_letter = read_byte(self.char_index);
                match self.option_items.iter().position(|option_spec| {
                    option_spec.option_char != 0 && option_spec.option_char == option_letter
                }) {
                    Some(option_index) => option_index,
                    None => {
                        if read_byte(self.char_index + 1) == 0 {
                            self.is_in_group = false;
                            self.argument_index += 1;
                        } else {
                            self.char_index += 1;
                        }
                        return ParsedOption::Invalid;
                    }
                }
            }
        };
        self.option_index = Some(option_index);
        let option_spec = &self.option_items[option_index];
        if option_spec.parameter_need > 0 {
            self.is_in_group = false;
            if read_byte(value_start) == 0 {
                self.argument_index += 1;
                if self.argument_index == argument_count {
                    if option_spec.parameter_need == 1 {
                        return ParsedOption::Invalid;
                    }
                } else if option_spec.parameter_need == 1 {
                    let option_value = self.argument_items[self.argument_index].clone();
                    self.argument_index += 1;
                    return ParsedOption::Found(option_spec.option_char, Some(option_value));
                }
                return ParsedOption::Found(option_spec.option_char, None);
            }
            if read_byte(value_start) == b'=' {
                value_start += 1;
            }
            let option_value = current_argument[value_start..].to_vec();
            self.argument_index += 1;
            return ParsedOption::Found(option_spec.option_char, Some(option_value));
        }
        // Several letters in one argument (`-ab`), not for long options.
        if value_start >= 2 && !(read_byte(0) == b'-' && read_byte(1) == b'-') {
            if read_byte(self.char_index + 1) == 0 {
                self.is_in_group = false;
                self.argument_index += 1;
            } else {
                self.char_index += 1;
            }
        } else {
            self.argument_index += 1;
        }
        ParsedOption::Found(option_spec.option_char, None)
    }
}

/// php-src's `parse_opts()`: letters and digits, each followed by `:`
/// (a value) or `::` (an optional value); it stops at anything else.
fn parse_short_options(option_bytes: &[u8]) -> Vec<OptionSpec> {
    let mut option_items = Vec::new();
    let mut byte_index = 0;
    while let Some(option_char) = option_bytes.get(byte_index).copied()
        && option_char.is_ascii_alphanumeric()
    {
        byte_index += 1;
        let mut parameter_need = 0;
        if option_bytes.get(byte_index) == Some(&b':') {
            parameter_need = 1;
            byte_index += 1;
            if option_bytes.get(byte_index) == Some(&b':') {
                parameter_need = 2;
                byte_index += 1;
            }
        }
        option_items.push(OptionSpec {
            option_char,
            option_name: None,
            parameter_need,
        });
    }
    option_items
}

/// The int key of an option name that is an integer string (not `0x`, and
/// not with a leading zero), as `is_numeric_string()` sees it.
fn parse_option_number(option_name: &[u8]) -> Option<i64> {
    if option_name.len() > 1 && option_name[0] == b'0' {
        return None;
    }
    let trimmed_text = std::str::from_utf8(option_name).ok()?;
    let trimmed_text = trimmed_text
        .trim_start_matches([' ', '\t', '\n', '\r', '\x0B', '\x0C'])
        .trim_end_matches([' ', '\t', '\n', '\r', '\x0B', '\x0C']);
    let digit_text = trimmed_text
        .strip_prefix(['-', '+'])
        .unwrap_or(trimmed_text);
    if digit_text.is_empty()
        || !digit_text
            .bytes()
            .all(|digit_byte| digit_byte.is_ascii_digit())
    {
        return None;
    }
    trimmed_text.parse::<i64>().ok()
}
