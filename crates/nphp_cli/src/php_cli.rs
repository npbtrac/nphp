//! `nphp` as a drop-in `php` command: PHP's command-line syntax
//! (php-src's `sapi/cli/php_cli.c`), with its options, messages and exit
//! codes.
//!
//! ```text
//! nphp [options] [-f] <file> [--] [args...]
//! nphp [options] -r <code> [--] [args...]
//! nphp [options] [-B <begin_code>] -R <code> [-E <end_code>] [--] [args...]
//! nphp [options] [-B <begin_code>] -F <file> [-E <end_code>] [--] [args...]
//! nphp [options] -S <addr>:<port> [-t docroot] [router]
//! nphp [options] -- [args...]
//! ```

use std::io::{Read, Write};
use std::process::ExitCode;

use nphp_syntax::PhpVersion;
use nphp_vm::VmSetting;

use crate::ini_loading::{IniSource, load_ini_configuration};
use crate::run_command::{
    FATAL_EXIT_CODE, PrepareFailure, ScriptSource, execute_script_file, execute_script_source,
    prepare_script,
};

/// One option of PHP's CLI: its letter (or a number for long-only
/// options), whether it takes a value (2: an optional `=value`), and its
/// long name.
pub(crate) struct CliOptionSpec {
    option_char: u8,
    value_kind: u8,
    long_name: &'static str,
}

/// php-src's `OPTIONS` table, in its order (the order matters: a long
/// name is found by scanning it).
const OPTION_SPEC_ITEMS: &[CliOptionSpec] = &[
    spec_option(b'a', 0, "interactive"),
    spec_option(b'B', 1, "process-begin"),
    spec_option(b'C', 0, "no-chdir"),
    spec_option(b'c', 1, "php-ini"),
    spec_option(b'd', 1, "define"),
    spec_option(b'E', 1, "process-end"),
    spec_option(b'e', 0, "profile-info"),
    spec_option(b'F', 1, "process-file"),
    spec_option(b'f', 1, "file"),
    spec_option(b'h', 0, "help"),
    spec_option(b'i', 0, "info"),
    spec_option(b'l', 0, "syntax-check"),
    spec_option(b'm', 0, "modules"),
    spec_option(b'n', 0, "no-php-ini"),
    spec_option(b'q', 0, "no-header"),
    spec_option(b'R', 1, "process-code"),
    spec_option(b'H', 0, "hide-args"),
    spec_option(b'r', 1, "run"),
    spec_option(b's', 0, "syntax-highlight"),
    spec_option(b's', 0, "syntax-highlighting"),
    spec_option(b'S', 1, "server"),
    spec_option(b't', 1, "docroot"),
    spec_option(b'w', 0, "strip"),
    spec_option(b'?', 0, "usage"),
    spec_option(b'v', 0, "version"),
    spec_option(10, 1, "rf"),
    spec_option(10, 1, "rfunction"),
    spec_option(11, 1, "rc"),
    spec_option(11, 1, "rclass"),
    spec_option(12, 1, "re"),
    spec_option(12, 1, "rextension"),
    spec_option(13, 1, "rz"),
    spec_option(13, 1, "rzendextension"),
    spec_option(14, 1, "ri"),
    spec_option(14, 1, "rextinfo"),
    spec_option(15, 2, "ini"),
    spec_option(16, 1, "repeat"),
];

pub(crate) const fn spec_option(
    option_char: u8,
    value_kind: u8,
    long_name: &'static str,
) -> CliOptionSpec {
    CliOptionSpec {
        option_char,
        value_kind,
        long_name,
    }
}

/// What `php_getopt()` gives back.
pub(crate) enum ParsedOption {
    /// An option and its value.
    Found(u8, Option<Vec<u8>>),
    /// A bad option; the message was printed.
    Invalid,
    /// No more options (the script, `--`, or the end).
    Finished,
}

/// php-src's `php_getopt()`: options of one letter (grouped as `-nq`,
/// with values as `-dX`, `-d X` or `-d=X`) and long ones (`--define X`,
/// `--define=X`); stops at the first argument that isn't an option.
pub(crate) struct OptionParser<'arg> {
    pub(crate) arg_items: &'arg [Vec<u8>],
    pub(crate) arg_index: usize,
    char_index: usize,
    is_in_group: bool,
    /// The program's options (php's, or php-cgi's).
    option_spec_items: &'static [CliOptionSpec],
    /// Whether a bad option is reported on standard error (php_getopt()'s
    /// `show_err`).
    is_showing_errors: bool,
}

impl<'arg> OptionParser<'arg> {
    /// A parser for `arg_items` (without the program name).
    pub(crate) fn create_parser(
        arg_items: &'arg [Vec<u8>],
        option_spec_items: &'static [CliOptionSpec],
        is_showing_errors: bool,
    ) -> Self {
        OptionParser {
            arg_items,
            arg_index: 0,
            char_index: 0,
            is_in_group: false,
            option_spec_items,
            is_showing_errors,
        }
    }

    pub(crate) fn parse_next_option(&mut self) -> ParsedOption {
        if self.arg_index >= self.arg_items.len() {
            return ParsedOption::Finished;
        }
        let current_arg = &self.arg_items[self.arg_index];
        if !self.is_in_group && (current_arg.first() != Some(&b'-') || current_arg.len() == 1) {
            return ParsedOption::Finished;
        }
        let read_byte = |byte_index: usize| current_arg.get(byte_index).copied().unwrap_or(0);
        let mut value_start;
        let mut found_spec: Option<&CliOptionSpec> = None;
        if read_byte(0) == b'-' && read_byte(1) == b'-' {
            if current_arg.len() == 2 {
                self.arg_index += 1;
                return ParsedOption::Finished;
            }
            let long_text = &current_arg[2..];
            let (name_bytes, has_equals) =
                match long_text.iter().position(|text_byte| *text_byte == b'=') {
                    Some(equals_index) => (&long_text[..equals_index], true),
                    None => (long_text, false),
                };
            match self
                .option_spec_items
                .iter()
                .find(|option_spec| option_spec.long_name.as_bytes() == name_bytes)
            {
                Some(option_spec) => found_spec = Some(option_spec),
                None => {
                    self.arg_index += 1;
                    self.report_option_error(&format!(
                        "Error in argument {}, char {}: no argument for option {}",
                        self.arg_index,
                        self.char_index + 1,
                        read_byte(self.char_index) as char
                    ));
                    return ParsedOption::Invalid;
                }
            }
            self.char_index = 0;
            self.is_in_group = false;
            value_start = 2 + name_bytes.len();
            if has_equals {
                // `--name=value`: the value starts after the `=`, which
                // the value check below skips.
            } else {
                value_start = current_arg.len();
            }
        } else {
            if !self.is_in_group {
                self.is_in_group = true;
                self.char_index = 1;
            }
            if read_byte(self.char_index) == b':' {
                self.is_in_group = false;
                self.arg_index += 1;
                self.report_option_error(&format!(
                    "Error in argument {}, char {}: : in flags",
                    self.arg_index,
                    self.char_index + 1
                ));
                return ParsedOption::Invalid;
            }
            value_start = 1 + self.char_index;
        }
        let option_spec = match found_spec {
            Some(option_spec) => option_spec,
            None => {
                let option_letter = read_byte(self.char_index);
                match self.option_spec_items.iter().find(|option_spec| {
                    option_spec.option_char == option_letter && option_letter > 16
                }) {
                    Some(option_spec) => option_spec,
                    None => {
                        let error_index = self.arg_index;
                        let error_char = self.char_index;
                        if read_byte(self.char_index + 1) == 0 {
                            self.is_in_group = false;
                            self.arg_index += 1;
                        } else {
                            self.char_index += 1;
                        }
                        self.report_option_error(&format!(
                            "Error in argument {}, char {}: option not found {}",
                            error_index + 1,
                            error_char + 1,
                            option_letter as char
                        ));
                        return ParsedOption::Invalid;
                    }
                }
            }
        };
        if option_spec.value_kind > 0 {
            self.is_in_group = false;
            if value_start >= current_arg.len() {
                self.arg_index += 1;
                if self.arg_index == self.arg_items.len() {
                    if option_spec.value_kind == 1 {
                        self.report_option_error(&format!(
                            "Error in argument {}, char {}: no argument for option {}",
                            self.arg_index,
                            self.char_index + 1,
                            read_byte(self.char_index) as char
                        ));
                        return ParsedOption::Invalid;
                    }
                    return ParsedOption::Found(option_spec.option_char, None);
                } else if option_spec.value_kind == 1 {
                    let option_value = self.arg_items[self.arg_index].clone();
                    self.arg_index += 1;
                    return ParsedOption::Found(option_spec.option_char, Some(option_value));
                }
                return ParsedOption::Found(option_spec.option_char, None);
            }
            if current_arg[value_start] == b'=' {
                value_start += 1;
            }
            let option_value = current_arg[value_start..].to_vec();
            self.arg_index += 1;
            return ParsedOption::Found(option_spec.option_char, Some(option_value));
        }
        let is_long = read_byte(0) == b'-' && read_byte(1) == b'-';
        if value_start >= 2 && !is_long {
            if read_byte(self.char_index + 1) == 0 {
                self.is_in_group = false;
                self.arg_index += 1;
            } else {
                self.char_index += 1;
            }
        } else {
            self.arg_index += 1;
        }
        ParsedOption::Found(option_spec.option_char, None)
    }

    fn report_option_error(&self, error_text: &str) {
        if self.is_showing_errors {
            eprintln!("{error_text}");
        }
    }
}

/// What the command does.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CliMode {
    Standard,
    Lint,
    Direct(Vec<u8>),
    ProcessStdin,
    Highlight,
    Strip,
    ShowIniConfig,
    ShowIniDiff,
    Reflection(u8, Vec<u8>),
}

/// Runs `nphp` with PHP's command-line arguments (`arg_items` without the
/// program name).
pub fn run_php_command(program_name: &[u8], arg_items: &[Vec<u8>]) -> ExitCode {
    run_php_command_for(program_name, arg_items, ServerMode::Listening)
}

/// What `-S` does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ServerMode {
    /// Listen on the address and answer requests until stopped.
    Listening,
    /// `nphp request`: answer the one request on standard input.
    SingleRequest,
}

/// [`run_php_command`], with `-S` doing what `server_mode` says.
pub fn run_php_command_for(
    program_name: &[u8],
    arg_items: &[Vec<u8>],
    server_mode: ServerMode,
) -> ExitCode {
    // Pass 1 (php-src's `main()`): the settings, help, and bad options;
    // `-i`, `-v` and `-m` stop it.
    let mut ini_source = IniSource::default();
    let mut server_address: Option<Vec<u8>> = None;
    let mut option_parser = OptionParser::create_parser(arg_items, OPTION_SPEC_ITEMS, true);
    let mut early_action = None;
    loop {
        match option_parser.parse_next_option() {
            ParsedOption::Finished => break,
            ParsedOption::Invalid => {
                print_usage(program_name);
                return ExitCode::from(1);
            }
            ParsedOption::Found(option_char, option_value) => match option_char {
                b'c' => {
                    ini_source.path_override = option_value
                        .map(|path_bytes| String::from_utf8_lossy(&path_bytes).into_owned())
                }
                b'n' => ini_source.is_ignored = true,
                b'd' => ini_source
                    .define_items
                    .push(String::from_utf8_lossy(&option_value.unwrap_or_default()).into_owned()),
                b'S' => server_address = option_value,
                b'h' | b'?' => {
                    print_usage(program_name);
                    return ExitCode::SUCCESS;
                }
                b'i' | b'v' | b'm' => {
                    early_action = Some(option_char);
                    break;
                }
                _ => {}
            },
        }
    }
    if let Some(early_action) = early_action {
        let vm_setting = create_vm_setting(&ini_source);
        return match early_action {
            b'v' => {
                print_version("cli");
                ExitCode::SUCCESS
            }
            b'm' => {
                print_modules(&vm_setting);
                ExitCode::SUCCESS
            }
            _ => run_inline_code(
                b"phpinfo(INFO_ALL & ~INFO_CREDITS);",
                "Command line code",
                &vm_setting,
            ),
        };
    }

    // Pass 2 (php-src's `do_cli()`): the mode and the script.
    let mut option_parser = OptionParser::create_parser(arg_items, OPTION_SPEC_ITEMS, true);
    let mut cli_mode = CliMode::Standard;
    let mut script_file: Option<Vec<u8>> = None;
    let mut exec_begin: Option<Vec<u8>> = None;
    let mut exec_run: Option<Vec<u8>> = None;
    let mut exec_end: Option<Vec<u8>> = None;
    let mut document_root: Option<Vec<u8>> = None;
    let mut is_interactive = false;
    let mut param_error: Option<&str> = None;
    const MODE_CONFLICT: &str = "Either execute direct code, process stdin or use a file.\n";
    loop {
        let (option_char, option_value) = match option_parser.parse_next_option() {
            ParsedOption::Finished | ParsedOption::Invalid => break,
            ParsedOption::Found(option_char, option_value) => (option_char, option_value),
        };
        let option_value = option_value.unwrap_or_default();
        match option_char {
            b'a' => {
                param_error = Some("Interactive shell (-a) requires the readline extension.\n");
                is_interactive = true;
            }
            b'F' => {
                if cli_mode == CliMode::ProcessStdin {
                    if exec_run.is_some() || script_file.is_some() {
                        param_error = Some("You can use -R or -F only once.\n");
                        break;
                    }
                } else if cli_mode != CliMode::Standard {
                    param_error = Some(MODE_CONFLICT);
                    break;
                }
                cli_mode = CliMode::ProcessStdin;
                script_file = Some(option_value);
            }
            b'f' => {
                if matches!(cli_mode, CliMode::Direct(_) | CliMode::ProcessStdin) {
                    param_error = Some(MODE_CONFLICT);
                    break;
                } else if script_file.is_some() {
                    param_error = Some("You can use -f only once.\n");
                    break;
                }
                script_file = Some(option_value);
            }
            b'l' => {
                if cli_mode == CliMode::Standard {
                    cli_mode = CliMode::Lint;
                }
            }
            b'r' => {
                if let CliMode::Direct(_) = cli_mode {
                    param_error = Some("You can use -r only once.\n");
                    break;
                } else if cli_mode != CliMode::Standard || is_interactive {
                    param_error = Some(MODE_CONFLICT);
                    break;
                }
                cli_mode = CliMode::Direct(option_value);
            }
            b'R' | b'B' | b'E' => {
                if cli_mode == CliMode::ProcessStdin {
                    let (slot_value, once_error) = match option_char {
                        b'R' => (&exec_run, "You can use -R or -F only once.\n"),
                        b'B' => (&exec_begin, "You can use -B only once.\n"),
                        _ => (&exec_end, "You can use -E only once.\n"),
                    };
                    if slot_value.is_some() || (option_char == b'R' && script_file.is_some()) {
                        param_error = Some(once_error);
                        break;
                    }
                } else if cli_mode != CliMode::Standard || is_interactive {
                    param_error = Some(MODE_CONFLICT);
                    break;
                }
                cli_mode = CliMode::ProcessStdin;
                match option_char {
                    b'R' => exec_run = Some(option_value),
                    b'B' => exec_begin = Some(option_value),
                    _ => exec_end = Some(option_value),
                }
            }
            b's' => {
                if matches!(cli_mode, CliMode::Direct(_) | CliMode::ProcessStdin) {
                    param_error = Some("Source highlighting only works for files.\n");
                    break;
                }
                cli_mode = CliMode::Highlight;
            }
            b'w' => {
                if matches!(cli_mode, CliMode::Direct(_) | CliMode::ProcessStdin) {
                    param_error = Some("Source stripping only works for files.\n");
                    break;
                }
                cli_mode = CliMode::Strip;
            }
            b't' => document_root = Some(option_value),
            10..=14 => cli_mode = CliMode::Reflection(option_char, option_value),
            15 => {
                if option_value.is_empty() {
                    cli_mode = CliMode::ShowIniConfig;
                } else if option_value == b"diff" {
                    cli_mode = CliMode::ShowIniDiff;
                } else {
                    param_error = Some("Unknown argument for --ini\n");
                }
            }
            _ => {}
        }
    }
    if let Some(param_error) = param_error {
        print!("{param_error}");
        let _ = std::io::stdout().flush();
        return ExitCode::from(1);
    }
    let mut next_index = option_parser.arg_index;
    if let Some(server_address) = server_address {
        let server_ini_source = IniSource {
            is_server_sapi: true,
            ..ini_source
        };
        let router_path = arg_items.get(next_index).cloned();
        return crate::cli_server::run_cli_server(
            &server_address,
            document_root.as_deref(),
            router_path.as_deref(),
            server_ini_source,
            server_mode == ServerMode::SingleRequest,
        );
    }
    if server_mode == ServerMode::SingleRequest {
        eprintln!("error: nphp request needs -S <addr>:<port>");
        return ExitCode::from(1);
    }
    let ended_with_separator = next_index > 0 && arg_items[next_index - 1] == b"--";
    if script_file.is_none()
        && next_index < arg_items.len()
        && !matches!(cli_mode, CliMode::Direct(_) | CliMode::ProcessStdin)
        && !ended_with_separator
    {
        script_file = Some(arg_items[next_index].clone());
        next_index += 1;
    }
    let script_argument_items = &arg_items[next_index.min(arg_items.len())..];
    let vm_setting = create_vm_setting(&ini_source);
    let php_version = PhpVersion::LATEST_VERSION;
    match cli_mode {
        CliMode::Standard => match script_file {
            Some(script_file) => {
                execute_script_file(&script_file, script_argument_items, php_version, vm_setting)
            }
            None => run_standard_input(script_argument_items, vm_setting),
        },
        CliMode::Direct(code_bytes) => {
            let mut vm_setting = vm_setting;
            vm_setting.sapi_request = nphp_vm::script_runner::request_variable::build_cli_request(
                b"Standard input code",
                b"",
                script_argument_items,
            );
            run_inline_code(&code_bytes, "Command line code", &vm_setting)
        }
        CliMode::Lint => lint_script(script_file.as_deref(), &vm_setting),
        CliMode::ShowIniConfig => {
            print_ini_files(&vm_setting, ini_source.is_ignored);
            ExitCode::SUCCESS
        }
        CliMode::ProcessStdin => process_standard_input(
            ProcessCode {
                begin_code: exec_begin,
                run_code: exec_run,
                run_file: script_file,
                end_code: exec_end,
            },
            script_argument_items,
            vm_setting,
        ),
        CliMode::Highlight | CliMode::Strip | CliMode::ShowIniDiff | CliMode::Reflection(..) => {
            eprintln!("nphp: not supported yet: this option of the php command");
            ExitCode::from(crate::run_command::UNSUPPORTED_EXIT_CODE)
        }
    }
}

/// The setting for a run: the extensions, then the configuration files
/// and `-d` settings.
pub fn create_vm_setting(ini_source: &IniSource) -> VmSetting {
    let mut vm_setting = VmSetting {
        extension_items: crate::extension_list::collect_extension_items(),
        php_binary: std::env::current_exe()
            .and_then(std::fs::canonicalize)
            .ok()
            .map(|binary_path| binary_path.display().to_string()),
        ..VmSetting::default()
    };
    load_ini_configuration(ini_source, &mut vm_setting);
    vm_setting
}

/// Runs code without `<?php` (`-r`, `-B`, `-R`, `-E`), as `zend_eval_string()` does.
fn run_inline_code(code_bytes: &[u8], code_name: &str, vm_setting: &VmSetting) -> ExitCode {
    let mut source_code = b"<?php ".to_vec();
    source_code.extend_from_slice(code_bytes);
    execute_script_source(
        &ScriptSource {
            source_code,
            script_path: code_name.to_string(),
            skip_shebang: false,
        },
        PhpVersion::LATEST_VERSION,
        vm_setting,
    )
}

/// `php` with no script: the script is read from standard input.
fn run_standard_input(script_argument_items: &[Vec<u8>], mut vm_setting: VmSetting) -> ExitCode {
    let mut source_code = Vec::new();
    let _ = std::io::stdin().lock().read_to_end(&mut source_code);
    vm_setting.sapi_request = nphp_vm::script_runner::request_variable::build_cli_request(
        b"Standard input code",
        b"",
        script_argument_items,
    );
    execute_script_source(
        &ScriptSource {
            source_code,
            script_path: "Standard input code".to_string(),
            skip_shebang: true,
        },
        PhpVersion::LATEST_VERSION,
        &vm_setting,
    )
}

/// The code of `-B`, `-R`/`-F` and `-E`.
struct ProcessCode {
    begin_code: Option<Vec<u8>>,
    run_code: Option<Vec<u8>>,
    run_file: Option<Vec<u8>>,
    end_code: Option<Vec<u8>>,
}

/// `-B`/`-R`/`-F`/`-E`: the begin code, then the run code (or file) for
/// each line of standard input with `$argn` (the line) and `$argi` (its
/// number), then the end code. Each piece runs as a script of its own:
/// the line variables are passed through `$_SERVER`-like globals.
fn process_standard_input(
    process_code: ProcessCode,
    script_argument_items: &[Vec<u8>],
    mut vm_setting: VmSetting,
) -> ExitCode {
    // nphp runs the pieces as one script: the begin code, a loop over the
    // lines that runs the line code, and the end code.
    let mut source_code = b"<?php ".to_vec();
    if let Some(begin_code) = &process_code.begin_code {
        source_code.extend_from_slice(begin_code);
        source_code.extend_from_slice(b";\n");
    }
    source_code.extend_from_slice(
        b"$argi = 0; while (($argn = fgets(STDIN)) !== false) { $argn = rtrim($argn, \"\\r\\n\"); ++$argi; ",
    );
    if let Some(run_code) = &process_code.run_code {
        source_code.extend_from_slice(run_code);
        source_code.extend_from_slice(b";\n");
    } else if let Some(run_file) = &process_code.run_file {
        let quoted_path = String::from_utf8_lossy(run_file)
            .replace('\\', "\\\\")
            .replace('\'', "\\'");
        source_code.extend_from_slice(format!("include '{quoted_path}';\n").as_bytes());
    }
    source_code.extend_from_slice(b"}\n");
    if let Some(end_code) = &process_code.end_code {
        source_code.extend_from_slice(end_code);
        source_code.extend_from_slice(b";\n");
    }
    vm_setting.sapi_request = nphp_vm::script_runner::request_variable::build_cli_request(
        b"Standard input code",
        b"",
        script_argument_items,
    );
    execute_script_source(
        &ScriptSource {
            source_code,
            script_path: "Command line run code".to_string(),
            skip_shebang: false,
        },
        PhpVersion::LATEST_VERSION,
        &vm_setting,
    )
}

/// `-l`: parses and compiles the script without running it.
pub(crate) fn lint_script(script_file: Option<&[u8]>, vm_setting: &VmSetting) -> ExitCode {
    let (source_code, display_name) = match script_file {
        Some(script_file) => {
            use std::os::unix::ffi::OsStrExt;
            match std::fs::read(std::ffi::OsStr::from_bytes(script_file)) {
                Ok(source_code) => (
                    source_code,
                    String::from_utf8_lossy(script_file).into_owned(),
                ),
                Err(_) => {
                    eprintln!(
                        "Could not open input file: {}",
                        String::from_utf8_lossy(script_file)
                    );
                    return ExitCode::from(1);
                }
            }
        }
        None => {
            let mut source_code = Vec::new();
            let _ = std::io::stdin().lock().read_to_end(&mut source_code);
            (source_code, "Standard input code".to_string())
        }
    };
    let script_source = ScriptSource {
        source_code,
        script_path: display_name.clone(),
        skip_shebang: true,
    };
    match prepare_script(
        &script_source,
        PhpVersion::LATEST_VERSION,
        vm_setting,
        &display_name,
        &mut std::io::stdout().lock(),
    ) {
        Ok(_) => {
            println!("No syntax errors detected in {display_name}");
            ExitCode::SUCCESS
        }
        Err(PrepareFailure::Stopped(exit_code)) => {
            if exit_code == ExitCode::from(crate::run_command::UNSUPPORTED_EXIT_CODE) {
                return exit_code;
            }
            println!("Errors parsing {display_name}");
            ExitCode::from(FATAL_EXIT_CODE)
        }
    }
}

/// `-v`: the version, in PHP's format, so tools that read `php -v` work
/// (`sapi_label`: `cli`, `cgi-fcgi`, `fpm-fcgi`).
pub fn print_version(sapi_label: &str) {
    println!(
        "PHP 8.5.13 ({sapi_label}) (built: Nov 24 2026 04:20:21) (NTS)\n\
         Copyright (c) The PHP Group\n\
         Built by nphp {}\n\
         Zend Engine v4.5.13, Copyright (c) Zend Technologies",
        env!("CARGO_PKG_VERSION")
    );
    // PHP 8.5 always has OPcache, a Zend extension.
    if crate::extension_list::collect_extension_items()
        .iter()
        .any(|extension_module| extension_module.extension_name == "Zend OPcache")
    {
        println!("    with Zend OPcache v8.5.13, Copyright (c), by Zend Technologies");
    }
}

/// `-m`: the built-in extensions, sorted as PHP sorts them (ignoring
/// case).
pub(crate) fn print_modules(vm_setting: &VmSetting) {
    let mut module_name_items: Vec<&str> = vm_setting
        .extension_items
        .iter()
        .map(|extension_module| extension_module.extension_name)
        .collect();
    module_name_items.sort_by_key(|module_name| module_name.to_ascii_lowercase());
    let mut output_text = String::from("[PHP Modules]\n");
    for module_name in module_name_items {
        output_text.push_str(module_name);
        output_text.push('\n');
    }
    output_text.push_str("\n[Zend Modules]\n");
    // OPcache is a Zend extension too (php-src's `zend_extension`).
    if vm_setting
        .extension_items
        .iter()
        .any(|extension_module| extension_module.extension_name == "Zend OPcache")
    {
        output_text.push_str("Zend OPcache\n");
    }
    output_text.push('\n');
    print!("{output_text}");
}

/// `--ini`: where the configuration files are.
fn print_ini_files(vm_setting: &VmSetting, is_ignored: bool) {
    let scan_dir = std::env::var("PHP_INI_SCAN_DIR")
        .unwrap_or_else(|_| crate::ini_loading::CONFIG_SCAN_DIR.to_string());
    let loaded_text = vm_setting
        .loaded_ini_path
        .as_ref()
        .map_or("(none)".to_string(), |loaded_path| {
            format!("\"{loaded_path}\"")
        });
    let scanned_text = if vm_setting.scanned_ini_path_items.is_empty() {
        "(none)".to_string()
    } else {
        vm_setting.scanned_ini_path_items.join(",\n")
    };
    let is_scanning = !is_ignored && !scan_dir.is_empty();
    println!(
        "Configuration File (php.ini) Path: \"{}\"\nLoaded Configuration File:         {loaded_text}\nScan for additional .ini files in: {}\nAdditional .ini files parsed:      {scanned_text}",
        crate::ini_loading::CONFIG_FILE_PATH,
        if is_scanning {
            format!("\"{scan_dir}\"")
        } else {
            "(none)".to_string()
        },
    );
}

/// PHP's usage text; the program is named after the binary when it was
/// started with a path (`/usr/bin/nphp`), else `php`.
pub fn print_usage(program_name: &[u8]) {
    let program_text = match program_name
        .iter()
        .rposition(|name_byte| *name_byte == b'/')
    {
        Some(slash_index) => String::from_utf8_lossy(&program_name[slash_index + 1..]).into_owned(),
        None => "php".to_string(),
    };
    let usage_text = format!(
        "Usage: {program_text} [options] [-f] <file> [--] [args...]\n   \
{program_text} [options] -r <code> [--] [args...]\n   \
{program_text} [options] [-B <begin_code>] -R <code> [-E <end_code>] [--] [args...]\n   \
{program_text} [options] [-B <begin_code>] -F <file> [-E <end_code>] [--] [args...]\n   \
{program_text} [options] -S <addr>:<port> [-t docroot] [router]\n   \
{program_text} [options] -- [args...]\n   \
{program_text} [options] -a\n\n{}",
        PHP_OPTION_HELP_TEXT
    );
    print!("{usage_text}");
    let _ = std::io::stdout().flush();
}

const PHP_OPTION_HELP_TEXT: &str =
    "  -a               Run as interactive shell (requires readline extension)
  -c <path>|<file> Look for php.ini file in this directory
  -C               Do not chdir to the script's directory (no-op in CLI)
  -n               No configuration (ini) files will be used
  -d foo[=bar]     Define INI entry foo with value 'bar'
  -e               Generate extended information for debugger/profiler
  -f <file>        Parse and execute <file>.
  -h               This help
  -i               PHP information
  -l               Syntax check only (lint)
  -m               Show compiled in modules
  -q               Do not output HTTP headers (no-op in CLI)
  -r <code>        Run PHP <code> without using script tags <?..?>
  -B <begin_code>  Run PHP <begin_code> before processing input lines
  -R <code>        Run PHP <code> for every input line
  -F <file>        Parse and execute <file> for every input line
  -E <end_code>    Run PHP <end_code> after processing all input lines
  -H               Hide any passed arguments from external tools.
  -S <addr>:<port> Run with built-in web server.
  -t <docroot>     Specify document root <docroot> for built-in web server.
  -s               Output HTML syntax highlighted source.
  -v               Version number
  -w               Output source with stripped comments and whitespace.

  args...          Arguments passed to script. Use -- args when first argument
                   starts with - or script is read from stdin

  --ini            Show configuration file names
  --ini=diff       Show INI entries that differ from the built-in default

  --rf <name>      Show information about function <name>.
  --rc <name>      Show information about class <name>.
  --re <name>      Show information about extension <name>.
  --rz <name>      Show information about Zend extension <name>.
  --ri <name>      Show configuration for extension <name>.

  --repeat <count> Repeat script execution <count> times.
                   For internal purposes only.

";
