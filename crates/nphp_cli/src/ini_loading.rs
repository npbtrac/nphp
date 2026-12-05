//! The configuration files, as PHP's CLI reads them at startup
//! (php-src's `php_init_config()`):
//!
//! - `-c <file>` reads that file; `-c <dir>` looks for the file there;
//! - otherwise, unless `-n`: the folder or file in `PHPRC`, the folder of
//!   the `nphp` binary, then [`CONFIG_FILE_PATH`], each tried for
//!   `php-cli.ini`, then for `php.ini`;
//! - then every `*.ini` file of the scan folders, in name order:
//!   `PHP_INI_SCAN_DIR` (a `:`-separated list, where an empty entry means
//!   [`CONFIG_SCAN_DIR`]; an empty value turns scanning off) or
//!   [`CONFIG_SCAN_DIR`] (not with `-n`);
//! - then the CLI's own defaults and the `-d` settings, which win.
//!
//! The settings go to the [`VmSetting`] in order (the configuration hash
//! `get_cfg_var()` reads). `extension=` and `zend_extension=` lines are
//! skipped: nphp's extensions are built in (`nphp -m` lists them).

use std::path::{Path, PathBuf};

use nphp_ext_api::ini_syntax::{IniEvent, IniLookup, IniScannerMode, parse_ini_source};
use nphp_vm::VmSetting;

/// Where php.ini is looked for last (PHP's `PHP_CONFIG_FILE_PATH`, the
/// reference build's value).
pub const CONFIG_FILE_PATH: &str = "/usr/local/etc/php";

/// The folder of extra `.ini` files (PHP's `PHP_CONFIG_FILE_SCAN_DIR`).
pub const CONFIG_SCAN_DIR: &str = "/usr/local/etc/php/conf.d";

/// The CLI's own settings, applied after the files (php-src's
/// `HARDCODED_INI` and `sapi_cli_ini_defaults()`).
const CLI_DEFAULT_ITEMS: &[(&str, &str)] = &[
    ("html_errors", "0"),
    ("implicit_flush", "1"),
    ("output_buffering", "0"),
    ("max_execution_time", "0"),
    ("max_input_time", "-1"),
];

/// How the configuration is found (`-c`, `-n`, `-d`).
#[derive(Debug, Default, Clone)]
pub struct IniSource {
    /// `-c <path>`.
    pub path_override: Option<String>,
    /// `-n`.
    pub is_ignored: bool,
    /// The `-d` settings, as given (`name` or `name=value`).
    pub define_items: Vec<String>,
    /// `-S`: the built-in server skips the CLI's own settings
    /// (`html_errors=0`, ...), as php-src's `php_cli.c` does.
    pub is_server_sapi: bool,
    /// The server API's own php.ini, looked for before `php.ini`
    /// (php-src's `php-<sapi>.ini`; `php-cli.ini` when unset).
    pub sapi_ini_name: Option<&'static str>,
}

/// The `E_*` constants and the few others a php.ini value can name.
struct StartupConstantLookup<'setting> {
    configured_items: &'setting [(String, String)],
}

impl IniLookup for StartupConstantLookup<'_> {
    fn find_constant(&self, constant_name: &[u8]) -> Option<Vec<u8>> {
        let constant_value = match constant_name {
            b"E_ERROR" => "1",
            b"E_WARNING" => "2",
            b"E_PARSE" => "4",
            b"E_NOTICE" => "8",
            b"E_CORE_ERROR" => "16",
            b"E_CORE_WARNING" => "32",
            b"E_COMPILE_ERROR" => "64",
            b"E_COMPILE_WARNING" => "128",
            b"E_USER_ERROR" => "256",
            b"E_USER_WARNING" => "512",
            b"E_USER_NOTICE" => "1024",
            b"E_STRICT" => "2048",
            b"E_RECOVERABLE_ERROR" => "4096",
            b"E_DEPRECATED" => "8192",
            b"E_USER_DEPRECATED" => "16384",
            b"E_ALL" => "30719",
            b"PHP_VERSION" => "8.5.13",
            b"PHP_MAJOR_VERSION" => "8",
            b"PHP_MINOR_VERSION" => "5",
            b"PHP_RELEASE_VERSION" => "13",
            b"PHP_VERSION_ID" => "80513",
            b"PHP_OS" | b"PHP_OS_FAMILY" => "Linux",
            b"PHP_EOL" => "\n",
            b"PHP_INT_MAX" => "9223372036854775807",
            b"PHP_INT_SIZE" => "8",
            b"DEFAULT_INCLUDE_PATH" => ".:/usr/local/lib/php",
            b"PHP_SHLIB_SUFFIX" => "so",
            _ => return None,
        };
        Some(constant_value.as_bytes().to_vec())
    }

    fn find_variable(&self, variable_name: &[u8]) -> Option<Vec<u8>> {
        if let Some((_, configured_value)) = self
            .configured_items
            .iter()
            .rev()
            .find(|(configured_name, _)| configured_name.as_bytes() == variable_name)
        {
            return Some(configured_value.as_bytes().to_vec());
        }
        nphp_ext_api::ini_syntax::EnvironmentLookup.find_variable(variable_name)
    }
}

/// Reads the configuration files and `-d` settings into the setting.
/// Errors in a file are reported on standard error, as PHP does at
/// startup, and the rest of the file is skipped.
pub fn load_ini_configuration(ini_source: &IniSource, vm_setting: &mut VmSetting) {
    let mut configured_items: Vec<(String, String)> = vec![("display_errors".into(), "1".into())];
    let binary_dir = std::env::current_exe()
        .ok()
        .and_then(|binary_path| binary_path.parent().map(Path::to_path_buf));
    let mut search_dir_items: Vec<PathBuf> = Vec::new();
    let mut direct_file: Option<PathBuf> = None;
    if let Some(path_override) = &ini_source.path_override {
        direct_file = Some(PathBuf::from(path_override));
        search_dir_items.push(PathBuf::from(path_override));
    } else if !ini_source.is_ignored {
        if let Some(phprc_path) =
            std::env::var_os("PHPRC").filter(|phprc_path| !phprc_path.is_empty())
        {
            direct_file = Some(PathBuf::from(&phprc_path));
            search_dir_items.push(PathBuf::from(phprc_path));
        }
        if let Some(binary_dir) = &binary_dir {
            search_dir_items.push(binary_dir.clone());
        }
        search_dir_items.push(PathBuf::from(CONFIG_FILE_PATH));
    }
    if !ini_source.is_ignored || ini_source.path_override.is_some() {
        let found_file = direct_file
            .filter(|file_path| file_path.is_file())
            .or_else(|| {
                [ini_source.sapi_ini_name.unwrap_or("php-cli.ini"), "php.ini"]
                    .iter()
                    .find_map(|file_name| {
                        search_dir_items
                            .iter()
                            .map(|search_dir| search_dir.join(file_name))
                            .find(|file_path| file_path.is_file())
                    })
            });
        if let Some(found_file) = found_file {
            let full_path = make_absolute_path(&found_file);
            if read_ini_file(&full_path, &mut configured_items) {
                configured_items.push(("cfg_file_path".into(), full_path.clone()));
                vm_setting.loaded_ini_path = Some(full_path);
            }
        }
    }
    let scan_path = std::env::var("PHP_INI_SCAN_DIR").unwrap_or_else(|_| CONFIG_SCAN_DIR.into());
    // An empty PHP_INI_SCAN_DIR turns scanning off (php_init_config());
    // only an empty entry inside a list stands for the built-in folder.
    if !ini_source.is_ignored && !scan_path.is_empty() {
        for scan_dir in scan_path.split(':') {
            let scan_dir = if scan_dir.is_empty() {
                CONFIG_SCAN_DIR
            } else {
                scan_dir
            };
            let Ok(dir_iter) = std::fs::read_dir(scan_dir) else {
                continue;
            };
            let mut file_name_items: Vec<String> = dir_iter
                .filter_map(|dir_entry| dir_entry.ok())
                .map(|dir_entry| dir_entry.file_name().to_string_lossy().into_owned())
                .filter(|file_name| file_name.ends_with(".ini"))
                .collect();
            file_name_items.sort();
            for file_name in file_name_items {
                let file_path = if scan_dir.ends_with('/') {
                    format!("{scan_dir}{file_name}")
                } else {
                    format!("{scan_dir}/{file_name}")
                };
                if Path::new(&file_path).is_file()
                    && read_ini_file(&file_path, &mut configured_items)
                {
                    vm_setting.scanned_ini_path_items.push(file_path);
                }
            }
        }
    }
    let mut define_text = String::new();
    let cli_default_items: &[(&str, &str)] = if ini_source.is_server_sapi {
        &[]
    } else {
        CLI_DEFAULT_ITEMS
    };
    for (setting_name, setting_value) in cli_default_items {
        define_text.push_str(&format!("{setting_name}={setting_value}\n"));
    }
    for define_item in &ini_source.define_items {
        define_text.push_str(&build_define_line(define_item));
    }
    let _ = read_ini_text(define_text.as_bytes(), &mut configured_items);
    for (setting_name, setting_value) in configured_items {
        vm_setting.apply_ini_setting(&setting_name, &setting_value);
    }
}

/// One `-d` setting as a line of INI (php-src's
/// `php_ini_builder_define()`): `name` alone means `name=1`, and a value
/// that doesn't start with a letter, a digit or a quote is quoted.
fn build_define_line(define_item: &str) -> String {
    match define_item.split_once('=') {
        None => format!("{define_item}=1\n"),
        Some((setting_name, setting_value)) => {
            let first_char = setting_value.chars().next();
            if first_char.is_some_and(|first_char| {
                !first_char.is_ascii_alphanumeric() && first_char != '"' && first_char != '\''
            }) {
                format!("{setting_name}=\"{setting_value}\"\n")
            } else {
                format!("{define_item}\n")
            }
        }
    }
}

fn make_absolute_path(file_path: &Path) -> String {
    let absolute_path = if file_path.is_absolute() {
        file_path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|current_dir| current_dir.join(file_path))
            .unwrap_or_else(|_| file_path.to_path_buf())
    };
    absolute_path.display().to_string()
}

/// Reads one configuration file; false when it can't be read or has a
/// syntax error (reported as PHP reports it: `PHP:  syntax error, ...`).
fn read_ini_file(file_path: &str, configured_items: &mut Vec<(String, String)>) -> bool {
    let Ok(source_bytes) = std::fs::read(file_path) else {
        return false;
    };
    match read_ini_text(&source_bytes, configured_items) {
        Ok(()) => true,
        Err(syntax_error) => {
            eprintln!(
                "PHP:  {} in {file_path} on line {}",
                syntax_error.error_message, syntax_error.line_number
            );
            false
        }
    }
}

/// Adds the settings of INI source to the list; `[PATH=...]` and
/// `[HOST=...]` sections are for web servers and are skipped.
fn read_ini_text(
    source_bytes: &[u8],
    configured_items: &mut Vec<(String, String)>,
) -> Result<(), nphp_ext_api::ini_syntax::IniSyntaxError> {
    let mut new_items: Vec<(String, String)> = Vec::new();
    let mut is_special_section = false;
    let parse_result = {
        let lookup_items = configured_items.clone();
        let startup_lookup = StartupConstantLookup {
            configured_items: &lookup_items,
        };
        parse_ini_source(
            source_bytes,
            IniScannerMode::Normal,
            &startup_lookup,
            &mut |ini_event| match ini_event {
                IniEvent::Section(section_name) => {
                    let upper_name = section_name.to_ascii_uppercase();
                    is_special_section =
                        upper_name.starts_with(b"PATH") || upper_name.starts_with(b"HOST");
                }
                IniEvent::Entry {
                    entry_name,
                    entry_value: Some(entry_value),
                } if !is_special_section => {
                    let setting_name = String::from_utf8_lossy(&entry_name).into_owned();
                    if setting_name.eq_ignore_ascii_case("extension")
                        || setting_name.eq_ignore_ascii_case("zend_extension")
                    {
                        return;
                    }
                    let setting_value =
                        String::from_utf8_lossy(&entry_value.convert_to_bytes()).into_owned();
                    new_items.push((setting_name, setting_value));
                }
                _ => {}
            },
        )
    };
    configured_items.extend(new_items);
    parse_result
}

#[cfg(test)]
mod ini_loading_tests {
    use super::build_define_line;

    #[test]
    fn builds_define_lines_like_php() {
        assert_eq!(build_define_line("precision"), "precision=1\n");
        assert_eq!(build_define_line("precision=3"), "precision=3\n");
        assert_eq!(build_define_line("include_path=."), "include_path=\".\"\n");
        assert_eq!(
            build_define_line("error_reporting=E_ALL & ~E_DEPRECATED"),
            "error_reporting=E_ALL & ~E_DEPRECATED\n"
        );
    }
}
