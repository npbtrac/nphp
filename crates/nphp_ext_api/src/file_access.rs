//! The file-access interface: every read or write of the file tree, by
//! `include` and `require` and by the file functions (`file_exists()`,
//! `stat()`, `file_get_contents()`, `scandir()`, `glob()`, `unlink()`,
//! ...), goes through a [`FileAccess`], never through `std::fs`.
//!
//! The engine owns one per request and gives it to the extensions through
//! [`crate::NativeContext::get_file_access`]. [`DiskFileAccess`] is the
//! operating system's file tree; `nphp_bundle`'s `LayeredFileAccess`
//! serves a site's files from its compiled bundles over the disk (#20),
//! without any file function changing.
//!
//! Errors are `std::io::Error`s. An implementation that isn't the disk
//! makes them with [`std::io::Error::from_raw_os_error`] and the `errno`
//! the disk would give, so the functions print the same warnings ("No
//! such file or directory", "Is a directory", ...).
//!
//! An open file (`fopen()` of a path) is an [`OpenFile`], from
//! [`FileAccess::open_file`]; `opendir()` reads
//! [`FileAccess::read_directory_listing`].

use std::ffi::CString;
use std::io::{self, Read, Seek, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Reads and writes a file tree. Methods take `&self`, so one object can
/// be shared by the engine and the extensions; an implementation that
/// keeps state uses interior mutability.
pub trait FileAccess {
    /// A whole file's contents.
    fn read_file_bytes(&self, file_path: &Path) -> io::Result<Vec<u8>>;

    /// Writes a whole file, creating it when it doesn't exist (with mode
    /// 0666 less the umask, as `open(2)` does). Appending nothing creates
    /// the file and leaves an existing one as it is (`touch()`).
    fn write_file_bytes(
        &self,
        file_path: &Path,
        file_bytes: &[u8],
        write_mode: FileWriteMode,
    ) -> Result<(), FileWriteError>;

    /// `stat(2)` when `follow_link`, else `lstat(2)`.
    fn read_file_metadata(&self, file_path: &Path, follow_link: bool) -> io::Result<FileMetadata>;

    /// `access(2)`: whether the current user may read, write or run the
    /// file.
    fn check_path_access(&self, file_path: &Path, access_mode: AccessMode) -> bool;

    /// The names in a directory, without `.` and `..`, in the order the
    /// tree keeps them.
    fn read_directory_names(&self, directory_path: &Path) -> io::Result<Vec<Vec<u8>>>;

    /// `realpath(3)`: the absolute path with no `.`, `..` or symbolic
    /// links; an error when the file doesn't exist.
    fn canonicalize_path(&self, file_path: &Path) -> io::Result<PathBuf>;

    /// `mkdir(2)` (with every missing parent when `is_recursive`).
    fn create_directory(
        &self,
        directory_path: &Path,
        permission_mode: u32,
        is_recursive: bool,
    ) -> io::Result<()>;

    /// `rmdir(2)`.
    fn remove_directory(&self, directory_path: &Path) -> io::Result<()>;

    /// `unlink(2)`.
    fn remove_file(&self, file_path: &Path) -> io::Result<()>;

    /// `rename(2)`.
    fn rename_path(&self, from_path: &Path, to_path: &Path) -> io::Result<()>;

    /// `utimes(2)`, in seconds since 1970.
    fn set_file_time(
        &self,
        file_path: &Path,
        access_seconds: i64,
        modify_seconds: i64,
    ) -> io::Result<()>;

    /// `chmod(2)` with the permission bits (`0o7777`).
    fn set_permission_mode(&self, file_path: &Path, permission_mode: u32) -> io::Result<()>;

    /// `chown(2)`, or `lchown(2)` when not `follow_link`; `None` leaves
    /// the user or group as it is.
    fn change_file_owner(
        &self,
        file_path: &Path,
        user_id: Option<u32>,
        group_id: Option<u32>,
        follow_link: bool,
    ) -> io::Result<()>;

    /// `symlink(2)`: a link at `link_path` that points to `target_path`.
    fn create_symbolic_link(&self, target_path: &Path, link_path: &Path) -> io::Result<()>;

    /// `link(2)`.
    fn create_hard_link(&self, target_path: &Path, link_path: &Path) -> io::Result<()>;

    /// `readlink(2)`.
    fn read_link_target(&self, link_path: &Path) -> io::Result<PathBuf>;

    /// Creates a new empty file named `prefix` plus six unique characters
    /// in the directory, as `mkstemp(3)` does, and returns its path.
    fn create_temp_file(&self, directory_path: &Path, name_prefix: &[u8]) -> io::Result<PathBuf>;

    /// `statvfs(3)`: the space on the file system that holds the path.
    fn read_disk_space(&self, directory_path: &Path) -> io::Result<DiskSpace>;

    /// `open(2)`: the file, open for `fopen()`. A new file gets mode 0666
    /// less the umask.
    fn open_file(
        &self,
        file_path: &Path,
        open_option: &FileOpenOption,
    ) -> io::Result<Box<dyn OpenFile>>;

    /// Every name in a directory, `.` and `..` included, in the order
    /// `readdir(3)` gives them (`opendir()` and `readdir()`).
    fn read_directory_listing(&self, directory_path: &Path) -> io::Result<Vec<Vec<u8>>> {
        let mut name_items = vec![b".".to_vec(), b"..".to_vec()];
        name_items.extend(self.read_directory_names(directory_path)?);
        Ok(name_items)
    }

    /// The compiled unit of a PHP file that was compiled ahead of time
    /// (a site's bundles, #20), or `None` when the file is compiled from
    /// its source as usual. The unit is an `nphp_compiler` `CompiledScript`
    /// behind `Any`, since this crate doesn't know the compiler; the
    /// engine downcasts it.
    fn find_precompiled_unit(
        &self,
        _file_path: &Path,
    ) -> Option<std::sync::Arc<dyn std::any::Any + Send + Sync>> {
        None
    }

    /// Whether the path exists (a symbolic link counts when its target
    /// does).
    fn is_path_present(&self, file_path: &Path) -> bool {
        self.read_file_metadata(file_path, true).is_ok()
    }

    /// Whether the path is a regular file, following symbolic links.
    fn is_regular_file(&self, file_path: &Path) -> bool {
        self.read_file_metadata(file_path, true)
            .is_ok_and(|file_metadata| file_metadata.file_kind == FileKind::PlainFile)
    }

    /// Whether the path is a directory, following symbolic links.
    fn is_directory_path(&self, file_path: &Path) -> bool {
        self.read_file_metadata(file_path, true)
            .is_ok_and(|file_metadata| file_metadata.file_kind == FileKind::DirectoryNode)
    }
}

/// A file opened by [`FileAccess::open_file`]: php-src's plain-files
/// stream reads and writes it through these calls. The position is the
/// file's own (`lseek(2)`), shared by reads and writes.
pub trait OpenFile {
    /// `read(2)`: up to `read_buffer.len()` bytes from the position; 0 at
    /// the end.
    fn read_bytes(&mut self, read_buffer: &mut [u8]) -> io::Result<usize>;

    /// `write(2)` at the position, or at the end when the file was opened
    /// for appending.
    fn write_bytes(&mut self, written_bytes: &[u8]) -> io::Result<usize>;

    /// `lseek(2)`: moves the position and returns it.
    fn seek_position(&mut self, seek_from: io::SeekFrom) -> io::Result<u64>;

    /// `ftruncate(2)`.
    fn truncate_file(&mut self, file_size: u64) -> io::Result<()>;

    /// `fstat(2)`.
    fn read_open_metadata(&self) -> io::Result<FileMetadata>;

    /// `flock(2)`. With `is_nonblocking`, a lock someone else holds gives
    /// `EWOULDBLOCK`.
    fn lock_file(&mut self, lock_kind: FileLockKind, is_nonblocking: bool) -> io::Result<()>;

    /// `fsync(2)`, or `fdatasync(2)` when `is_data_only`.
    fn sync_file(&mut self, is_data_only: bool) -> io::Result<()>;

    /// Whether the file is a terminal (`isatty(3)`).
    fn is_terminal_file(&self) -> bool {
        false
    }

    /// The system's descriptor of the file, for what hands it to another
    /// program (`proc_open()`), waits on it (`stream_select()`) or works
    /// on descriptors (zlib's `gzdopen()`); `None` when the file isn't
    /// one of the system's.
    fn get_raw_descriptor(&self) -> Option<i32> {
        None
    }
}

/// What `fopen()`'s mode asks of [`FileAccess::open_file`] (php-src's
/// `php_stream_parse_fopen_modes()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileOpenOption {
    pub can_read: bool,
    pub can_write: bool,
    /// `O_APPEND`: every write goes to the end.
    pub is_append: bool,
    /// `O_CREAT`.
    pub can_create: bool,
    /// `O_TRUNC`.
    pub is_truncate: bool,
    /// `O_EXCL`: fail when the file exists.
    pub is_exclusive: bool,
}

/// The lock [`OpenFile::lock_file`] takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileLockKind {
    SharedLock,
    ExclusiveLock,
    ReleaseLock,
}

/// How [`FileAccess::write_file_bytes`] treats an existing file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileWriteMode {
    /// Replace the contents (`O_TRUNC`).
    ReplaceContent,
    /// Add to the end (`O_APPEND`).
    AppendContent,
}

/// Why [`FileAccess::write_file_bytes`] failed: PHP words the two cases
/// differently.
#[derive(Debug)]
pub enum FileWriteError {
    /// The file couldn't be opened or created ("Failed to open stream").
    OpenFailure(io::Error),
    /// It was opened, but the bytes couldn't all be written (a full disk).
    WriteFailure(io::Error),
}

impl FileWriteError {
    pub fn get_io_error(&self) -> &io::Error {
        match self {
            FileWriteError::OpenFailure(io_error) | FileWriteError::WriteFailure(io_error) => {
                io_error
            }
        }
    }
}

/// What `access(2)` checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessMode {
    ReadAccess,
    WriteAccess,
    ExecuteAccess,
}

/// The type of a file, as `filetype()` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    PlainFile,
    DirectoryNode,
    SymbolicLink,
    NamedPipe,
    CharDevice,
    BlockDevice,
    UnixSocket,
    UnknownKind,
}

/// What `stat(2)` tells about a file: the fields of PHP's `stat()` array.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMetadata {
    pub file_kind: FileKind,
    /// `st_mode`: the type bits and the permission bits.
    pub file_mode: u32,
    pub file_size: u64,
    pub device_id: u64,
    pub inode_number: u64,
    pub link_count: u64,
    pub user_id: u32,
    pub group_id: u32,
    /// `st_rdev`: the device a device file stands for.
    pub special_device_id: u64,
    pub access_time: i64,
    pub modify_time: i64,
    pub change_time: i64,
    pub block_size: u64,
    pub block_count: u64,
}

/// The space on a file system, in bytes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiskSpace {
    /// What an unprivileged user may still use (`f_bavail`).
    pub free_bytes: f64,
    pub total_bytes: f64,
}

/// The operating system's file tree, through `std::fs` and libc.
#[derive(Debug, Default, Clone, Copy)]
pub struct DiskFileAccess;

impl FileAccess for DiskFileAccess {
    fn read_file_bytes(&self, file_path: &Path) -> io::Result<Vec<u8>> {
        std::fs::read(file_path)
    }

    fn write_file_bytes(
        &self,
        file_path: &Path,
        file_bytes: &[u8],
        write_mode: FileWriteMode,
    ) -> Result<(), FileWriteError> {
        let is_append = write_mode == FileWriteMode::AppendContent;
        let mut open_file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .append(is_append)
            .truncate(!is_append)
            .open(file_path)
            .map_err(FileWriteError::OpenFailure)?;
        use std::io::Write;
        open_file
            .write_all(file_bytes)
            .map_err(FileWriteError::WriteFailure)
    }

    fn read_file_metadata(&self, file_path: &Path, follow_link: bool) -> io::Result<FileMetadata> {
        let disk_metadata = if follow_link {
            std::fs::metadata(file_path)
        } else {
            std::fs::symlink_metadata(file_path)
        }?;
        Ok(convert_disk_metadata(&disk_metadata))
    }

    fn check_path_access(&self, file_path: &Path, access_mode: AccessMode) -> bool {
        let Ok(c_path) = CString::new(file_path.as_os_str().as_bytes()) else {
            return false;
        };
        let access_flag = match access_mode {
            AccessMode::ReadAccess => libc::R_OK,
            AccessMode::WriteAccess => libc::W_OK,
            AccessMode::ExecuteAccess => libc::X_OK,
        };
        // SAFETY: c_path is a valid NUL-terminated string.
        unsafe { libc::access(c_path.as_ptr(), access_flag) == 0 }
    }

    fn read_directory_names(&self, directory_path: &Path) -> io::Result<Vec<Vec<u8>>> {
        Ok(std::fs::read_dir(directory_path)?
            .filter_map(Result::ok)
            .map(|dir_entry| dir_entry.file_name().as_bytes().to_vec())
            .collect())
    }

    fn canonicalize_path(&self, file_path: &Path) -> io::Result<PathBuf> {
        std::fs::canonicalize(file_path)
    }

    fn create_directory(
        &self,
        directory_path: &Path,
        permission_mode: u32,
        is_recursive: bool,
    ) -> io::Result<()> {
        std::fs::DirBuilder::new()
            .recursive(is_recursive)
            .mode(permission_mode)
            .create(directory_path)
    }

    fn remove_directory(&self, directory_path: &Path) -> io::Result<()> {
        std::fs::remove_dir(directory_path)
    }

    fn remove_file(&self, file_path: &Path) -> io::Result<()> {
        std::fs::remove_file(file_path)
    }

    fn rename_path(&self, from_path: &Path, to_path: &Path) -> io::Result<()> {
        std::fs::rename(from_path, to_path)
    }

    fn set_file_time(
        &self,
        file_path: &Path,
        access_seconds: i64,
        modify_seconds: i64,
    ) -> io::Result<()> {
        let c_path = CString::new(file_path.as_os_str().as_bytes())
            .map_err(|_| io::Error::from_raw_os_error(libc::EINVAL))?;
        let time_items = [
            libc::timeval {
                tv_sec: access_seconds as libc::time_t,
                tv_usec: 0,
            },
            libc::timeval {
                tv_sec: modify_seconds as libc::time_t,
                tv_usec: 0,
            },
        ];
        // SAFETY: c_path is NUL-terminated and time_items has two entries.
        if unsafe { libc::utimes(c_path.as_ptr(), time_items.as_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn set_permission_mode(&self, file_path: &Path, permission_mode: u32) -> io::Result<()> {
        std::fs::set_permissions(
            file_path,
            std::fs::Permissions::from_mode(permission_mode & 0o7777),
        )
    }

    fn change_file_owner(
        &self,
        file_path: &Path,
        user_id: Option<u32>,
        group_id: Option<u32>,
        follow_link: bool,
    ) -> io::Result<()> {
        let c_path = CString::new(file_path.as_os_str().as_bytes())
            .map_err(|_| io::Error::from_raw_os_error(libc::EINVAL))?;
        let user_id = user_id.unwrap_or(u32::MAX);
        let group_id = group_id.unwrap_or(u32::MAX);
        // SAFETY: c_path is NUL-terminated.
        let change_result = unsafe {
            if follow_link {
                libc::chown(c_path.as_ptr(), user_id, group_id)
            } else {
                libc::lchown(c_path.as_ptr(), user_id, group_id)
            }
        };
        if change_result != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn create_symbolic_link(&self, target_path: &Path, link_path: &Path) -> io::Result<()> {
        std::os::unix::fs::symlink(target_path, link_path)
    }

    fn create_hard_link(&self, target_path: &Path, link_path: &Path) -> io::Result<()> {
        std::fs::hard_link(target_path, link_path)
    }

    fn read_link_target(&self, link_path: &Path) -> io::Result<PathBuf> {
        std::fs::read_link(link_path)
    }

    fn create_temp_file(&self, directory_path: &Path, name_prefix: &[u8]) -> io::Result<PathBuf> {
        let mut template_bytes = directory_path.as_os_str().as_bytes().to_vec();
        template_bytes.push(b'/');
        template_bytes.extend_from_slice(name_prefix);
        template_bytes.extend_from_slice(b"XXXXXX");
        if template_bytes.contains(&0) {
            return Err(io::Error::from_raw_os_error(libc::EINVAL));
        }
        template_bytes.push(0);
        // SAFETY: template_bytes is a NUL-terminated, writable buffer.
        let file_descriptor = unsafe { libc::mkstemp(template_bytes.as_mut_ptr().cast()) };
        if file_descriptor < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the descriptor came from mkstemp.
        unsafe { libc::close(file_descriptor) };
        template_bytes.pop();
        Ok(PathBuf::from(std::ffi::OsStr::from_bytes(&template_bytes)))
    }

    fn read_disk_space(&self, directory_path: &Path) -> io::Result<DiskSpace> {
        let c_path = CString::new(directory_path.as_os_str().as_bytes())
            .map_err(|_| io::Error::from_raw_os_error(libc::EINVAL))?;
        // SAFETY: statvfs fills the zeroed struct for a NUL-terminated path.
        let mut file_system: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: as above.
        if unsafe { libc::statvfs(c_path.as_ptr(), &mut file_system) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let fragment_size = file_system.f_frsize as f64;
        Ok(DiskSpace {
            free_bytes: file_system.f_bavail as f64 * fragment_size,
            total_bytes: file_system.f_blocks as f64 * fragment_size,
        })
    }

    fn open_file(
        &self,
        file_path: &Path,
        open_option: &FileOpenOption,
    ) -> io::Result<Box<dyn OpenFile>> {
        use std::os::unix::fs::OpenOptionsExt;
        let mut open_options = std::fs::OpenOptions::new();
        open_options
            .read(open_option.can_read)
            .write(open_option.can_write && !open_option.is_append)
            .append(open_option.is_append)
            .truncate(open_option.is_truncate)
            .mode(0o666);
        if open_option.is_exclusive {
            open_options.create_new(true);
        } else {
            open_options.create(open_option.can_create);
        }
        // `O_TRUNC` without write access is allowed by open(2): std
        // refuses it, so ask for the flag directly.
        if open_option.is_truncate && !open_option.can_write {
            open_options.truncate(false).custom_flags(libc::O_TRUNC);
        }
        Ok(Box::new(DiskOpenFile {
            disk_file: open_options.open(file_path)?,
        }))
    }

    fn read_directory_listing(&self, directory_path: &Path) -> io::Result<Vec<Vec<u8>>> {
        let c_path = CString::new(directory_path.as_os_str().as_bytes())
            .map_err(|_| io::Error::from_raw_os_error(libc::EINVAL))?;
        // SAFETY: c_path is NUL-terminated.
        let directory_stream = unsafe { libc::opendir(c_path.as_ptr()) };
        if directory_stream.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut name_items = Vec::new();
        loop {
            // SAFETY: directory_stream is open until closedir below.
            let entry_pointer = unsafe { libc::readdir(directory_stream) };
            if entry_pointer.is_null() {
                break;
            }
            // SAFETY: readdir returned a valid entry with a NUL-terminated
            // name.
            let entry_name = unsafe { std::ffi::CStr::from_ptr((*entry_pointer).d_name.as_ptr()) };
            name_items.push(entry_name.to_bytes().to_vec());
        }
        // SAFETY: directory_stream came from opendir.
        unsafe { libc::closedir(directory_stream) };
        Ok(name_items)
    }
}

/// `stat(2)`'s fields from what `std::fs` read.
fn convert_disk_metadata(disk_metadata: &std::fs::Metadata) -> FileMetadata {
    let file_type = disk_metadata.file_type();
    let file_kind = if file_type.is_symlink() {
        FileKind::SymbolicLink
    } else if file_type.is_dir() {
        FileKind::DirectoryNode
    } else if file_type.is_file() {
        FileKind::PlainFile
    } else if file_type.is_fifo() {
        FileKind::NamedPipe
    } else if file_type.is_char_device() {
        FileKind::CharDevice
    } else if file_type.is_block_device() {
        FileKind::BlockDevice
    } else if file_type.is_socket() {
        FileKind::UnixSocket
    } else {
        FileKind::UnknownKind
    };
    FileMetadata {
        file_kind,
        file_mode: disk_metadata.mode(),
        file_size: disk_metadata.size(),
        device_id: disk_metadata.dev(),
        inode_number: disk_metadata.ino(),
        link_count: disk_metadata.nlink(),
        user_id: disk_metadata.uid(),
        group_id: disk_metadata.gid(),
        special_device_id: disk_metadata.rdev(),
        access_time: disk_metadata.atime(),
        modify_time: disk_metadata.mtime(),
        change_time: disk_metadata.ctime(),
        block_size: disk_metadata.blksize(),
        block_count: disk_metadata.blocks(),
    }
}

/// A file of the disk, opened by [`DiskFileAccess::open_file`].
struct DiskOpenFile {
    disk_file: std::fs::File,
}

impl OpenFile for DiskOpenFile {
    fn read_bytes(&mut self, read_buffer: &mut [u8]) -> io::Result<usize> {
        self.disk_file.read(read_buffer)
    }

    fn write_bytes(&mut self, written_bytes: &[u8]) -> io::Result<usize> {
        self.disk_file.write(written_bytes)
    }

    fn seek_position(&mut self, seek_from: io::SeekFrom) -> io::Result<u64> {
        self.disk_file.seek(seek_from)
    }

    fn truncate_file(&mut self, file_size: u64) -> io::Result<()> {
        self.disk_file.set_len(file_size)
    }

    fn read_open_metadata(&self) -> io::Result<FileMetadata> {
        Ok(convert_disk_metadata(&self.disk_file.metadata()?))
    }

    fn lock_file(&mut self, lock_kind: FileLockKind, is_nonblocking: bool) -> io::Result<()> {
        let mut lock_operation = match lock_kind {
            FileLockKind::SharedLock => libc::LOCK_SH,
            FileLockKind::ExclusiveLock => libc::LOCK_EX,
            FileLockKind::ReleaseLock => libc::LOCK_UN,
        };
        if is_nonblocking {
            lock_operation |= libc::LOCK_NB;
        }
        // SAFETY: the descriptor belongs to the open file.
        if unsafe { libc::flock(self.disk_file.as_raw_fd(), lock_operation) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn sync_file(&mut self, is_data_only: bool) -> io::Result<()> {
        if is_data_only {
            self.disk_file.sync_data()
        } else {
            self.disk_file.sync_all()
        }
    }

    fn is_terminal_file(&self) -> bool {
        // SAFETY: the descriptor belongs to the open file.
        unsafe { libc::isatty(self.disk_file.as_raw_fd()) == 1 }
    }

    fn get_raw_descriptor(&self) -> Option<i32> {
        Some(self.disk_file.as_raw_fd())
    }
}
