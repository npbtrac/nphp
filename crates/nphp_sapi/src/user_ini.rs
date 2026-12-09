//! `.user.ini` files, read for each request by `nphp fpm` and `nphp-cgi`
//! as php-fpm and php-cgi read them (php-src's `sapi_cgi_activate()` and
//! `php_cgi_ini_activate_user_config()`), for sites that run from the
//! disk rather than from a bundle (#20).
//!
//! - The file is named by `user_ini.filename` (`.user.ini`; empty turns
//!   this off) and is looked for in the script's folder and, when that
//!   folder is inside `DOCUMENT_ROOT`, in every folder from the document
//!   root down to it; a file further down wins.
//! - Only settings PHP lets a folder change (`INI_PERDIR`) are applied;
//!   others, and names that are no setting, are left out silently.
//! - What a folder's files say is kept for `user_ini.cache_ttl` seconds
//!   (300) before they are read again.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use nphp_ext_api::ini_syntax::{
    EnvironmentLookup, IniEvent, IniLookup, IniScannerMode, find_startup_constant, parse_ini_source,
};
use nphp_vm::VmSetting;

/// How many folders the cache keeps before it starts over.
const CACHE_FOLDER_LIMIT: usize = 4096;

/// The settings of the `.user.ini` files for a script, to apply over the
/// request's settings: `script_path` is the script
/// (`SG(request_info).path_translated`), `document_root` the request's
/// `DOCUMENT_ROOT`.
pub fn collect_user_settings(
    vm_setting: &VmSetting,
    script_path: &[u8],
    document_root: &[u8],
) -> Vec<(String, String)> {
    let file_name = read_configured_value(vm_setting, "user_ini.filename")
        .unwrap_or_else(|| ".user.ini".to_string());
    if file_name.is_empty() {
        return Vec::new();
    }
    let cache_seconds = read_configured_value(vm_setting, "user_ini.cache_ttl")
        .and_then(|ttl_text| ttl_text.trim().parse::<i64>().ok())
        .unwrap_or(300);
    let Some(folder_path) = find_script_folder(script_path) else {
        return Vec::new();
    };
    let request_time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since_epoch| since_epoch.as_secs() as i64);
    let cache_key = [folder_path.as_slice(), b"\0", file_name.as_bytes()].concat();
    let cache_lock = USER_INI_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let cached_items = cache_lock
        .lock()
        .ok()
        .and_then(|cache_map| cache_map.get(&cache_key).cloned())
        .filter(|(expiry_time, _)| request_time <= *expiry_time)
        .map(|(_, setting_items)| setting_items);
    let setting_items = match cached_items {
        Some(setting_items) => setting_items,
        None => {
            let setting_items = read_folder_settings(&folder_path, document_root, &file_name);
            if let Ok(mut cache_map) = cache_lock.lock() {
                if cache_map.len() >= CACHE_FOLDER_LIMIT {
                    cache_map.clear();
                }
                cache_map.insert(
                    cache_key,
                    (
                        request_time.saturating_add(cache_seconds),
                        setting_items.clone(),
                    ),
                );
            }
            setting_items
        }
    };
    setting_items
        .into_iter()
        .filter(|(setting_name, _)| {
            is_known_setting(vm_setting, setting_name)
                && nphp_vm::script_runner::find_access_level(setting_name)
                    & nphp_vm::script_runner::INI_PERDIR
                    != 0
        })
        .collect()
}

/// Each folder's settings, kept until they expire: the time (seconds
/// since 1970) after which they are read again, and the settings.
type CachedFolder = (i64, Vec<(String, String)>);

static USER_INI_CACHE: OnceLock<Mutex<HashMap<Vec<u8>, CachedFolder>>> = OnceLock::new();

/// The constants of php.ini, and `${name}` from the environment.
struct UserIniLookup;

impl IniLookup for UserIniLookup {
    fn find_constant(&self, constant_name: &[u8]) -> Option<Vec<u8>> {
        find_startup_constant(constant_name)
            .map(|constant_value| constant_value.as_bytes().to_vec())
    }

    fn find_variable(&self, variable_name: &[u8]) -> Option<Vec<u8>> {
        EnvironmentLookup.find_variable(variable_name)
    }
}

fn read_configured_value(vm_setting: &VmSetting, setting_name: &str) -> Option<String> {
    vm_setting
        .configured_ini_items
        .iter()
        .rev()
        .find(|(configured_name, _)| configured_name == setting_name)
        .map(|(_, configured_value)| configured_value.clone())
}

fn is_known_setting(vm_setting: &VmSetting, setting_name: &str) -> bool {
    nphp_vm::script_runner::is_engine_setting(setting_name)
        || vm_setting.extension_items.iter().any(|extension_module| {
            extension_module
                .ini_items
                .iter()
                .any(|ini_entry| ini_entry.setting_name == setting_name)
        })
}

/// The script's folder with a `/` at the end, made absolute from the
/// current folder when it isn't (php-src's `zend_dirname()` and
/// `tsrm_realpath()`); `None` when a relative folder doesn't exist.
fn find_script_folder(script_path: &[u8]) -> Option<Vec<u8>> {
    let mut folder_path = match script_path.iter().rposition(|&path_byte| path_byte == b'/') {
        Some(0) => b"/".to_vec(),
        Some(slash_offset) => script_path[..slash_offset].to_vec(),
        None => b".".to_vec(),
    };
    if !folder_path.starts_with(b"/") {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};
        let relative_path = std::path::Path::new(std::ffi::OsStr::from_bytes(&folder_path));
        folder_path = std::fs::canonicalize(relative_path)
            .ok()?
            .into_os_string()
            .into_vec();
    }
    if !folder_path.ends_with(b"/") {
        folder_path.push(b'/');
    }
    Some(folder_path)
}

/// The settings of the files from the document root down to
/// `folder_path` (which ends with `/`), or of `folder_path`'s file alone
/// when it is outside the document root; later files win.
fn read_folder_settings(
    folder_path: &[u8],
    document_root: &[u8],
    file_name: &str,
) -> Vec<(String, String)> {
    let mut setting_items = Vec::new();
    let document_root = document_root.strip_suffix(b"/").unwrap_or(document_root);
    if folder_path.len() > document_root.len() && folder_path.starts_with(document_root) {
        // php-src cuts the path at each `/` after the document root:
        // the document root itself, then each folder down to the script's.
        for (slash_offset, _) in folder_path
            .iter()
            .enumerate()
            .skip(document_root.len())
            .filter(|(_, path_byte)| **path_byte == b'/')
        {
            read_user_file(&folder_path[..slash_offset], file_name, &mut setting_items);
        }
    } else {
        let trimmed_folder = folder_path.strip_suffix(b"/").unwrap_or(folder_path);
        read_user_file(trimmed_folder, file_name, &mut setting_items);
    }
    setting_items
}

/// Adds the settings of `<folder_path>/<file_name>` when it is a regular
/// file. A syntax error ends the file there: the settings before it
/// count, as in php-src.
fn read_user_file(folder_path: &[u8], file_name: &str, setting_items: &mut Vec<(String, String)>) {
    use std::os::unix::ffi::OsStrExt;
    let file_path = [folder_path, b"/", file_name.as_bytes()].concat();
    let file_path = std::path::Path::new(std::ffi::OsStr::from_bytes(&file_path));
    if !std::fs::metadata(file_path).is_ok_and(|file_metadata| file_metadata.is_file()) {
        return;
    }
    let Ok(source_bytes) = std::fs::read(file_path) else {
        return;
    };
    let mut is_special_section = false;
    let _ = parse_ini_source(
        &source_bytes,
        IniScannerMode::Normal,
        &UserIniLookup,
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
                setting_items.push((
                    String::from_utf8_lossy(&entry_name).trim().to_string(),
                    String::from_utf8_lossy(&entry_value.convert_to_bytes()).into_owned(),
                ));
            }
            _ => {}
        },
    );
}
