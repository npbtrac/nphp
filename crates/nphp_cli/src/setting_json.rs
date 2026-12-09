//! PHP settings given as JSON (#20): a site's settings without a
//! `php.ini`.
//!
//! The file is one object, setting names to values:
//!
//! ```json
//! { "memory_limit": "256M", "display_errors": false, "precision": 17 }
//! ```
//!
//! - a string is the value itself, as `php.ini` gives it in quotes: no
//!   constants or `${name}` are read in it, so a mask is given as a
//!   number (`"error_reporting": 22527` for `E_ALL & ~E_DEPRECATED`);
//! - a number is its text (`17`, `0.5`);
//! - `true` and `false` are what `On` and `Off` give in `php.ini`: `"1"`
//!   and `""`.
//!
//! Any other value (`null`, an array, an object), a name that is no
//! setting of the engine or of an extension built into this `nphp`, or a
//! file that isn't valid JSON is an error at startup, naming the file and
//! the key. Each value is then checked as a `-d` value is, by the
//! setting's own check.
//!
//! Order of precedence, last wins: nphp's defaults (with any `php.ini`
//! and the CLI's own settings), the JSON settings, then `-d`.

use crate::json_document::{JsonValue, parse_json_document};

/// The settings of the JSON file at `file_path`, in the file's order.
pub fn read_setting_file(file_path: &str) -> Result<Vec<(String, String)>, String> {
    let document_bytes = std::fs::read(file_path)
        .map_err(|read_error| format!("cannot read the settings file {file_path}: {read_error}"))?;
    convert_setting_document(&document_bytes)
        .map_err(|error_text| format!("the settings file {file_path}: {error_text}"))
}

/// The settings of a JSON document.
pub fn convert_setting_document(document_bytes: &[u8]) -> Result<Vec<(String, String)>, String> {
    let document_value =
        parse_json_document(document_bytes).map_err(|json_error| json_error.to_string())?;
    let JsonValue::ObjectMembers(member_items) = document_value else {
        return Err(format!(
            "it must be an object of settings, as in {{\"memory_limit\": \"256M\"}}, not {}",
            document_value.describe_value_kind()
        ));
    };
    convert_setting_members(member_items)
}

/// The settings of an object of settings (a settings file, or a host's
/// `settings` in the hosts file).
pub fn convert_setting_members(
    member_items: Vec<(String, JsonValue)>,
) -> Result<Vec<(String, String)>, String> {
    let mut setting_items = Vec::with_capacity(member_items.len());
    for (setting_name, setting_value) in member_items {
        if !is_known_setting(&setting_name) {
            return Err(format!(
                "\"{}\" is not a PHP setting this nphp knows",
                setting_name.escape_debug()
            ));
        }
        let setting_text = match setting_value {
            JsonValue::StringText(setting_text) => setting_text,
            JsonValue::NumberText(number_text) => number_text,
            JsonValue::BooleanFlag(true) => "1".to_string(),
            JsonValue::BooleanFlag(false) => String::new(),
            other_value => {
                return Err(format!(
                    "the setting \"{setting_name}\" is {}; give a string, a number, true or false",
                    other_value.describe_value_kind()
                ));
            }
        };
        if setting_text.contains('\0') {
            return Err(format!(
                "the value of the setting \"{setting_name}\" holds a NUL character"
            ));
        }
        setting_items.push((setting_name, setting_text));
    }
    Ok(setting_items)
}

/// Whether `setting_name` is a setting of the engine or of an extension
/// built into this binary (what `ini_get_all()` lists).
pub fn is_known_setting(setting_name: &str) -> bool {
    nphp_vm::script_runner::is_engine_setting(setting_name)
        || crate::extension_list::collect_extension_items()
            .iter()
            .any(|extension_module| {
                extension_module
                    .ini_items
                    .iter()
                    .any(|ini_entry| ini_entry.setting_name == setting_name)
            })
}

#[cfg(test)]
mod setting_json_tests {
    use super::convert_setting_document;

    #[test]
    fn converts_values_like_php_ini() {
        assert_eq!(
            convert_setting_document(
                br#"{"memory_limit": "256M", "precision": 17, "display_errors": false, "html_errors": true, "date.timezone": "UTC"}"#
            ),
            Ok(vec![
                ("memory_limit".to_string(), "256M".to_string()),
                ("precision".to_string(), "17".to_string()),
                ("display_errors".to_string(), String::new()),
                ("html_errors".to_string(), "1".to_string()),
                ("date.timezone".to_string(), "UTC".to_string()),
            ])
        );
        assert_eq!(convert_setting_document(b"{}"), Ok(vec![]));
    }

    #[test]
    fn refuses_unknown_names_and_wrong_types() {
        assert_eq!(
            convert_setting_document(br#"{"memory_limt": "1G"}"#),
            Err("\"memory_limt\" is not a PHP setting this nphp knows".to_string())
        );
        assert_eq!(
            convert_setting_document(br#"{"xdebug.mode": "debug"}"#),
            Err("\"xdebug.mode\" is not a PHP setting this nphp knows".to_string())
        );
        assert_eq!(
            convert_setting_document(br#"{"memory_limit": null}"#),
            Err(
                "the setting \"memory_limit\" is null; give a string, a number, true or false"
                    .to_string()
            )
        );
        assert_eq!(
            convert_setting_document(br#"{"memory_limit": ["1G"]}"#),
            Err(
                "the setting \"memory_limit\" is an array; give a string, a number, true or false"
                    .to_string()
            )
        );
        assert_eq!(
            convert_setting_document(br#"["memory_limit"]"#),
            Err("it must be an object of settings, as in {\"memory_limit\": \"256M\"}, not an array"
                .to_string())
        );
        assert_eq!(
            convert_setting_document(br#"{"precision": "1\u0000"}"#),
            Err("the value of the setting \"precision\" holds a NUL character".to_string())
        );
        assert_eq!(
            convert_setting_document(b"{\"precision\": 1,\n\"precision\": 2}"),
            Err("line 2, column 1: the key \"precision\" is given twice".to_string())
        );
    }
}
