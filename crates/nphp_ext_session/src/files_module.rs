//! The `files` save handler (php-src's `mod_files.c`): each session is a
//! file `sess_<id>` in `session.save_path`, locked (`flock`) while the
//! session is open.
//!
//! `session.save_path` is `[N;[MODE;]]/path`: `N` levels of folders named
//! by the id's first characters (which the script makes), and the mode
//! new files get (octal, `0600` by default). An empty path is the
//! system's temporary folder. Garbage collection deletes the files not
//! modified for `session.gc_maxlifetime` seconds (only without levels).

use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use nphp_ext_api::{
    DiagnosticLevel, FileKind, FileLockKind, FileOpenOption, NativeContext, OpenFile, PhpString,
    PhpValue,
};

use crate::session_core::create_session_id;
use crate::session_state::{get_session_state, report_session_diagnostic, report_session_warning};

/// `MAXPATHLEN`.
const MAX_PATH_LENGTH: usize = 4096;
/// `FILE_PREFIX`.
const FILE_NAME_PREFIX: &[u8] = b"sess_";

/// The files handler's data while it is open (`ps_files`).
pub(crate) struct FilesData {
    /// The id of the open file.
    last_key: Option<Vec<u8>>,
    base_dir: Vec<u8>,
    dir_depth: u64,
    file_mode: u32,
    open_file: Option<Box<dyn OpenFile>>,
}

/// php-src's `php_session_valid_key()`: 1 to 256 of `[a-zA-Z0-9,-]`.
pub(crate) fn is_valid_session_key(key_bytes: &[u8]) -> bool {
    !key_bytes.is_empty()
        && key_bytes.len() <= 256
        && key_bytes
            .iter()
            .all(|key_byte| key_byte.is_ascii_alphanumeric() || matches!(key_byte, b',' | b'-'))
}

/// `PS_OPEN_FUNC(files)`: reads the save path.
pub(crate) fn open_files_module(native_context: &mut dyn NativeContext, save_path: &[u8]) -> bool {
    let save_path = &save_path[..save_path
        .iter()
        .position(|path_byte| *path_byte == 0)
        .unwrap_or(save_path.len())];
    let save_path = if save_path.is_empty() {
        match nphp_ext_standard::run_sys_get_temp_dir(native_context) {
            Ok(PhpValue::String(temp_dir)) => temp_dir.get_byte_slice().to_vec(),
            _ => b"/tmp".to_vec(),
        }
    } else {
        save_path.to_vec()
    };
    // Up to three parts split at `;`: the last one is the path.
    let mut part_items: Vec<&[u8]> = Vec::new();
    let mut part_start = 0;
    while let Some(separator_offset) = save_path[part_start..]
        .iter()
        .position(|path_byte| *path_byte == b';')
    {
        part_items.push(&save_path[part_start..]);
        part_start += separator_offset + 1;
        if part_items.len() > 1 {
            break;
        }
    }
    part_items.push(&save_path[part_start..]);
    let mut dir_depth = 0u64;
    let mut file_mode = 0o600u32;
    if part_items.len() > 1 {
        match parse_c_long(part_items[0], 10) {
            Some(depth_value) => dir_depth = depth_value as u64,
            None => {
                native_context.report_diagnostic(
                    DiagnosticLevel::Warning,
                    "The first parameter in session.save_path is invalid".to_string(),
                );
                return false;
            }
        }
    }
    if part_items.len() > 2 {
        match parse_c_long(part_items[1], 8) {
            Some(mode_value) if (0..=0o7777).contains(&mode_value) => file_mode = mode_value as u32,
            _ => {
                native_context.report_diagnostic(
                    DiagnosticLevel::Warning,
                    "The second parameter in session.save_path is invalid".to_string(),
                );
                return false;
            }
        }
    }
    let base_dir = part_items[part_items.len() - 1].to_vec();
    let session_state = get_session_state(native_context);
    if let Some(mut old_data) = session_state.files_data.take() {
        old_data.close_open_file();
    }
    session_state.files_data = Some(FilesData {
        last_key: None,
        base_dir,
        dir_depth,
        file_mode,
        open_file: None,
    });
    true
}

/// `PS_CLOSE_FUNC(files)`.
pub(crate) fn close_files_module(native_context: &mut dyn NativeContext) -> bool {
    if let Some(mut files_data) = get_session_state(native_context).files_data.take() {
        files_data.close_open_file();
    }
    true
}

/// `PS_READ_FUNC(files)`: the file's contents (empty for a new session);
/// `None` on failure.
pub(crate) fn read_files_module(
    native_context: &mut dyn NativeContext,
    session_key: &[u8],
) -> Option<PhpString> {
    run_with_files_data(native_context, |native_context, files_data| {
        files_data.open_session_file(native_context, session_key);
        let open_file = files_data.open_file.as_mut()?;
        let file_size = open_file.read_open_metadata().ok()?.file_size;
        if file_size == 0 {
            return Some(PhpString::create_empty());
        }
        let mut content_bytes = vec![0u8; usize::try_from(file_size).ok()?];
        let mut read_count = 0;
        let mut read_error = None;
        if let Err(seek_error) = open_file.seek_position(std::io::SeekFrom::Start(0)) {
            read_error = Some(seek_error);
        }
        while read_error.is_none() && read_count < content_bytes.len() {
            match open_file.read_bytes(&mut content_bytes[read_count..]) {
                Ok(0) => break,
                Ok(byte_count) => read_count += byte_count,
                Err(io_error) if io_error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(io_error) => read_error = Some(io_error),
            }
        }
        if let Some(read_error) = read_error {
            report_session_warning(
                native_context,
                &format!("Read failed: {}", describe_os_error(&read_error)),
            );
            return None;
        }
        if read_count != content_bytes.len() {
            report_session_warning(native_context, "Read returned less bytes than requested");
            return None;
        }
        Some(PhpString::from(content_bytes))
    })
    .flatten()
}

/// `PS_WRITE_FUNC(files)`.
pub(crate) fn write_files_module(
    native_context: &mut dyn NativeContext,
    session_key: &[u8],
    session_data: &[u8],
) -> bool {
    run_with_files_data(native_context, |native_context, files_data| {
        files_data.write_session_file(native_context, session_key, session_data)
    })
    .unwrap_or(false)
}

/// `PS_UPDATE_TIMESTAMP_FUNC(files)`: touches the file; writes it when it
/// isn't there yet (a new id).
pub(crate) fn update_files_timestamp(
    native_context: &mut dyn NativeContext,
    session_key: &[u8],
    session_data: &[u8],
) -> bool {
    run_with_files_data(native_context, |native_context, files_data| {
        let Some(file_path) = files_data.create_file_path(session_key) else {
            return false;
        };
        let now_seconds = read_now_seconds();
        let file_access = native_context.get_file_access();
        if file_access
            .set_file_time(make_path(&file_path), now_seconds, now_seconds)
            .is_err()
        {
            return files_data.write_session_file(native_context, session_key, session_data);
        }
        true
    })
    .unwrap_or(false)
}

/// `PS_DESTROY_FUNC(files)`: deletes the open session's file.
pub(crate) fn destroy_files_module(
    native_context: &mut dyn NativeContext,
    session_key: &[u8],
) -> bool {
    run_with_files_data(native_context, |native_context, files_data| {
        let Some(file_path) = files_data.create_file_path(session_key) else {
            return false;
        };
        if files_data.open_file.is_some() {
            files_data.close_open_file();
            let file_access = native_context.get_file_access();
            if file_access.remove_file(make_path(&file_path)).is_err()
                && file_access.is_path_present(make_path(&file_path))
            {
                return false;
            }
        }
        true
    })
    .unwrap_or(false)
}

/// `PS_GC_FUNC(files)`: how many files were deleted; -1 when the files
/// are in levels of folders (php-src leaves those to the system) or the
/// folder can't be read.
pub(crate) fn collect_files_garbage(
    native_context: &mut dyn NativeContext,
    max_lifetime: i64,
) -> i64 {
    run_with_files_data(native_context, |native_context, files_data| {
        if files_data.dir_depth != 0 {
            return -1;
        }
        let base_dir = files_data.base_dir.clone();
        clean_session_dir(native_context, &base_dir, max_lifetime)
    })
    .unwrap_or(-1)
}

/// `PS_CREATE_SID_FUNC(files)`: a new id whose file doesn't exist yet.
pub(crate) fn create_files_sid(native_context: &mut dyn NativeContext) -> Option<PhpString> {
    let mut failure_budget = 3;
    loop {
        let new_id = create_session_id(native_context);
        let has_collision = new_id.as_ref().is_some_and(|new_id| {
            run_with_files_data(native_context, |native_context, files_data| {
                files_data.has_session_file(native_context, new_id.get_byte_slice())
            })
            .unwrap_or(false)
        });
        if new_id.is_some() && !has_collision {
            return new_id;
        }
        failure_budget -= 1;
        if failure_budget < 0 {
            return None;
        }
    }
}

/// `PS_VALIDATE_SID_FUNC(files)`: whether the session's file exists.
pub(crate) fn validate_files_sid(
    native_context: &mut dyn NativeContext,
    session_key: &[u8],
) -> bool {
    run_with_files_data(native_context, |native_context, files_data| {
        files_data.has_session_file(native_context, session_key)
    })
    .unwrap_or(false)
}

impl FilesData {
    /// Closes the open file (which releases its lock).
    fn close_open_file(&mut self) {
        self.open_file = None;
    }

    /// `ps_files_path_create()`: `base/a/b/sess_<id>` for `N` levels.
    fn create_file_path(&self, session_key: &[u8]) -> Option<Vec<u8>> {
        let key_length = session_key.len() as u64;
        if key_length <= self.dir_depth {
            return None;
        }
        let needed_length = (self.base_dir.len() as u64)
            .saturating_add(self.dir_depth.saturating_mul(2))
            .saturating_add(key_length)
            .saturating_add(5 + FILE_NAME_PREFIX.len() as u64 + 1);
        if (MAX_PATH_LENGTH as u64) < needed_length {
            return None;
        }
        let mut file_path = self.base_dir.clone();
        file_path.push(b'/');
        for key_byte in session_key.iter().take(self.dir_depth as usize) {
            file_path.push(*key_byte);
            file_path.push(b'/');
        }
        file_path.extend_from_slice(FILE_NAME_PREFIX);
        file_path.extend_from_slice(session_key);
        Some(file_path)
    }

    /// `ps_files_key_exists()`.
    fn has_session_file(&self, native_context: &mut dyn NativeContext, session_key: &[u8]) -> bool {
        let Some(file_path) = self.create_file_path(session_key) else {
            return false;
        };
        native_context
            .get_file_access()
            .read_file_metadata(make_path(&file_path), true)
            .is_ok()
    }

    /// `ps_files_open()`: opens (creating it) and locks the session's
    /// file, unless it is open already.
    fn open_session_file(&mut self, native_context: &mut dyn NativeContext, session_key: &[u8]) {
        if self.open_file.is_some() && self.last_key.as_deref() == Some(session_key) {
            return;
        }
        self.last_key = None;
        self.close_open_file();
        if !is_valid_session_key(session_key) {
            report_session_warning(
                native_context,
                "Session ID is too long or contains illegal characters. Only the A-Z, a-z, 0-9, \"-\", and \",\" characters are allowed",
            );
            return;
        }
        let Some(file_path) = self.create_file_path(session_key) else {
            report_session_warning(
                native_context,
                &format!(
                    "Failed to create session data file path. Too short session ID, invalid save_path or path length exceeds {MAX_PATH_LENGTH} characters"
                ),
            );
            return;
        };
        self.last_key = Some(session_key.to_vec());
        let file_access = native_context.get_file_access();
        let session_path = make_path(&file_path);
        // `O_NOFOLLOW`: a link is never followed.
        let existing_metadata = file_access.read_file_metadata(session_path, false).ok();
        let open_result = if existing_metadata
            .as_ref()
            .is_some_and(|file_metadata| file_metadata.file_kind == FileKind::SymbolicLink)
        {
            Err(std::io::Error::from_raw_os_error(libc::ELOOP))
        } else {
            file_access.open_file(
                session_path,
                &FileOpenOption {
                    can_read: true,
                    can_write: true,
                    can_create: true,
                    ..FileOpenOption::default()
                },
            )
        };
        let mut open_file = match open_result {
            Ok(open_file) => open_file,
            Err(open_error) => {
                report_session_warning(
                    native_context,
                    &format!(
                        "open({}, O_RDWR) failed: {}",
                        String::from_utf8_lossy(&file_path),
                        describe_os_error(&open_error)
                    ),
                );
                return;
            }
        };
        if existing_metadata.is_none() {
            // A new file gets the save path's mode, less the umask.
            let _ = file_access.set_permission_mode(session_path, self.file_mode & !read_umask());
        }
        // The file must be ours (or root's), so another site's sessions
        // aren't taken over.
        let owner_id = open_file
            .read_open_metadata()
            .map(|file_metadata| file_metadata.user_id);
        // SAFETY: getuid() and geteuid() only read the process's ids.
        let (real_user, effective_user) = unsafe { (libc::getuid(), libc::geteuid()) };
        match owner_id {
            Ok(owner_id)
                if owner_id == 0
                    || owner_id == real_user
                    || owner_id == effective_user
                    || real_user == 0 => {}
            _ => {
                report_session_warning(
                    native_context,
                    "Session data file is not created by your uid",
                );
                return;
            }
        }
        // php-src's `flock(fd, LOCK_EX)`, tried again when a signal
        // interrupts the wait: the request holds the lock until the
        // session is closed (`session_write_close()`, or the request's
        // end), so requests with the same session run one at a time.
        while let Err(lock_error) = open_file.lock_file(FileLockKind::ExclusiveLock, false) {
            if lock_error.kind() != std::io::ErrorKind::Interrupted {
                break;
            }
        }
        self.open_file = Some(open_file);
    }

    /// `ps_files_write()`.
    fn write_session_file(
        &mut self,
        native_context: &mut dyn NativeContext,
        session_key: &[u8],
        session_data: &[u8],
    ) -> bool {
        self.open_session_file(native_context, session_key);
        let Some(open_file) = self.open_file.as_mut() else {
            return false;
        };
        if let Err(truncate_error) = open_file.truncate_file(0) {
            report_session_warning(
                native_context,
                &format!("ftruncate() failed: {}", describe_os_error(&truncate_error)),
            );
            return false;
        }
        let mut written_count = 0;
        let mut write_error = open_file.seek_position(std::io::SeekFrom::Start(0)).err();
        while write_error.is_none() && written_count < session_data.len() {
            match open_file.write_bytes(&session_data[written_count..]) {
                Ok(0) => break,
                Ok(byte_count) => written_count += byte_count,
                Err(io_error) if io_error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(io_error) => write_error = Some(io_error),
            }
        }
        if let Some(write_error) = write_error {
            report_session_warning(
                native_context,
                &format!("Write failed: {}", describe_os_error(&write_error)),
            );
            return false;
        }
        if written_count != session_data.len() {
            report_session_warning(native_context, "Write wrote less bytes than requested");
            return false;
        }
        true
    }
}

/// Runs an operation on the open handler's data, which is taken out of
/// the state meanwhile (the operation reports warnings); `None` when the
/// handler isn't open.
fn run_with_files_data<ResultType>(
    native_context: &mut dyn NativeContext,
    files_operation: impl FnOnce(&mut dyn NativeContext, &mut FilesData) -> ResultType,
) -> Option<ResultType> {
    let mut files_data = get_session_state(native_context).files_data.take()?;
    let operation_result = files_operation(native_context, &mut files_data);
    let session_state = get_session_state(native_context);
    // The operation may have reopened the handler (a warning handler that
    // started a session): the newest data wins.
    if session_state.files_data.is_none() {
        session_state.files_data = Some(files_data);
    }
    Some(operation_result)
}

/// `ps_files_cleanup_dir()`: deletes the `sess_` files older than
/// `max_lifetime` seconds.
fn clean_session_dir(
    native_context: &mut dyn NativeContext,
    dir_path: &[u8],
    max_lifetime: i64,
) -> i64 {
    let file_access = native_context.get_file_access();
    let name_items = match file_access.read_directory_names(make_path(dir_path)) {
        Ok(name_items) => name_items,
        Err(read_error) => {
            report_session_diagnostic(
                native_context,
                DiagnosticLevel::Notice,
                &format!(
                    "ps_files_cleanup_dir: opendir({}) failed: {}",
                    String::from_utf8_lossy(dir_path),
                    describe_os_error(&read_error)
                ),
            );
            return -1;
        }
    };
    if dir_path.len() >= MAX_PATH_LENGTH {
        report_session_diagnostic(
            native_context,
            DiagnosticLevel::Notice,
            &format!(
                "ps_files_cleanup_dir: dirname({}) is too long",
                String::from_utf8_lossy(dir_path)
            ),
        );
        return -1;
    }
    let now_seconds = read_now_seconds();
    let mut deleted_count = 0;
    for entry_name in name_items {
        if !entry_name.starts_with(FILE_NAME_PREFIX)
            || entry_name.len() + dir_path.len() + 2 >= MAX_PATH_LENGTH
        {
            continue;
        }
        let mut entry_path = dir_path.to_vec();
        entry_path.push(b'/');
        entry_path.extend_from_slice(&entry_name);
        let entry_path = make_path(&entry_path);
        if let Ok(file_metadata) = file_access.read_file_metadata(entry_path, true)
            && now_seconds - file_metadata.modify_time > max_lifetime
        {
            let _ = file_access.remove_file(entry_path);
            deleted_count += 1;
        }
    }
    deleted_count
}

fn make_path(path_bytes: &[u8]) -> &Path {
    Path::new(std::ffi::OsStr::from_bytes(path_bytes))
}

fn read_now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed_time| elapsed_time.as_secs() as i64)
}

/// The process's umask (read by setting it and putting it back).
fn read_umask() -> u32 {
    // SAFETY: umask() only swaps the process's mask; it is put back at once.
    unsafe {
        let old_mask = libc::umask(0o022);
        libc::umask(old_mask);
        old_mask as u32
    }
}

/// C's `strtol()` for a save path part: `None` when it overflows
/// (`ERANGE`).
fn parse_c_long(part_bytes: &[u8], number_base: u32) -> Option<i64> {
    let mut byte_index = 0;
    while part_bytes
        .get(byte_index)
        .is_some_and(|part_byte| part_byte.is_ascii_whitespace() || *part_byte == b'\x0b')
    {
        byte_index += 1;
    }
    let is_negative = part_bytes.get(byte_index) == Some(&b'-');
    if matches!(part_bytes.get(byte_index), Some(b'-' | b'+')) {
        byte_index += 1;
    }
    let mut long_value: i64 = 0;
    while let Some(digit_value) = part_bytes
        .get(byte_index)
        .and_then(|digit_byte| (*digit_byte as char).to_digit(number_base))
    {
        long_value = long_value
            .checked_mul(i64::from(number_base))?
            .checked_add(i64::from(digit_value))?;
        byte_index += 1;
    }
    Some(if is_negative { -long_value } else { long_value })
}

/// "No such file or directory (2)": `strerror()` and the error number,
/// as php-src's messages show an `errno`.
pub(crate) fn describe_os_error(io_error: &std::io::Error) -> String {
    let error_number = io_error.raw_os_error().unwrap_or(0);
    // SAFETY: strerror() returns a static NUL-terminated message.
    let error_text = unsafe {
        let message_pointer = libc::strerror(error_number);
        if message_pointer.is_null() {
            String::new()
        } else {
            std::ffi::CStr::from_ptr(message_pointer)
                .to_string_lossy()
                .into_owned()
        }
    };
    format!("{error_text} ({error_number})")
}
