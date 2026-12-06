//! A site's layers over the disk: merged folders, refused overlaps and
//! mismatched layers, read-only bundled files, writes that reach the disk,
//! and the units bundled PHP files run.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use nphp_bundle::layered_site::{LayeredFileAccess, LayeredSite, SiteLayer};
use nphp_bundle::loaded_bundle::{BundleStamp, LoadedBundle};
use nphp_bundle::{BundleBuilder, BundleSetting};
use nphp_compiler::bytecode::CompiledScript;
use nphp_ext_api::{AccessMode, FileAccess, FileKind, FileOpenOption, FileWriteMode};

fn create_work_dir(test_name: &str) -> PathBuf {
    let work_dir = std::env::temp_dir().join(format!(
        "nphp-layer-test-{test_name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&work_dir);
    std::fs::create_dir_all(&work_dir).expect("the work folder is created");
    work_dir
}

fn compile_test_script(source_text: &str) -> CompiledScript {
    let parse_result = nphp_syntax::parse_source(source_text.as_bytes());
    nphp_compiler::compile_script(&parse_result.source_file, source_text.as_bytes(), "/x.php")
        .expect("the test script compiles")
}

/// A bundle of the given files: `.php` ones compiled, others as data.
fn build_test_layer(
    bundle_name: &str,
    file_items: &[(&str, &str)],
    bundle_setting: BundleSetting,
) -> Arc<LoadedBundle> {
    let mut bundle_builder = BundleBuilder::new(bundle_setting);
    for (relative_path, file_text) in file_items {
        if relative_path.ends_with(".php") {
            bundle_builder
                .add_script_entry(
                    relative_path.as_bytes(),
                    file_text.as_bytes().to_vec(),
                    &compile_test_script(file_text),
                )
                .expect("the file is added");
        } else {
            bundle_builder
                .add_data_entry(relative_path.as_bytes(), file_text.as_bytes().to_vec())
                .expect("the file is added");
        }
    }
    Arc::new(
        LoadedBundle::load_bundle_bytes(
            Path::new(bundle_name),
            bundle_builder.write_bundle_bytes(),
            BundleStamp {
                modify_time: 1_700_000_000,
                ..BundleStamp::default()
            },
        )
        .expect("the bundle loads"),
    )
}

fn create_test_setting() -> BundleSetting {
    BundleSetting::create_current("8.5")
}

/// A WordPress-like site: a core layer and a site layer, both mounted at
/// `mount_path`.
fn create_two_layer_site(mount_path: &Path) -> Arc<LayeredSite> {
    let core_layer = build_test_layer(
        "core.nphpc",
        &[
            ("index.php", "<?php require __DIR__ . '/wp-load.php';"),
            ("wp-load.php", "<?php return 'load';"),
            ("wp-includes/version.php", "<?php $wp_version = '7.1.5';"),
            ("wp-includes/css/a.css", "a{}"),
            ("wp-content/themes/base/style.css", "/* Theme Name: Base */"),
        ],
        create_test_setting(),
    );
    let site_layer = build_test_layer(
        "site.nphpc",
        &[
            ("wp-config.php", "<?php const DB_NAME = 'one';"),
            ("wp-content/themes/own/style.css", "/* Theme Name: Own */"),
        ],
        create_test_setting(),
    );
    Arc::new(
        LayeredSite::create_site(vec![
            SiteLayer {
                loaded_bundle: core_layer,
                mount_path: mount_path.to_path_buf(),
            },
            SiteLayer {
                loaded_bundle: site_layer,
                mount_path: mount_path.to_path_buf(),
            },
        ])
        .expect("the layers fit together"),
    )
}

fn list_sorted_names(file_access: &dyn FileAccess, folder_path: &Path) -> Vec<String> {
    let mut name_items: Vec<String> = file_access
        .read_directory_names(folder_path)
        .expect("the folder is listed")
        .into_iter()
        .map(|name_bytes| String::from_utf8(name_bytes).expect("a UTF-8 name"))
        .collect();
    name_items.sort();
    name_items
}

#[test]
fn test_layers_and_disk_form_one_tree() {
    let work_dir = create_work_dir("tree");
    std::fs::create_dir_all(work_dir.join("wp-content/uploads")).expect("uploads");
    std::fs::write(work_dir.join("wp-content/uploads/photo.jpg"), b"jpg").expect("photo");
    let file_access = LayeredFileAccess::new(create_two_layer_site(&work_dir));

    assert_eq!(
        list_sorted_names(&file_access, &work_dir),
        vec![
            "index.php",
            "wp-config.php",
            "wp-content",
            "wp-includes",
            "wp-load.php"
        ]
    );
    assert_eq!(
        list_sorted_names(&file_access, &work_dir.join("wp-content")),
        vec!["themes", "uploads"]
    );
    assert_eq!(
        list_sorted_names(&file_access, &work_dir.join("wp-content/themes")),
        vec!["base", "own"]
    );
    assert_eq!(
        file_access
            .read_directory_listing(&work_dir.join("wp-includes"))
            .expect("listed")
            .len(),
        4
    );
    assert!(
        file_access
            .read_directory_names(&work_dir.join("wp-load.php"))
            .is_err()
    );

    assert!(file_access.is_regular_file(&work_dir.join("wp-config.php")));
    assert!(file_access.is_directory_path(&work_dir.join("wp-content/themes/own")));
    assert!(file_access.is_regular_file(&work_dir.join("wp-content/uploads/photo.jpg")));
    assert!(!file_access.is_path_present(&work_dir.join("wp-content/themes/missing")));
    assert_eq!(
        file_access
            .read_file_bytes(&work_dir.join("wp-content/themes/own/style.css"))
            .expect("read"),
        b"/* Theme Name: Own */"
    );
    assert_eq!(
        file_access
            .read_file_bytes(&work_dir.join("wp-includes/../wp-load.php"))
            .expect("read through ..")
            .len(),
        "<?php return 'load';".len()
    );
    assert_eq!(
        file_access
            .canonicalize_path(&work_dir.join("wp-includes/./css/../version.php"))
            .expect("realpath"),
        work_dir.join("wp-includes/version.php")
    );

    let file_metadata = file_access
        .read_file_metadata(&work_dir.join("wp-includes/version.php"), true)
        .expect("stat");
    assert_eq!(file_metadata.file_kind, FileKind::PlainFile);
    assert_eq!(file_metadata.file_size, 28);
    assert_eq!(file_metadata.modify_time, 1_700_000_000);
    assert_eq!(file_metadata.file_mode & 0o777, 0o444);
    let folder_metadata = file_access
        .read_file_metadata(&work_dir.join("wp-includes/css"), true)
        .expect("stat of a folder only in a layer");
    assert_eq!(folder_metadata.file_kind, FileKind::DirectoryNode);
    let _ = std::fs::remove_dir_all(&work_dir);
}

#[test]
fn test_bundled_files_are_read_only() {
    let work_dir = create_work_dir("read-only");
    let file_access = LayeredFileAccess::new(create_two_layer_site(&work_dir));
    let config_path = work_dir.join("wp-config.php");
    let read_only_code = Some(libc::EROFS);

    assert!(file_access.check_path_access(&config_path, AccessMode::ReadAccess));
    assert!(!file_access.check_path_access(&config_path, AccessMode::WriteAccess));
    let write_error = file_access
        .write_file_bytes(&config_path, b"x", FileWriteMode::ReplaceContent)
        .expect_err("a bundled file can't be written");
    assert_eq!(write_error.get_io_error().raw_os_error(), read_only_code);
    for io_result in [
        file_access.remove_file(&config_path),
        file_access.rename_path(&config_path, &work_dir.join("moved.php")),
        file_access.rename_path(&work_dir.join("nothing.php"), &config_path),
        file_access.set_permission_mode(&config_path, 0o777),
        file_access.set_file_time(&config_path, 1, 1),
        file_access.remove_directory(&work_dir.join("wp-includes")),
    ] {
        assert_eq!(
            io_result.expect_err("refused").raw_os_error(),
            read_only_code
        );
    }
    let write_option = FileOpenOption {
        can_write: true,
        can_create: true,
        ..FileOpenOption::default()
    };
    assert!(file_access.open_file(&config_path, &write_option).is_err());
    assert!(!config_path.exists(), "nothing reached the disk");

    // Reading through an open file works, with seeking.
    let read_option = FileOpenOption {
        can_read: true,
        ..FileOpenOption::default()
    };
    let mut open_file = file_access
        .open_file(&config_path, &read_option)
        .expect("opened for reading");
    open_file
        .seek_position(std::io::SeekFrom::Start(6))
        .expect("seek");
    let mut read_buffer = [0u8; 5];
    assert_eq!(open_file.read_bytes(&mut read_buffer).expect("read"), 5);
    assert_eq!(&read_buffer, b"const");
    assert!(open_file.write_bytes(b"x").is_err());
    let _ = std::fs::remove_dir_all(&work_dir);
}

#[test]
fn test_writes_elsewhere_reach_the_disk() {
    let work_dir = create_work_dir("writes");
    let file_access = LayeredFileAccess::new(create_two_layer_site(&work_dir));
    // wp-content is only in the layers: writing into it makes the folder
    // on the disk.
    let upload_path = work_dir.join("wp-content/uploads/2026/12/a.txt");
    file_access
        .create_directory(&work_dir.join("wp-content/uploads/2026/12"), 0o755, true)
        .expect("mkdir -p in a layer folder");
    file_access
        .write_file_bytes(&upload_path, b"uploaded", FileWriteMode::ReplaceContent)
        .expect("written to the disk");
    assert_eq!(std::fs::read(&upload_path).expect("on disk"), b"uploaded");
    file_access
        .write_file_bytes(
            &work_dir.join("wp-content/cache.txt"),
            b"cache",
            FileWriteMode::ReplaceContent,
        )
        .expect("a file in a folder that is only in a layer");
    assert!(work_dir.join("wp-content/cache.txt").is_file());
    assert_eq!(
        list_sorted_names(&file_access, &work_dir.join("wp-content")),
        vec!["cache.txt", "themes", "uploads"]
    );
    assert!(
        file_access
            .create_directory(&work_dir.join("wp-includes"), 0o755, false)
            .is_err(),
        "a layer folder exists"
    );
    file_access
        .remove_file(&upload_path)
        .expect("a disk file is removed");
    let _ = std::fs::remove_dir_all(&work_dir);
}

#[test]
fn test_bundled_php_files_have_units() {
    let work_dir = create_work_dir("units");
    let file_access = LayeredFileAccess::new(create_two_layer_site(&work_dir));
    let unit_item = file_access
        .find_precompiled_unit(&work_dir.join("wp-includes/version.php"))
        .expect("a bundled PHP file has a unit");
    let compiled_script = unit_item
        .downcast::<CompiledScript>()
        .expect("the unit is a CompiledScript");
    assert_eq!(
        *compiled_script,
        compile_test_script("<?php $wp_version = '7.1.5';")
    );
    // Loaded once, then shared.
    let second_unit = file_access
        .find_precompiled_unit(&work_dir.join("wp-includes/version.php"))
        .expect("again")
        .downcast::<CompiledScript>()
        .expect("a CompiledScript");
    assert!(Arc::ptr_eq(&compiled_script, &second_unit));
    assert!(
        file_access
            .find_precompiled_unit(&work_dir.join("wp-includes/css/a.css"))
            .is_none()
    );
    assert!(
        file_access
            .find_precompiled_unit(&work_dir.join("not-bundled.php"))
            .is_none()
    );
    let _ = std::fs::remove_dir_all(&work_dir);
}

#[test]
fn test_same_path_in_two_layers_is_refused() {
    let mount_path = PathBuf::from("/srv/site");
    let first_layer = build_test_layer(
        "first.nphpc",
        &[("wp-config.php", "<?php"), ("lib/a.php", "<?php")],
        create_test_setting(),
    );
    let second_layer = build_test_layer(
        "second.nphpc",
        &[("lib/b.php", "<?php"), ("wp-config.php", "<?php // other")],
        create_test_setting(),
    );
    let site_error = LayeredSite::create_site(vec![
        SiteLayer {
            loaded_bundle: first_layer.clone(),
            mount_path: mount_path.clone(),
        },
        SiteLayer {
            loaded_bundle: second_layer,
            mount_path: mount_path.clone(),
        },
    ])
    .expect_err("the same file in two layers");
    assert_eq!(
        site_error.error_message,
        "/srv/site/wp-config.php is in two layers: first.nphpc and second.nphpc"
    );

    // A file in one layer where another has a folder.
    let folder_layer = build_test_layer(
        "folder.nphpc",
        &[("wp-config.php/inner.php", "<?php")],
        create_test_setting(),
    );
    let site_error = LayeredSite::create_site(vec![
        SiteLayer {
            loaded_bundle: first_layer.clone(),
            mount_path: mount_path.clone(),
        },
        SiteLayer {
            loaded_bundle: folder_layer,
            mount_path: mount_path.clone(),
        },
    ])
    .expect_err("a file and a folder at one path");
    assert!(
        site_error
            .error_message
            .starts_with("/srv/site/wp-config.php is in two layers"),
        "{site_error}"
    );

    // The same bundle mounted at two different folders is fine.
    LayeredSite::create_site(vec![
        SiteLayer {
            loaded_bundle: first_layer.clone(),
            mount_path: mount_path.clone(),
        },
        SiteLayer {
            loaded_bundle: first_layer,
            mount_path: mount_path.join("blog"),
        },
    ])
    .expect("two mounts of one bundle");
}

#[test]
fn test_mismatched_layers_are_refused() {
    let mut old_setting = create_test_setting();
    old_setting.nphp_version = "0.0.1".to_string();
    let site_error = LayeredSite::create_site(vec![
        SiteLayer {
            loaded_bundle: build_test_layer(
                "core.nphpc",
                &[("a.php", "<?php")],
                create_test_setting(),
            ),
            mount_path: PathBuf::from("/srv/site"),
        },
        SiteLayer {
            loaded_bundle: build_test_layer("old.nphpc", &[("b.php", "<?php")], old_setting),
            mount_path: PathBuf::from("/srv/site"),
        },
    ])
    .expect_err("layers from two nphp versions");
    assert!(
        site_error
            .error_message
            .starts_with("the layer old.nphpc was compiled with nphp 0.0.1"),
        "{site_error}"
    );

    let relative_error = LayeredSite::create_site(vec![SiteLayer {
        loaded_bundle: build_test_layer("a.nphpc", &[("a.php", "<?php")], create_test_setting()),
        mount_path: PathBuf::from("relative/folder"),
    }])
    .expect_err("a relative mount folder");
    assert!(
        relative_error
            .error_message
            .contains("not an absolute path"),
        "{relative_error}"
    );
}

#[test]
fn test_mount_folder_appears_in_its_parent() {
    let work_dir = create_work_dir("mount");
    let site = LayeredSite::create_site(vec![SiteLayer {
        loaded_bundle: build_test_layer(
            "blog.nphpc",
            &[("index.php", "<?php")],
            create_test_setting(),
        ),
        mount_path: work_dir.join("blog"),
    }])
    .expect("the site");
    let file_access = LayeredFileAccess::new(Arc::new(site));
    assert_eq!(list_sorted_names(&file_access, &work_dir), vec!["blog"]);
    assert!(file_access.is_directory_path(&work_dir.join("blog")));
    assert!(file_access.is_regular_file(&work_dir.join("blog/index.php")));
    let _ = std::fs::remove_dir_all(&work_dir);
}
