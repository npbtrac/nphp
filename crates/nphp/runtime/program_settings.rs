//! The settings of a compiled program (epic 16, #126, story 4): part of
//! the runtime's pieces for names and for `eval`, which both change
//! them in the program's memory.
//!
//! The program carries the settings it was compiled with
//! ([`SETTINGS_BLOCK_ADDRESS`] points at them; 0 for PHP's built-in
//! ones): it reads no ini file when it runs. A setting the script
//! changes is kept in a string of the heap ([`SettingsState`]), which
//! `ini_get` gives as it is, one use more; what the
//! code reads to show a message, `display_errors` and `log_errors`, is
//! in [`SHOW_RULE_ADDRESS`], and `error_reporting`'s level in
//! [`ERROR_LEVEL_ADDRESS`].

use crate::extension_links::{ITEM_DONE, ItemAction, ItemRequest, NO_ITEM, NO_MEMORY, ask_extensions};
use crate::native_layout::{
    ERROR_LEVEL_ADDRESS, SETTINGS_BLOCK_ADDRESS, SETTINGS_STATE_ADDRESS, SHOW_RULE_ADDRESS,
};
use crate::php_messages::{E_ALL, ShowRule};
use crate::php_settings::{
    CLI_CONFIG_ITEMS, OWN_SETTING_COUNT, OwnSetting, SettingChange, SettingPlace, SettingsBlock,
    check_setting_on, find_display_mode, find_error_level,
};
use crate::text_heap::{self, TextBlock, find_text_bytes};
use crate::value_cells::{allocate_uncounted, find_heap_state};

/// The settings the script changed, and strings kept to be given again.
#[repr(C)]
struct SettingsState {
    /// For each of nphp's own settings, its value when its bit of
    /// `changed_bits` is set: a string of the heap, one use the state's.
    value_blocks: [*mut TextBlock; OWN_SETTING_COUNT],
    changed_bits: u64,
    /// For each of nphp's own settings, a string the state keeps (one
    /// use its own; null for none): the value a change replaced, or
    /// the value it started with, once `ini_get` read it. A value that
    /// comes back is this string again, with nothing made.
    spare_blocks: [*mut TextBlock; OWN_SETTING_COUNT],
    /// The last names of PHP's settings nphp doesn't have that `ini_get`
    /// read as strings, each with the string of its built-in value (a
    /// script can't change it), or null for no such setting (`false`);
    /// a use of each is the state's.
    fixed_items: [(*mut TextBlock, *mut TextBlock); KEPT_FIXED_NAMES],
    /// The last levels `error_reporting(level)` set, each with the string
    /// of the setting it gave (a use of each is the state's; null for
    /// none), most recent first: a level set again takes its string, with
    /// no number written or read.
    level_items: [(i64, *mut TextBlock); KEPT_LEVELS],
}

/// How many levels [`SettingsState`] keeps.
const KEPT_LEVELS: usize = 2;

/// How many names of PHP's settings [`SettingsState`] keeps.
const KEPT_FIXED_NAMES: usize = 4;

/// What [`find_fixed_value`] found for the name of one of PHP's
/// settings.
pub enum FixedValue {
    /// Its built-in value: a string, one use the caller's.
    GivenText(*mut TextBlock),
    /// One of an extension, whose value may change.
    OtherSetting,
    /// No such setting.
    NoSetting,
    /// No memory for the string.
    NoMemory,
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

    fn read_extension_value(&self, setting_name: &[u8]) -> Option<Option<&[u8]>> {
        read_extension_value(setting_name)
    }

    fn write_extension_value(
        &mut self,
        setting_name: &[u8],
        value_bytes: &[u8],
    ) -> Option<SettingChange<'static>> {
        let mut item_request = ItemRequest::create_request(value_bytes);
        match ask_extensions(ItemAction::ChangeSetting, setting_name, &mut item_request) {
            NO_ITEM => None,
            ITEM_DONE => Some(SettingChange::Changed(None)),
            NO_MEMORY => Some(SettingChange::NoMemory),
            _ => Some(SettingChange::Refused),
        }
    }

    fn restore_extension_value(&mut self, setting_name: &[u8]) {
        ask_extensions(
            ItemAction::RestoreSetting,
            setting_name,
            &mut ItemRequest::create_request(&[]),
        );
    }
}

/// The value of a setting of an extension now; `None` when none the
/// program carries has this name.
pub fn read_extension_value(setting_name: &[u8]) -> Option<Option<&'static [u8]>> {
    let mut item_request = ItemRequest::create_request(&[]);
    (ask_extensions(ItemAction::ReadSetting, setting_name, &mut item_request) != NO_ITEM)
        // Safety: a piece just answered.
        .then(|| unsafe { item_request.view_value() })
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
        // Safety: a live block the state keeps until the setting changes
        // again; the callers copy the value before they change it.
        return Some(unsafe { view_block(settings_state.value_blocks[own_setting as usize]) });
    }
    read_start_value(own_setting)
}

/// The value of one of nphp's own settings as a string (`""` for
/// `null`), one use more for the caller: the setting's string, or the
/// one kept of its start value; null when there is no memory for it.
pub fn read_own_block(own_setting: OwnSetting) -> *mut TextBlock {
    let Some(settings_state) = create_settings_state() else {
        return core::ptr::null_mut();
    };
    let own_index = own_setting as usize;
    let given_block = if settings_state.changed_bits & (1 << own_index) != 0 {
        settings_state.value_blocks[own_index]
    } else {
        let start_bytes = read_start_value(own_setting).unwrap_or_default();
        let spare_block = settings_state.spare_blocks[own_index];
        // Safety: a spare block is live while the state holds it.
        if spare_block.is_null() || unsafe { view_block(spare_block) } != start_bytes {
            let start_block = create_block(start_bytes);
            if start_block.is_null() {
                return start_block;
            }
            replace_spare(settings_state, own_index, start_block);
        }
        settings_state.spare_blocks[own_index]
    };
    // Safety: a live block the state holds.
    unsafe { text_heap::retain_text(given_block) };
    given_block
}

/// `ini_set` of one of nphp's own settings to the string `value_block`
/// (live), which the setting keeps, one use more, and what it changes;
/// the value it replaces stays as the setting's spare string.
pub fn write_own_block(own_setting: OwnSetting, value_block: *mut TextBlock) -> bool {
    let Some(settings_state) = create_settings_state() else {
        return false;
    };
    // Safety: the caller gives a live block.
    unsafe { text_heap::retain_text(value_block) };
    set_value_block(settings_state, own_setting, value_block);
    true
}

/// What `ini_get` gives for the name of one of PHP's settings nphp
/// doesn't have, the string `name_block` (live): from the names kept,
/// or found and kept.
pub fn find_fixed_value(name_block: *mut TextBlock) -> FixedValue {
    let Some(settings_state) = create_settings_state() else {
        return FixedValue::NoMemory;
    };
    // Safety: the caller gives a live block; kept names are live while
    // the state holds them.
    let name_bytes = unsafe { view_block(name_block) };
    let kept_index = settings_state.fixed_items.iter().position(|&(kept_name, _)| {
        // Safety: as above.
        !kept_name.is_null() && unsafe { view_block(kept_name) } == name_bytes
    });
    let kept_index = match kept_index {
        Some(kept_index) => kept_index,
        None => {
            if read_extension_value(name_bytes).is_some() {
                return FixedValue::OtherSetting;
            }
            let value_block = match crate::php_settings::find_php_setting(name_bytes) {
                Some(php_setting) => {
                    let value_block = create_block(php_setting.built_in_value.unwrap_or_default());
                    if value_block.is_null() {
                        return FixedValue::NoMemory;
                    }
                    value_block
                }
                None => core::ptr::null_mut(),
            };
            let fixed_items = &mut settings_state.fixed_items;
            let (old_name, old_value) = fixed_items[KEPT_FIXED_NAMES - 1];
            for old_block in [old_name, old_value] {
                if !old_block.is_null() {
                    // Safety: a use the state held, given up once.
                    unsafe { text_heap::release_text(find_heap_state(), old_block) };
                }
            }
            fixed_items.copy_within(..KEPT_FIXED_NAMES - 1, 1);
            // Safety: the caller gives a live block.
            unsafe { text_heap::retain_text(name_block) };
            fixed_items[0] = (name_block, value_block);
            0
        }
    };
    let value_block = settings_state.fixed_items[kept_index].1;
    if value_block.is_null() {
        return FixedValue::NoSetting;
    }
    // Safety: a live block the state holds.
    unsafe { text_heap::retain_text(value_block) };
    FixedValue::GivenText(value_block)
}

/// Gives one of nphp's settings a new value, and does what it changes;
/// false when there is no memory for it.
pub fn write_own_value(own_setting: OwnSetting, value_bytes: &[u8]) -> bool {
    let Some(settings_state) = create_settings_state() else {
        return false;
    };
    let own_index = own_setting as usize;
    let value_block = settings_state.value_blocks[own_index];
    // Safety: the state's blocks are live while it holds them.
    if settings_state.changed_bits & (1 << own_index) != 0
        && unsafe { view_block(value_block) } == value_bytes
    {
        // The same value (`set_time_limit` again): the count starts again.
        apply_value(own_setting, Some(value_bytes));
        return true;
    }
    let spare_block = settings_state.spare_blocks[own_index];
    // Safety: as above.
    let new_block = if !spare_block.is_null() && unsafe { view_block(spare_block) } == value_bytes {
        // The value a change replaced comes back: its string, one use more.
        // Safety: as above.
        unsafe { text_heap::retain_text(spare_block) };
        spare_block
    } else {
        let new_block = create_block(value_bytes);
        if new_block.is_null() {
            return false;
        }
        new_block
    };
    set_value_block(settings_state, own_setting, new_block);
    true
}

/// `error_reporting(level)`: the setting `error_reporting` takes the
/// level's number, and errors are reported by it; false when there is
/// no memory for it.
pub fn write_level_value(error_level: i64) -> bool {
    let Some(settings_state) = create_settings_state() else {
        return false;
    };
    let level_items = &mut settings_state.level_items;
    let level_index = match level_items
        .iter()
        .position(|&(kept_level, kept_block)| !kept_block.is_null() && kept_level == error_level)
    {
        Some(level_index) => level_index,
        None => {
            let mut integer_buffer = [0; 20];
            let level_block = create_block(crate::value_rules::format_integer(error_level, &mut integer_buffer));
            if level_block.is_null() {
                return false;
            }
            let old_block = level_items[KEPT_LEVELS - 1].1;
            if !old_block.is_null() {
                release_block(old_block);
            }
            level_items[KEPT_LEVELS - 1] = (error_level, level_block);
            KEPT_LEVELS - 1
        }
    };
    level_items[..=level_index].rotate_right(1);
    let level_block = level_items[0].1;
    // Safety: a live block the state holds; the setting's use of it.
    unsafe { text_heap::retain_text(level_block) };
    let own_index = OwnSetting::ErrorReporting as usize;
    if settings_state.changed_bits & (1 << own_index) != 0 {
        replace_spare(settings_state, own_index, settings_state.value_blocks[own_index]);
    }
    settings_state.value_blocks[own_index] = level_block;
    settings_state.changed_bits |= 1 << own_index;
    // PHP keeps the level in a C `int`: its low 32 bits.
    // Safety: a fixed field of the program's memory.
    unsafe { *(ERROR_LEVEL_ADDRESS as *mut i64) = i64::from(error_level as i32) ^ E_ALL };
    true
}

/// Gives one of nphp's settings back the value it started with
/// (`ini_restore`).
pub fn restore_own_value(own_setting: OwnSetting) {
    if let Some(settings_state) = find_settings_state() {
        let own_index = own_setting as usize;
        if settings_state.changed_bits & (1 << own_index) != 0 {
            settings_state.changed_bits &= !(1 << own_index);
            release_block(settings_state.value_blocks[own_index]);
            settings_state.value_blocks[own_index] = core::ptr::null_mut();
        }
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

/// The setting's value becomes `new_block`, whose use the state takes;
/// the value it had stays as its spare string. Then what it changes.
fn set_value_block(settings_state: &mut SettingsState, own_setting: OwnSetting, new_block: *mut TextBlock) {
    let own_index = own_setting as usize;
    if settings_state.changed_bits & (1 << own_index) != 0 {
        replace_spare(settings_state, own_index, settings_state.value_blocks[own_index]);
    }
    settings_state.value_blocks[own_index] = new_block;
    settings_state.changed_bits |= 1 << own_index;
    // Safety: the block is live while the state holds it.
    apply_value(own_setting, Some(unsafe { view_block(new_block) }));
}

/// The setting's spare string becomes `spare_block`, whose use the state
/// takes; the one before is let go of.
fn replace_spare(settings_state: &mut SettingsState, own_index: usize, spare_block: *mut TextBlock) {
    // The same string again gave the state two uses of it: one goes.
    let old_block = core::mem::replace(&mut settings_state.spare_blocks[own_index], spare_block);
    if !old_block.is_null() {
        release_block(old_block);
    }
}

/// The state lets go of one use of a string.
fn release_block(text_block: *mut TextBlock) {
    // Safety: the callers give a block the state held a use of, once.
    unsafe { text_heap::release_text(find_heap_state(), text_block) };
}

/// A new string of the heap (counted, as the script's are) of these
/// bytes, one use; null when there is no memory for it.
fn create_block(text_bytes: &[u8]) -> *mut TextBlock {
    // Safety: the heap's state is the program's.
    let text_block = unsafe { text_heap::allocate_text(find_heap_state(), text_bytes.len() as u64) };
    if !text_block.is_null() {
        // Safety: the new block holds `text_bytes.len()` bytes.
        unsafe {
            core::ptr::copy_nonoverlapping(text_bytes.as_ptr(), find_text_bytes(text_block), text_bytes.len());
        }
    }
    text_block
}

/// The bytes of a live string.
///
/// # Safety
/// `text_block` is a live block, which outlives the bytes' use.
unsafe fn view_block(text_block: *mut TextBlock) -> &'static [u8] {
    // Safety: as the caller promises.
    unsafe { core::slice::from_raw_parts(find_text_bytes(text_block), (*text_block).text_length as usize) }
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
        spare_blocks: [core::ptr::null_mut(); OWN_SETTING_COUNT],
        fixed_items: [(core::ptr::null_mut(), core::ptr::null_mut()); KEPT_FIXED_NAMES],
        level_items: [(0, core::ptr::null_mut()); KEPT_LEVELS],
    };
    // Safety: a fixed field of the program's memory.
    unsafe { *(SETTINGS_STATE_ADDRESS as *mut u64) = settings_state as *mut SettingsState as u64 };
    Some(settings_state)
}
