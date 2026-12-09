//! A bundle file read into memory, checked once, and shared by every
//! request (and thread) that runs from it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use nphp_compiler::bytecode::CompiledScript;

use crate::bundle_format::{BundleError, BundleSetting, BundleView, open_bundle};

/// A checked bundle and what the file it came from says about itself
/// (its time, device and inode, which the bundled files report).
#[derive(Debug)]
pub struct LoadedBundle {
    bundle_path: PathBuf,
    bundle_bytes: Vec<u8>,
    bundle_setting: BundleSetting,
    table_layout: (usize, usize),
    file_stamp: BundleStamp,
    /// Each entry's unit, loaded the first time it runs.
    unit_cell_items: Vec<OnceLock<Option<Arc<CompiledScript>>>>,
}

/// The `stat()` of the bundle file, which its files and folders report.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BundleStamp {
    pub device_id: u64,
    pub inode_number: u64,
    pub user_id: u32,
    pub group_id: u32,
    pub access_time: i64,
    pub modify_time: i64,
    pub change_time: i64,
}

impl BundleStamp {
    /// The stamp of the file at `file_path`, or all zeros when it can't
    /// be read.
    pub fn read_file_stamp(file_path: &Path) -> BundleStamp {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(file_path)
            .map(|file_metadata| BundleStamp {
                device_id: file_metadata.dev(),
                inode_number: file_metadata.ino(),
                user_id: file_metadata.uid(),
                group_id: file_metadata.gid(),
                access_time: file_metadata.atime(),
                modify_time: file_metadata.mtime(),
                change_time: file_metadata.ctime(),
            })
            .unwrap_or_default()
    }
}

impl LoadedBundle {
    /// Reads and checks the bundle file at `bundle_path`.
    pub fn read_bundle_file(bundle_path: &Path) -> Result<LoadedBundle, BundleError> {
        let shown_path = bundle_path.display();
        let bundle_bytes = std::fs::read(bundle_path).map_err(|read_error| {
            BundleError::create_error(format!("cannot read {shown_path}: {read_error}"))
        })?;
        let file_stamp = BundleStamp::read_file_stamp(bundle_path);
        Self::load_bundle_bytes(bundle_path, bundle_bytes, file_stamp).map_err(|bundle_error| {
            BundleError::create_error(format!("{shown_path}: {bundle_error}"))
        })
    }

    /// Checks a bundle's bytes; `bundle_path` names it in messages.
    pub fn load_bundle_bytes(
        bundle_path: &Path,
        bundle_bytes: Vec<u8>,
        file_stamp: BundleStamp,
    ) -> Result<LoadedBundle, BundleError> {
        let (bundle_setting, table_layout) = {
            let bundle_view = open_bundle(&bundle_bytes)?;
            (
                bundle_view.get_setting().clone(),
                bundle_view.get_table_layout(),
            )
        };
        let unit_cell_items = (0..table_layout.1).map(|_| OnceLock::new()).collect();
        Ok(LoadedBundle {
            bundle_path: bundle_path.to_path_buf(),
            bundle_bytes,
            bundle_setting,
            table_layout,
            file_stamp,
            unit_cell_items,
        })
    }

    pub fn get_bundle_path(&self) -> &Path {
        &self.bundle_path
    }

    pub fn get_setting(&self) -> &BundleSetting {
        &self.bundle_setting
    }

    pub fn get_file_stamp(&self) -> BundleStamp {
        self.file_stamp
    }

    /// A view of the bundle, to read its entries.
    pub fn get_view(&self) -> BundleView<'_> {
        BundleView::create_checked_view(
            &self.bundle_bytes,
            self.bundle_setting.clone(),
            self.table_layout,
        )
    }

    /// The compiled unit of the entry at `entry_index`, loaded once and
    /// then shared; `None` for a file that isn't PHP or a unit that
    /// doesn't load.
    pub fn find_entry_unit(&self, entry_index: usize) -> Option<Arc<CompiledScript>> {
        self.unit_cell_items
            .get(entry_index)?
            .get_or_init(|| {
                let bundle_entry = self.get_view().read_entry(entry_index)?;
                bundle_entry
                    .load_compiled_script(&self.bundle_setting.create_unit_setting())
                    .ok()
                    .map(Arc::new)
            })
            .clone()
    }
}
