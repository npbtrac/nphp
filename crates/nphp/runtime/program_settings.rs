//! The settings of a compiled program (epic 16, #126, story 4): part of
//! the runtime's pieces for names and for `eval`, which both change
//! them in the program's memory.
//!
//! The program carries the settings it was compiled with
//! ([`SETTINGS_BLOCK_ADDRESS`] points at them; 0 for PHP's built-in
//! ones): it reads no ini file when it runs. A setting the script
//! changes is kept in a block of the heap ([`SettingsState`]); what the
//! code reads to show a message, `display_errors` and `log_errors`, is
//! in [`SHOW_RULE_ADDRESS`], and `error_reporting`'s level in
//! [`ERROR_LEVEL_ADDRESS`].

use crate::native_layout::{
    ERROR_LEVEL_ADDRESS, SETTINGS_BLOCK_ADDRESS, SETTINGS_STATE_ADDRESS, SHOW_RULE_ADDRESS,
};
use crate::php_messages::{E_ALL, ShowRule};
use crate::php_settings::{
    CLI_CONFIG_ITEMS, OWN_SETTING_COUNT, OwnSetting, SettingPlace, SettingsBlock,
    check_setting_on, find_display_mode, find_error_level,
};
use crate::text_heap::{TextBlock, find_text_bytes};
use crate::value_cells::{allocate_uncounted, release_uncounted};

/// The settings the script changed: for each of nphp's own, its value
/// (a block of the heap; null for an empty one) when its bit of
/// `changed_bits` is set.
#[repr(C)]
struct SettingsState {
    value_blocks: [*mut TextBlock; OWN_SETTING_COUNT],
    changed_bits: u64,
}

/// The program's memory, as the place of nphp's own settings.
pub struct ProgramPlace;

impl SettingPlace for ProgramPlace {
    fn read_own_value(&self, own_setting: OwnSetting) -> Option<&[u8]> {
        read_own_value(own_setting)
    }

    fn write_own_value(&mut self, own_setting: OwnSetting, value_bytes: &[u8]) -> bool {
        write_own_value(own_setting, value_bytes)
    }

    fn restore_own_value(&mut self, own_setting: OwnSetting) {
        restore_own_value(own_setting);
    }
}

/// The settings the program was compiled with; none for PHP's built-in
/// ones.
pub fn find_settings_block() -> Option<SettingsBlock<'static>> {
    // Safety: a fixed field of the program's memory.
    let block_address = unsafe { *(SETTINGS_BLOCK_ADDRESS as *const u64) };
    if block_address == 0 {
        return None;
    }
    // Safety: nphp wrote the block in the program's constant data when it
    // compiled it: its length on 8 bytes, then that many bytes.
    let block_bytes = unsafe {
        let block_length = *(block_address as *const u64) as usize;
        core::slice::from_raw_parts((block_address + 8) as *const u8, block_length)
    };
    Some(SettingsBlock::create_block(block_bytes))
}

/// The value one of nphp's settings had when the script started.
pub fn read_start_value(own_setting: OwnSetting) -> Option<&'static [u8]> {
    match find_settings_block() {
        Some(settings_block) => settings_block.find_record(own_setting as usize),
        None => own_setting.find_built_in_value(),
    }
}

/// The value one of nphp's settings has now (`None`: `null`).
pub fn read_own_value(own_setting: OwnSetting) -> Option<&'static [u8]> {
    if let Some(settings_state) = find_settings_state()
        && settings_state.changed_bits & (1 << own_setting as u32) != 0
    {
        // OwnSetting has OWN_SETTING_COUNT values, so no index here is out
        // of bounds.
        let value_block = settings_state.value_blocks[own_setting as usize];
        if value_block.is_null() {
            return Some(b"");
        }
        // Safety: a live block the state keeps until the setting changes
        // again; the callers copy the value before they change it.
        return Some(unsafe {
            core::slice::from_raw_parts(find_text_bytes(value_block), (*value_block).text_length as usize)
        });
    }
    read_start_value(own_setting)
}

/// Gives one of nphp's settings a new value, and does what it changes;
/// false when there is no memory for it.
pub fn write_own_value(own_setting: OwnSetting, value_bytes: &[u8]) -> bool {
    let Some(settings_state) = create_settings_state() else {
        return false;
    };
    let value_block = if value_bytes.is_empty() {
        core::ptr::null_mut()
    } else {
        let value_block = allocate_uncounted(value_bytes.len() as u64);
        if value_block.is_null() {
            return false;
        }
        // Safety: the new block holds `value_bytes.len()` bytes.
        unsafe {
            core::ptr::copy_nonoverlapping(
                value_bytes.as_ptr(),
                find_text_bytes(value_block),
                value_bytes.len(),
            );
        }
        value_block
    };
    release_value_block(settings_state, own_setting);
    settings_state.value_blocks[own_setting as usize] = value_block;
    settings_state.changed_bits |= 1 << own_setting as u32;
    apply_value(own_setting, Some(value_bytes));
    true
}

/// Gives one of nphp's settings back the value it started with
/// (`ini_restore`).
pub fn restore_own_value(own_setting: OwnSetting) {
    if let Some(settings_state) = find_settings_state() {
        release_value_block(settings_state, own_setting);
        settings_state.changed_bits &= !(1 << own_setting as u32);
    }
    apply_value(own_setting, read_start_value(own_setting));
}

/// The value of the configuration's entry `entry_name` (`get_cfg_var`).
pub fn read_config_entry(entry_name: &[u8]) -> Option<&'static [u8]> {
    match find_settings_block() {
        Some(settings_block) => settings_block.find_entry(entry_name),
        None => CLI_CONFIG_ITEMS
            .iter()
            .find(|(item_name, _)| item_name.as_bytes() == entry_name)
            .map(|(_, item_value)| item_value.as_bytes()),
    }
}

/// The ini file read when the program was compiled
/// (`php_ini_loaded_file`).
pub fn read_loaded_file() -> Option<&'static [u8]> {
    find_settings_block()?.find_record(SettingsBlock::LOADED_FILE_RECORD)
}

/// The files of the scanned folders then (`php_ini_scanned_files`).
pub fn read_scanned_files() -> Option<&'static [u8]> {
    find_settings_block()?.find_record(SettingsBlock::SCANNED_FILES_RECORD)
}

/// How PHP's messages are shown now.
pub fn read_show_rule() -> ShowRule {
    // Safety: a fixed field of the program's memory.
    ShowRule::read_field_value(unsafe { *(SHOW_RULE_ADDRESS as *const u64) })
}

/// Does what a setting's new value changes: how messages are shown, or
/// the level of errors reported.
fn apply_value(own_setting: OwnSetting, value_bytes: Option<&[u8]>) {
    let mut show_rule = read_show_rule();
    match own_setting {
        OwnSetting::DisplayErrors => show_rule.display_mode = find_display_mode(value_bytes),
        OwnSetting::LogErrors => {
            show_rule.is_logged = value_bytes.is_some_and(check_setting_on);
        }
        OwnSetting::ErrorReporting => {
            // Safety: a fixed field of the program's memory.
            unsafe { *(ERROR_LEVEL_ADDRESS as *mut i64) = find_error_level(value_bytes) ^ E_ALL };
            return;
        }
        OwnSetting::MemoryLimit => {
            crate::script_memory::change_memory_limit(crate::php_settings::find_limit_bytes(
                value_bytes,
            ));
            return;
        }
        OwnSetting::MaxExecutionTime => {
            crate::script_clock::start_time_limit(crate::script_clock::find_time_seconds(
                value_bytes,
            ));
            return;
        }
    }
    // Safety: a fixed field of the program's memory.
    unsafe { *(SHOW_RULE_ADDRESS as *mut u64) = show_rule.create_field_value() };
}

fn release_value_block(settings_state: &mut SettingsState, own_setting: OwnSetting) {
    let value_block = settings_state.value_blocks[own_setting as usize];
    if !value_block.is_null() {
        // Safety: a block of allocate_uncounted the state held, set to
        // null right after, so it is let go of once.
        unsafe { release_uncounted(value_block) };
        settings_state.value_blocks[own_setting as usize] = core::ptr::null_mut();
    }
}

fn find_settings_state() -> Option<&'static mut SettingsState> {
    // Safety: a fixed field of the program's memory.
    let state_address = unsafe { *(SETTINGS_STATE_ADDRESS as *const u64) };
    // Safety: when not 0, the state create_settings_state made, which is
    // never freed; no caller keeps it across a call into the script.
    (state_address != 0).then(|| unsafe { &mut *(state_address as *mut SettingsState) })
}

/// The state, made when it is not yet; none when there is no memory.
fn create_settings_state() -> Option<&'static mut SettingsState> {
    if let Some(settings_state) = find_settings_state() {
        return Some(settings_state);
    }
    let state_block = allocate_uncounted(core::mem::size_of::<SettingsState>() as u64);
    if state_block.is_null() {
        return None;
    }
    // Safety: a new block of the state's size, aligned to 8 bytes as all
    // blocks are; it is written whole before it is read.
    let settings_state = unsafe { &mut *(find_text_bytes(state_block) as *mut SettingsState) };
    *settings_state = SettingsState {
        value_blocks: [core::ptr::null_mut(); OWN_SETTING_COUNT],
        changed_bits: 0,
    };
    // Safety: a fixed field of the program's memory.
    unsafe { *(SETTINGS_STATE_ADDRESS as *mut u64) = settings_state as *mut SettingsState as u64 };
    Some(settings_state)
}
