//! A site's file tree: its layers, in order, then the disk.
//!
//! Each layer is a bundle mounted at a folder (`/srv/site`, or a folder
//! inside it). [`LayeredFileAccess`] is the [`FileAccess`] a request runs
//! with: a path inside a layer's mount folder that the bundle holds is
//! answered from the bundle, as a read-only file at that path; every
//! other path goes to the disk (uploads, caches, logs, sessions). The
//! folders of every layer and of the disk appear as one tree, so
//! `scandir()`, `glob()` and `opendir()` list them together.
//!
//! A bundled PHP file runs its compiled unit
//! ([`FileAccess::find_precompiled_unit`]); its `__FILE__` and `__DIR__`
//! are where it is mounted on this server, since a unit holds no paths.
//!
//! Bundled files are read-only: writing, removing, renaming or changing
//! one fails with "Read-only file system" (`EROFS`).

use std::collections::HashMap;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use nphp_ext_api::{
    AccessMode, DiskFileAccess, DiskSpace, FileAccess, FileKind, FileLockKind, FileMetadata,
    FileOpenOption, FileWriteError, FileWriteMode, OpenFile,
};

use crate::bundle_format::{BundleError, EntryKind};
use crate::loaded_bundle::LoadedBundle;

/// A bundle mounted at a folder.
#[derive(Debug, Clone)]
pub struct SiteLayer {
    pub loaded_bundle: Arc<LoadedBundle>,
    /// The absolute folder where the bundle's top folder appears.
    pub mount_path: PathBuf,
}

/// The layers of one site, checked to fit together. Shared by every
/// request of the site, on any thread.
#[derive(Debug)]
pub struct LayeredSite {
    layer_items: Vec<SiteLayer>,
}

impl LayeredSite {
    /// The site of `layer_items`, in order. Every layer must come from
    /// the same nphp, bytecode format and compile settings, and no path
    /// may be a file in two layers (or a file in one and a folder in
    /// another); folders are merged.
    pub fn create_site(layer_items: Vec<SiteLayer>) -> Result<LayeredSite, BundleError> {
        let mut checked_items = Vec::with_capacity(layer_items.len());
        for mut site_layer in layer_items {
            if !site_layer.mount_path.is_absolute() {
                return Err(BundleError::create_error(format!(
                    "the layer {} is mounted at {}, which is not an absolute path",
                    site_layer.loaded_bundle.get_bundle_path().display(),
                    site_layer.mount_path.display()
                )));
            }
            site_layer.mount_path = normalize_absolute_path(&site_layer.mount_path);
            checked_items.push(site_layer);
        }
        if let Some(first_layer) = checked_items.first() {
            let first_setting = first_layer.loaded_bundle.get_setting();
            for site_layer in &checked_items[1..] {
                if let Some(difference_text) =
                    first_setting.describe_difference(site_layer.loaded_bundle.get_setting())
                {
                    return Err(BundleError::create_error(format!(
                        "the layer {} was compiled with {difference_text} (as the layer {} was); compile it again",
                        site_layer.loaded_bundle.get_bundle_path().display(),
                        first_layer.loaded_bundle.get_bundle_path().display()
                    )));
                }
            }
        }
        check_layer_paths(&checked_items)?;
        Ok(LayeredSite {
            layer_items: checked_items,
        })
    }

    pub fn get_layer_items(&self) -> &[SiteLayer] {
        &self.layer_items
    }

    /// Checks the site's PHP settings (in order, the last of a name wins)
    /// against every layer: a setting that changes how a file compiles
    /// (`short_open_tag`) must have the value the layer was compiled
    /// with, or the layer's code would mean something else than the
    /// setting says.
    pub fn check_compile_setting(
        &self,
        configured_items: &[(String, String)],
    ) -> Result<(), BundleError> {
        for site_layer in &self.layer_items {
            let bundle_setting = site_layer.loaded_bundle.get_setting();
            for (setting_name, compiled_value) in &bundle_setting.compile_setting_items {
                let Some((_, configured_value)) = configured_items
                    .iter()
                    .rev()
                    .find(|(configured_name, _)| configured_name.trim() == setting_name)
                else {
                    continue;
                };
                let is_configured_on = read_ini_flag(configured_value);
                if is_configured_on != read_ini_flag(compiled_value) {
                    let describe_flag = |is_on: bool| if is_on { "on" } else { "off" };
                    return Err(BundleError::create_error(format!(
                        "the setting {setting_name} is {} here, but the layer {} was compiled \
                         with it {}; set {setting_name}={compiled_value} for this site",
                        describe_flag(is_configured_on),
                        site_layer.loaded_bundle.get_bundle_path().display(),
                        describe_flag(!is_configured_on),
                    )));
                }
            }
        }
        Ok(())
    }

    /// The layer and entry index of the bundled file at `full_path` (an
    /// absolute path with no `.` or `..`).
    pub fn find_layer_file(&self, full_path: &Path) -> Option<(usize, usize)> {
        self.layer_items
            .iter()
            .enumerate()
            .find_map(|(layer_index, site_layer)| {
                let relative_path = full_path.strip_prefix(&site_layer.mount_path).ok()?;
                let relative_bytes = relative_path.as_os_str().as_bytes();
                if relative_bytes.is_empty() {
                    return None;
                }
                let entry_index = site_layer
                    .loaded_bundle
                    .get_view()
                    .find_entry_index(relative_bytes)?;
                Some((layer_index, entry_index))
            })
    }

    /// Whether `full_path` is a folder of some layer (a mount folder
    /// included).
    pub fn is_layer_folder(&self, full_path: &Path) -> bool {
        self.layer_items.iter().any(|site_layer| {
            full_path
                .strip_prefix(&site_layer.mount_path)
                .is_ok_and(|relative_path| {
                    site_layer
                        .loaded_bundle
                        .get_view()
                        .is_folder_path(relative_path.as_os_str().as_bytes())
                })
        })
    }

    /// The names the layers have directly in the folder `full_path`:
    /// their files and folders, and a mount folder inside it.
    pub fn list_layer_names(&self, full_path: &Path) -> Vec<Vec<u8>> {
        let mut name_items = Vec::new();
        for site_layer in &self.layer_items {
            if let Ok(relative_path) = full_path.strip_prefix(&site_layer.mount_path) {
                name_items.extend(
                    site_layer
                        .loaded_bundle
                        .get_view()
                        .list_folder_names(relative_path.as_os_str().as_bytes()),
                );
            } else if let Ok(mount_rest) = site_layer.mount_path.strip_prefix(full_path)
                && let Some(Component::Normal(child_name)) = mount_rest.components().next()
            {
                name_items.push(child_name.as_bytes().to_vec());
            }
        }
        name_items.sort();
        name_items.dedup();
        name_items
    }
}

/// The [`FileAccess`] of a request of a layered site.
#[derive(Debug, Clone)]
pub struct LayeredFileAccess {
    layered_site: Arc<LayeredSite>,
    disk_access: DiskFileAccess,
}

impl LayeredFileAccess {
    pub fn new(layered_site: Arc<LayeredSite>) -> Self {
        Self {
            layered_site,
            disk_access: DiskFileAccess,
        }
    }

    pub fn get_site(&self) -> &Arc<LayeredSite> {
        &self.layered_site
    }
}

impl FileAccess for LayeredFileAccess {
    fn read_file_bytes(&self, file_path: &Path) -> io::Result<Vec<u8>> {
        match self.find_site_node(file_path) {
            SiteNode::LayerFile(layer_index, entry_index) => {
                Ok(self.read_layer_bytes(layer_index, entry_index).to_vec())
            }
            SiteNode::LayerFolder(full_path) if !full_path.is_dir() => {
                Err(io::Error::from_raw_os_error(libc::EISDIR))
            }
            _ => self.disk_access.read_file_bytes(file_path),
        }
    }

    fn write_file_bytes(
        &self,
        file_path: &Path,
        file_bytes: &[u8],
        write_mode: FileWriteMode,
    ) -> Result<(), FileWriteError> {
        match self.find_site_node(file_path) {
            SiteNode::LayerFile(..) => Err(FileWriteError::OpenFailure(create_read_only_error())),
            SiteNode::LayerFolder(full_path) if !full_path.is_dir() => Err(
                FileWriteError::OpenFailure(io::Error::from_raw_os_error(libc::EISDIR)),
            ),
            site_node => {
                self.create_disk_parent(&site_node.into_full_path(file_path))
                    .map_err(FileWriteError::OpenFailure)?;
                self.disk_access
                    .write_file_bytes(file_path, file_bytes, write_mode)
            }
        }
    }

    fn read_file_metadata(&self, file_path: &Path, follow_link: bool) -> io::Result<FileMetadata> {
        match self.find_site_node(file_path) {
            SiteNode::LayerFile(layer_index, entry_index) => {
                Ok(self.create_file_metadata(layer_index, entry_index))
            }
            SiteNode::LayerFolder(full_path) => self
                .disk_access
                .read_file_metadata(&full_path, follow_link)
                .or_else(|_| Ok(self.create_folder_metadata(&full_path))),
            SiteNode::DiskPath(_) => self.disk_access.read_file_metadata(file_path, follow_link),
        }
    }

    fn check_path_access(&self, file_path: &Path, access_mode: AccessMode) -> bool {
        match self.find_site_node(file_path) {
            SiteNode::LayerFile(..) => access_mode == AccessMode::ReadAccess,
            SiteNode::LayerFolder(full_path) if !full_path.is_dir() => {
                access_mode != AccessMode::WriteAccess
            }
            _ => self.disk_access.check_path_access(file_path, access_mode),
        }
    }

    fn read_directory_names(&self, directory_path: &Path) -> io::Result<Vec<Vec<u8>>> {
        match self.find_site_node(directory_path) {
            SiteNode::LayerFile(..) => Err(io::Error::from_raw_os_error(libc::ENOTDIR)),
            SiteNode::LayerFolder(full_path) => {
                let mut name_items = self
                    .disk_access
                    .read_directory_names(&full_path)
                    .unwrap_or_default();
                for layer_name in self.layered_site.list_layer_names(&full_path) {
                    if !name_items.contains(&layer_name) {
                        name_items.push(layer_name);
                    }
                }
                Ok(name_items)
            }
            SiteNode::DiskPath(full_path) => {
                let mut name_items = self.disk_access.read_directory_names(directory_path)?;
                // A folder that holds a mount folder lists it.
                for layer_name in self.layered_site.list_layer_names(&full_path) {
                    if !name_items.contains(&layer_name) {
                        name_items.push(layer_name);
                    }
                }
                Ok(name_items)
            }
        }
    }

    fn canonicalize_path(&self, file_path: &Path) -> io::Result<PathBuf> {
        match self.find_site_node(file_path) {
            SiteNode::LayerFile(..) => Ok(normalize_site_path(file_path)),
            SiteNode::LayerFolder(full_path) => Ok(full_path),
            SiteNode::DiskPath(_) => self.disk_access.canonicalize_path(file_path),
        }
    }

    fn create_directory(
        &self,
        directory_path: &Path,
        permission_mode: u32,
        is_recursive: bool,
    ) -> io::Result<()> {
        match self.find_site_node(directory_path) {
            // A layer's folder exists already, as PHP's mkdir() finds it.
            SiteNode::LayerFile(..) | SiteNode::LayerFolder(_) => {
                Err(io::Error::from_raw_os_error(libc::EEXIST))
            }
            site_node => {
                let full_path = site_node.into_full_path(directory_path);
                self.create_disk_parent(&full_path)?;
                self.disk_access
                    .create_directory(directory_path, permission_mode, is_recursive)
            }
        }
    }

    fn remove_directory(&self, directory_path: &Path) -> io::Result<()> {
        match self.find_site_node(directory_path) {
            SiteNode::LayerFile(..) => Err(io::Error::from_raw_os_error(libc::ENOTDIR)),
            SiteNode::LayerFolder(_) => Err(create_read_only_error()),
            SiteNode::DiskPath(_) => self.disk_access.remove_directory(directory_path),
        }
    }

    fn remove_file(&self, file_path: &Path) -> io::Result<()> {
        match self.find_site_node(file_path) {
            SiteNode::LayerFile(..) => Err(create_read_only_error()),
            SiteNode::LayerFolder(_) => Err(io::Error::from_raw_os_error(libc::EISDIR)),
            SiteNode::DiskPath(_) => self.disk_access.remove_file(file_path),
        }
    }

    fn rename_path(&self, from_path: &Path, to_path: &Path) -> io::Result<()> {
        for checked_path in [from_path, to_path] {
            if !matches!(self.find_site_node(checked_path), SiteNode::DiskPath(_)) {
                return Err(create_read_only_error());
            }
        }
        self.create_disk_parent(&normalize_site_path(to_path))?;
        self.disk_access.rename_path(from_path, to_path)
    }

    fn set_file_time(
        &self,
        file_path: &Path,
        access_seconds: i64,
        modify_seconds: i64,
    ) -> io::Result<()> {
        self.check_disk_path(file_path)?;
        self.disk_access
            .set_file_time(file_path, access_seconds, modify_seconds)
    }

    fn set_permission_mode(&self, file_path: &Path, permission_mode: u32) -> io::Result<()> {
        self.check_disk_path(file_path)?;
        self.disk_access
            .set_permission_mode(file_path, permission_mode)
    }

    fn change_file_owner(
        &self,
        file_path: &Path,
        user_id: Option<u32>,
        group_id: Option<u32>,
        follow_link: bool,
    ) -> io::Result<()> {
        self.check_disk_path(file_path)?;
        self.disk_access
            .change_file_owner(file_path, user_id, group_id, follow_link)
    }

    fn create_symbolic_link(&self, target_path: &Path, link_path: &Path) -> io::Result<()> {
        self.check_disk_path(link_path)?;
        self.disk_access
            .create_symbolic_link(target_path, link_path)
    }

    fn create_hard_link(&self, target_path: &Path, link_path: &Path) -> io::Result<()> {
        self.check_disk_path(target_path)?;
        self.check_disk_path(link_path)?;
        self.disk_access.create_hard_link(target_path, link_path)
    }

    fn read_link_target(&self, link_path: &Path) -> io::Result<PathBuf> {
        match self.find_site_node(link_path) {
            SiteNode::DiskPath(_) => self.disk_access.read_link_target(link_path),
            _ => Err(io::Error::from_raw_os_error(libc::EINVAL)),
        }
    }

    fn create_temp_file(&self, directory_path: &Path, name_prefix: &[u8]) -> io::Result<PathBuf> {
        if let SiteNode::LayerFolder(full_path) = self.find_site_node(directory_path)
            && !full_path.is_dir()
        {
            self.create_disk_parent(&full_path.join("x"))?;
        }
        self.disk_access
            .create_temp_file(directory_path, name_prefix)
    }

    fn read_disk_space(&self, directory_path: &Path) -> io::Result<DiskSpace> {
        let SiteNode::LayerFolder(mut full_path) = self.find_site_node(directory_path) else {
            return self.disk_access.read_disk_space(directory_path);
        };
        // A folder only in a layer: the space of the disk it would be on.
        while !full_path.exists() && full_path.pop() {}
        self.disk_access.read_disk_space(&full_path)
    }

    fn open_file(
        &self,
        file_path: &Path,
        open_option: &FileOpenOption,
    ) -> io::Result<Box<dyn OpenFile>> {
        match self.find_site_node(file_path) {
            SiteNode::LayerFile(layer_index, entry_index) => {
                if open_option.can_create && open_option.is_exclusive {
                    return Err(io::Error::from_raw_os_error(libc::EEXIST));
                }
                if open_option.can_write || open_option.is_truncate || open_option.is_append {
                    return Err(create_read_only_error());
                }
                Ok(Box::new(BundledOpenFile::open_bundled_file(
                    self.read_layer_bytes(layer_index, entry_index),
                    self.create_file_metadata(layer_index, entry_index),
                )))
            }
            SiteNode::LayerFolder(full_path) if !full_path.is_dir() => {
                Err(io::Error::from_raw_os_error(libc::EISDIR))
            }
            site_node => {
                if open_option.can_create {
                    self.create_disk_parent(&site_node.into_full_path(file_path))?;
                }
                self.disk_access.open_file(file_path, open_option)
            }
        }
    }

    fn find_precompiled_unit(
        &self,
        file_path: &Path,
    ) -> Option<Arc<dyn std::any::Any + Send + Sync>> {
        let SiteNode::LayerFile(layer_index, entry_index) = self.find_site_node(file_path) else {
            return None;
        };
        let loaded_bundle = &self.layered_site.layer_items[layer_index].loaded_bundle;
        let bundle_entry = loaded_bundle.get_view().read_entry(entry_index)?;
        if bundle_entry.entry_kind != EntryKind::ScriptFile {
            return None;
        }
        let compiled_script = loaded_bundle.find_entry_unit(entry_index)?;
        Some(compiled_script)
    }
}

impl LayeredFileAccess {
    fn find_site_node(&self, file_path: &Path) -> SiteNode {
        let full_path = normalize_site_path(file_path);
        if let Some((layer_index, entry_index)) = self.layered_site.find_layer_file(&full_path) {
            return SiteNode::LayerFile(layer_index, entry_index);
        }
        if self.layered_site.is_layer_folder(&full_path) {
            return SiteNode::LayerFolder(full_path);
        }
        SiteNode::DiskPath(full_path)
    }

    fn read_layer_bytes(&self, layer_index: usize, entry_index: usize) -> &[u8] {
        self.layered_site.layer_items[layer_index]
            .loaded_bundle
            .get_view()
            .read_entry(entry_index)
            .map(|bundle_entry| bundle_entry.source_bytes)
            .unwrap_or_default()
    }

    /// What `stat()` says of a bundled file: a read-only plain file with
    /// the bundle file's times, device and owner.
    fn create_file_metadata(&self, layer_index: usize, entry_index: usize) -> FileMetadata {
        let site_layer = &self.layered_site.layer_items[layer_index];
        let file_stamp = site_layer.loaded_bundle.get_file_stamp();
        let file_size = self.read_layer_bytes(layer_index, entry_index).len() as u64;
        let relative_path = site_layer
            .loaded_bundle
            .get_view()
            .read_entry(entry_index)
            .map(|bundle_entry| bundle_entry.relative_path)
            .unwrap_or_default();
        FileMetadata {
            file_kind: FileKind::PlainFile,
            file_mode: 0o100444,
            file_size,
            device_id: file_stamp.device_id,
            inode_number: create_path_inode(&site_layer.mount_path, relative_path),
            link_count: 1,
            user_id: file_stamp.user_id,
            group_id: file_stamp.group_id,
            special_device_id: 0,
            access_time: file_stamp.access_time,
            modify_time: file_stamp.modify_time,
            change_time: file_stamp.change_time,
            block_size: 4096,
            block_count: file_size.div_ceil(512),
        }
    }

    /// What `stat()` says of a folder that is only in a layer.
    fn create_folder_metadata(&self, full_path: &Path) -> FileMetadata {
        let file_stamp = self
            .layered_site
            .layer_items
            .iter()
            .find(|site_layer| full_path.starts_with(&site_layer.mount_path))
            .map(|site_layer| site_layer.loaded_bundle.get_file_stamp())
            .unwrap_or_default();
        FileMetadata {
            file_kind: FileKind::DirectoryNode,
            file_mode: 0o040555,
            file_size: 4096,
            device_id: file_stamp.device_id,
            inode_number: create_path_inode(full_path, b""),
            link_count: 2,
            user_id: file_stamp.user_id,
            group_id: file_stamp.group_id,
            special_device_id: 0,
            access_time: file_stamp.access_time,
            modify_time: file_stamp.modify_time,
            change_time: file_stamp.change_time,
            block_size: 4096,
            block_count: 8,
        }
    }

    /// An error unless the path is the disk's (not a bundled file or a
    /// layer's folder).
    fn check_disk_path(&self, file_path: &Path) -> io::Result<()> {
        match self.find_site_node(file_path) {
            SiteNode::DiskPath(_) => Ok(()),
            SiteNode::LayerFolder(full_path) if full_path.is_dir() => Ok(()),
            _ => Err(create_read_only_error()),
        }
    }

    /// Makes the parent folders of `full_path` on the disk when they are
    /// only in a layer, so a file can be written there.
    fn create_disk_parent(&self, full_path: &Path) -> io::Result<()> {
        let Some(parent_path) = full_path.parent() else {
            return Ok(());
        };
        if parent_path.is_dir() || !self.layered_site.is_layer_folder(parent_path) {
            return Ok(());
        }
        std::fs::create_dir_all(parent_path)
    }
}

/// Where a path is in the site's tree.
enum SiteNode {
    /// A bundled file: its layer and entry.
    LayerFile(usize, usize),
    /// A folder of a layer (it may be on the disk too), by its full path.
    LayerFolder(PathBuf),
    /// Anything else, by its full path: the disk's.
    DiskPath(PathBuf),
}

impl SiteNode {
    fn into_full_path(self, file_path: &Path) -> PathBuf {
        match self {
            SiteNode::LayerFile(..) => normalize_site_path(file_path),
            SiteNode::LayerFolder(full_path) | SiteNode::DiskPath(full_path) => full_path,
        }
    }
}

/// A bundled file opened for reading. Its bytes are copied into a file
/// in memory (`memfd_create(2)`), so it has a descriptor of the system's
/// as a file on the disk has (`stream_select()`, `proc_open()`); where
/// that fails, it is read from a copy without one.
struct BundledOpenFile {
    file_content: BundledContent,
    file_metadata: FileMetadata,
}

enum BundledContent {
    MemoryFile(std::fs::File),
    PlainBytes(io::Cursor<Vec<u8>>),
}

impl BundledOpenFile {
    fn open_bundled_file(file_bytes: &[u8], file_metadata: FileMetadata) -> BundledOpenFile {
        let file_content = match create_memory_file(file_bytes) {
            Ok(memory_file) => BundledContent::MemoryFile(memory_file),
            Err(_) => BundledContent::PlainBytes(io::Cursor::new(file_bytes.to_vec())),
        };
        BundledOpenFile {
            file_content,
            file_metadata,
        }
    }
}

impl OpenFile for BundledOpenFile {
    fn read_bytes(&mut self, read_buffer: &mut [u8]) -> io::Result<usize> {
        use std::io::Read;
        match &mut self.file_content {
            BundledContent::MemoryFile(memory_file) => memory_file.read(read_buffer),
            BundledContent::PlainBytes(byte_cursor) => byte_cursor.read(read_buffer),
        }
    }

    fn write_bytes(&mut self, _written_bytes: &[u8]) -> io::Result<usize> {
        Err(io::Error::from_raw_os_error(libc::EBADF))
    }

    fn seek_position(&mut self, seek_from: io::SeekFrom) -> io::Result<u64> {
        use std::io::Seek;
        match &mut self.file_content {
            BundledContent::MemoryFile(memory_file) => memory_file.seek(seek_from),
            BundledContent::PlainBytes(byte_cursor) => byte_cursor.seek(seek_from),
        }
    }

    fn truncate_file(&mut self, _file_size: u64) -> io::Result<()> {
        Err(io::Error::from_raw_os_error(libc::EINVAL))
    }

    fn read_open_metadata(&self) -> io::Result<FileMetadata> {
        Ok(self.file_metadata.clone())
    }

    fn lock_file(&mut self, _lock_kind: FileLockKind, _is_nonblocking: bool) -> io::Result<()> {
        Ok(())
    }

    fn sync_file(&mut self, _is_data_only: bool) -> io::Result<()> {
        Ok(())
    }

    fn get_raw_descriptor(&self) -> Option<i32> {
        use std::os::fd::AsRawFd;
        match &self.file_content {
            BundledContent::MemoryFile(memory_file) => Some(memory_file.as_raw_fd()),
            BundledContent::PlainBytes(_) => None,
        }
    }
}

/// A file in memory holding `file_bytes`, positioned at its start.
fn create_memory_file(file_bytes: &[u8]) -> io::Result<std::fs::File> {
    use std::io::{Seek, Write};
    use std::os::fd::FromRawFd;
    // SAFETY: the name is a valid NUL-terminated string.
    let raw_descriptor =
        unsafe { libc::memfd_create(c"nphp-bundled-file".as_ptr(), libc::MFD_CLOEXEC) };
    if raw_descriptor < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the descriptor was just created and nothing else owns it.
    let mut memory_file = unsafe { std::fs::File::from_raw_fd(raw_descriptor) };
    memory_file.write_all(file_bytes)?;
    memory_file.seek(io::SeekFrom::Start(0))?;
    Ok(memory_file)
}

/// `path` made absolute (from the current folder) with `.` and `..`
/// resolved by name, as the site's tree is looked up.
pub fn normalize_site_path(file_path: &Path) -> PathBuf {
    if file_path.is_absolute() {
        return normalize_absolute_path(file_path);
    }
    let current_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    normalize_absolute_path(&current_dir.join(file_path))
}

fn normalize_absolute_path(file_path: &Path) -> PathBuf {
    let mut full_path = PathBuf::from("/");
    for path_component in file_path.components() {
        match path_component {
            Component::Normal(path_part) => full_path.push(path_part),
            Component::ParentDir => {
                full_path.pop();
            }
            Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
        }
    }
    full_path
}

/// A boolean setting's value as PHP reads it (`zend_ini_parse_bool()`):
/// `true`, `yes` and `on` in any case, or a number that isn't 0.
fn read_ini_flag(setting_value: &str) -> bool {
    let trimmed_value = setting_value.trim();
    if ["true", "yes", "on"]
        .iter()
        .any(|flag_word| trimmed_value.eq_ignore_ascii_case(flag_word))
    {
        return true;
    }
    let digit_count = trimmed_value
        .strip_prefix(['-', '+'])
        .unwrap_or(trimmed_value)
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    let number_text =
        &trimmed_value[..digit_count + usize::from(trimmed_value.starts_with(['-', '+']))];
    number_text
        .bytes()
        .any(|number_byte| (b'1'..=b'9').contains(&number_byte))
}

fn create_read_only_error() -> io::Error {
    io::Error::from_raw_os_error(libc::EROFS)
}

/// A made-up inode number for a bundled file or folder, the same for the
/// same path every time (FNV-1a of the path).
fn create_path_inode(mount_path: &Path, relative_path: &[u8]) -> u64 {
    let mut hash_value: u64 = 0xcbf2_9ce4_8422_2325;
    for path_byte in mount_path
        .as_os_str()
        .as_bytes()
        .iter()
        .chain(b"/")
        .chain(relative_path)
    {
        hash_value ^= u64::from(*path_byte);
        hash_value = hash_value.wrapping_mul(0x0100_0000_01b3);
    }
    hash_value | (1 << 63)
}

/// An error when a path is a file in two layers, or a file in one and a
/// folder in another.
fn check_layer_paths(layer_items: &[SiteLayer]) -> Result<(), BundleError> {
    let mut file_owner_map: HashMap<PathBuf, usize> = HashMap::new();
    let mut folder_owner_map: HashMap<PathBuf, usize> = HashMap::new();
    for (layer_index, site_layer) in layer_items.iter().enumerate() {
        for bundle_entry in site_layer.loaded_bundle.get_view().list_entries() {
            let full_path = site_layer
                .mount_path
                .join(std::ffi::OsStr::from_bytes(bundle_entry.relative_path));
            let other_layer = file_owner_map
                .get(&full_path)
                .or_else(|| folder_owner_map.get(&full_path));
            if let Some(other_index) = other_layer
                && *other_index != layer_index
            {
                return Err(create_overlap_error(
                    layer_items,
                    *other_index,
                    layer_index,
                    &full_path,
                ));
            }
            let mut folder_path = full_path.clone();
            while folder_path.pop() && folder_path.starts_with(&site_layer.mount_path) {
                if let Some(other_index) = file_owner_map.get(&folder_path) {
                    return Err(create_overlap_error(
                        layer_items,
                        *other_index,
                        layer_index,
                        &folder_path,
                    ));
                }
                if folder_owner_map
                    .insert(folder_path.clone(), layer_index)
                    .is_some()
                {
                    // Its parents are in the map already.
                    break;
                }
            }
            file_owner_map.insert(full_path, layer_index);
        }
    }
    Ok(())
}

fn create_overlap_error(
    layer_items: &[SiteLayer],
    first_index: usize,
    second_index: usize,
    full_path: &Path,
) -> BundleError {
    BundleError::create_error(format!(
        "{} is in two layers: {} and {}",
        full_path.display(),
        layer_items[first_index]
            .loaded_bundle
            .get_bundle_path()
            .display(),
        layer_items[second_index]
            .loaded_bundle
            .get_bundle_path()
            .display()
    ))
}
