//! The file-access interface: PHP scripts that use the file functions and
//! `include` run once against a file tree kept in memory and once against
//! the same tree in a real temporary directory, and must print the same.
//!
//! The memory tree lives at the same absolute path as the directory, so
//! paths in the output (and in warnings) are the same too. The scripts use
//! absolute paths: the current directory stays the process's own.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use nphp_ext_api::{
    AccessMode, DiskFileAccess, DiskSpace, FileAccess, FileKind, FileLockKind, FileMetadata,
    FileOpenOption, FileWriteError, FileWriteMode, OpenFile,
};
use nphp_vm::{VmSetting, run_script_with_file_access};

#[path = "../src/extension_list.rs"]
mod extension_list;

/// The tree every script starts from: path under the root, contents.
const TREE_FILE_ITEMS: &[(&str, &str)] = &[
    ("data/hello.txt", "hello\nworld\n"),
    ("data/lines.txt", "one\n\ntwo\r\nthree"),
    ("data/empty.txt", ""),
    (
        "lib/helper.php",
        "<?php function helper_text() { return 'helper'; } return 42;",
    ),
    (
        "lib/config.php",
        "<?php return ['name' => 'demo', 'dir' => basename(__DIR__)];",
    ),
    (
        "lib/nested/deep.php",
        "<?php return __FILE__ === realpath(__FILE__) ? 'deep ok' : 'deep bad';",
    ),
    ("file_script.php", FILE_SCRIPT_SOURCE),
    ("include_script.php", INCLUDE_SCRIPT_SOURCE),
    ("spl_script.php", SPL_SCRIPT_SOURCE),
    ("stream_script.php", STREAM_SCRIPT_SOURCE),
];

const FILE_SCRIPT_SOURCE: &str = r#"<?php
function show($label, $value) { echo $label, ': ', var_export($value, true), "\n"; }
$root = __DIR__;
show('tests', [file_exists("$root/data/hello.txt"), file_exists("$root/data/nope.txt"), file_exists(""), is_file("$root/data"), is_dir("$root/data"), is_dir("$root/data/hello.txt"), is_link("$root/data/hello.txt")]);
show('read', [file_get_contents("$root/data/hello.txt"), file_get_contents("$root/data/hello.txt", false, null, 6), file_get_contents("$root/data/hello.txt", false, null, -6, 3), file("$root/data/lines.txt"), file("$root/data/lines.txt", FILE_IGNORE_NEW_LINES | FILE_SKIP_EMPTY_LINES), filesize("$root/data/hello.txt"), filetype("$root/data"), filetype("$root/data/empty.txt")]);
show('missing', [file_get_contents("$root/data/nope.txt"), file("$root/nope"), filesize("$root/nope"), filetype("$root/nope")]);
show('dir read', file_get_contents("$root/data"));
show('readfile', readfile("$root/data/hello.txt"));
show('write', [file_put_contents("$root/out.txt", "abc"), file_put_contents("$root/out.txt", ["d", "e"], FILE_APPEND), file_get_contents("$root/out.txt"), file_put_contents("$root/missing/out.txt", "x"), file_put_contents("$root/data", "x")]);
show('dirs', [mkdir("$root/made"), mkdir("$root/made"), mkdir("$root/a/b/c", 0777, true), mkdir("$root/a/b/c", 0777, true), is_dir("$root/a/b/c"), mkdir("$root/x/y"), rmdir("$root/a"), rmdir("$root/a/b/c"), rmdir("$root/nope"), rmdir("$root/out.txt")]);
show('scandir', [scandir($root), scandir("$root/data", SCANDIR_SORT_DESCENDING), scandir("$root/nope")]);
show('glob', [array_map('basename', glob("$root/data/*.txt")), array_map('basename', glob("$root/*", GLOB_ONLYDIR)), array_map('basename', glob("$root/{data,lib}/*.php", GLOB_BRACE)), array_map('basename', glob("$root/*/*")), array_map('basename', glob("$root/l*", GLOB_MARK)), glob("$root/zz*"), glob("$root/zz*", GLOB_NOCHECK) === ["$root/zz*"]]);
show('ops', [copy("$root/data/hello.txt", "$root/copy.txt"), file_get_contents("$root/copy.txt"), rename("$root/copy.txt", "$root/made/moved.txt"), file_exists("$root/copy.txt"), file_get_contents("$root/made/moved.txt"), unlink("$root/made/moved.txt"), unlink("$root/made/moved.txt"), copy("$root/data", "$root/x"), copy("$root/nope", "$root/x"), rename("$root/nope", "$root/x"), unlink("$root/data")]);
show('rename dir', [rename("$root/a", "$root/renamed"), is_dir("$root/renamed/b"), file_exists("$root/a")]);
show('time', [touch("$root/data/hello.txt", 1700000000), filemtime("$root/data/hello.txt"), file_get_contents("$root/data/hello.txt"), touch("$root/touched.txt", 1600000000, 1600000001), filemtime("$root/touched.txt"), fileatime("$root/touched.txt"), filesize("$root/touched.txt"), touch("$root/missing/t.txt"), filemtime("$root/nope")]);
show('perms', [chmod("$root/out.txt", 0755), decoct(fileperms("$root/out.txt")), is_executable("$root/out.txt"), chmod("$root/out.txt", 0644), decoct(fileperms("$root/out.txt")), is_executable("$root/out.txt"), is_readable("$root/out.txt"), is_writable("$root/out.txt"), is_readable("$root/nope"), chmod("$root/nope", 0644)]);
show('stat', [stat("$root/out.txt")['size'], stat("$root/out.txt")[7], count(stat("$root/out.txt")), decoct(stat("$root/data")['mode'] & 0170000), lstat("$root/nope")]);
show('paths', [realpath("$root/data/../lib/./helper.php") === "$root/lib/helper.php", realpath("$root/nope"), realpath("$root/data/") === "$root/data"]);
$temp_path = tempnam("$root/made", "pre");
show('tempnam', [str_starts_with(basename($temp_path), "pre"), strlen(basename($temp_path)), dirname($temp_path) === "$root/made", file_get_contents($temp_path), unlink($temp_path)]);
show('links', [symlink("$root/data/hello.txt", "$root/link.txt"), is_link("$root/link.txt"), is_file("$root/link.txt"), readlink("$root/link.txt") === "$root/data/hello.txt", file_get_contents("$root/link.txt"), filetype("$root/link.txt"), realpath("$root/link.txt") === "$root/data/hello.txt", unlink("$root/link.txt"), file_exists("$root/data/hello.txt"), readlink("$root/data/hello.txt")]);
show('hash', [md5_file("$root/data/lines.txt"), sha1_file("$root/data/lines.txt"), hash_file('crc32b', "$root/data/lines.txt"), md5_file("$root/nope")]);
show('error_log', [error_log("logged\n", 3, "$root/made/log.txt"), error_log("again\n", 3, "$root/made/log.txt"), file_get_contents("$root/made/log.txt")]);
"#;

const INCLUDE_SCRIPT_SOURCE: &str = r#"<?php
var_dump(include __DIR__ . '/lib/helper.php');
echo helper_text(), "\n";
var_dump(include_once __DIR__ . '/lib/helper.php');
var_dump(require 'lib/config.php');
var_dump(require_once __DIR__ . '/lib/nested/../nested/deep.php');
var_dump(require_once __DIR__ . '/lib/nested/deep.php');
var_dump(@include __DIR__ . '/lib/missing.php');
var_dump(include 'missing_relative.php');
var_dump(include __DIR__ . '/data');
file_put_contents(__DIR__ . '/generated.php', '<?php return "generated " . basename(__FILE__);');
var_dump(include __DIR__ . '/generated.php');
echo "done\n";
"#;

/// Streams on files: `fopen()` and the `f*()` functions, `tmpfile()` is
/// left out (it uses the system's temporary directory), and directory
/// handles (sorted: the order is the tree's).
const STREAM_SCRIPT_SOURCE: &str = r#"<?php
function show($label, $value) { echo $label, ': ', var_export($value, true), "\n"; }
$root = __DIR__;
$h = fopen("$root/data/hello.txt", 'r');
show('read', [fgets($h), ftell($h), feof($h), fread($h, 3), fgetc($h), fread($h, 100), feof($h), fgets($h), ftell($h), fstat($h)['size'], rewind($h), fread($h, 5), fseek($h, -3, SEEK_END), stream_get_contents($h), fwrite($h, 'x')]);
fclose($h);
$w = fopen("$root/stream-out.txt", 'w+');
show('write', [fwrite($w, "one\ntwo\n"), ftell($w), fseek($w, 4), fgets($w), fwrite($w, 'TWO'), rewind($w), stream_get_contents($w), ftruncate($w, 3), fstat($w)['size'], flock($w, LOCK_EX), flock($w, LOCK_UN), fflush($w)]);
fclose($w);
$a = fopen("$root/stream-out.txt", 'a+');
show('append', [ftell($a), fwrite($a, '!'), ftell($a), rewind($a), fread($a, 10)]);
fclose($a);
show('modes', [@fopen("$root/stream-out.txt", 'x'), @fopen("$root/nope.txt", 'r'), @fopen("$root/missing/x.txt", 'w'), is_resource($c = fopen("$root/created.txt", 'c+')), fwrite($c, 'c'), file_get_contents("$root/created.txt")]);
fopen("$root/nope.txt", 'r');
$d = opendir("$root/data");
$names = [];
while (($name = readdir($d)) !== false) { $names[] = $name; }
rewinddir($d);
$again = readdir($d) !== false;
closedir($d);
sort($names);
show('readdir', [$names, $again]);
$dir = dir("$root/lib");
$names = [];
while (($name = $dir->read()) !== false) { $names[] = $name; }
$dir->close();
sort($names);
show('dir', [$names, basename($dir->path)]);
show('urls', [file_get_contents("file://$root/data/hello.txt"), file_put_contents("file://$root/url.txt", 'via url'), file("file://$root/url.txt"), copy("file://$root/url.txt", "$root/url-copy.txt"), file_get_contents("$root/url-copy.txt")]);
"#;

/// SPL's file classes: the directory order is the tree's, so listings
/// are sorted.
const SPL_SCRIPT_SOURCE: &str = r#"<?php
function show($label, $value) { echo $label, ': ', var_export($value, true), "\n"; }
function relative($path) { return str_replace(__DIR__, '<root>', $path); }
$root = __DIR__;
$info = new SplFileInfo("$root/data/hello.txt");
show('info', [relative($info->getPath()), $info->getFilename(), $info->getExtension(), $info->getBasename('.txt'), $info->getSize(), $info->getType(), $info->isFile(), $info->isDir(), $info->isLink(), $info->isReadable(), $info->getRealPath() === "$root/data/hello.txt", relative($info->getPathInfo()->getPathname()), get_class($info->getFileInfo())]);
$dir = new SplFileInfo("$root/lib/nested/");
show('dir info', [$dir->getFilename(), $dir->getType(), $dir->isDir(), relative($dir->getPath())]);
try { (new SplFileInfo("$root/nope"))->getSize(); } catch (RuntimeException $e) { show('missing', relative($e->getMessage())); }
try { (new SplFileInfo("$root/data/hello.txt"))->getLinkTarget(); } catch (RuntimeException $e) { show('not a link', relative($e->getMessage())); }
$names = [];
foreach (new DirectoryIterator("$root/data") as $key => $entry) { $names[] = [$entry->getFilename(), $entry->isDot(), $entry->isFile()]; }
sort($names);
show('directory', $names);
$files = [];
foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($root, FilesystemIterator::SKIP_DOTS), RecursiveIteratorIterator::SELF_FIRST) as $path => $file) {
    $files[] = relative($path) . ' ' . $file->getType() . ' ' . ($file->isFile() ? $file->getSize() : '-');
}
sort($files);
show('recursive', $files);
$sub_paths = [];
$tree = new RecursiveIteratorIterator(new RecursiveDirectoryIterator("$root/lib", FilesystemIterator::SKIP_DOTS | FilesystemIterator::KEY_AS_FILENAME | FilesystemIterator::CURRENT_AS_SELF));
foreach ($tree as $name => $self) { $sub_paths[] = $name . ' ' . $self->getSubPathname() . ' ' . var_export($self->hasChildren(), true); }
sort($sub_paths);
show('sub paths', $sub_paths);
$glob = new GlobIterator("$root/data/*.txt", FilesystemIterator::KEY_AS_FILENAME);
$matches = [];
foreach ($glob as $name => $file) { $matches[] = $name . ' ' . relative($file->getPath()); }
show('glob', [count($glob), $matches]);
try { new FilesystemIterator("$root/nope"); } catch (UnexpectedValueException $e) { show('no directory', relative($e->getMessage())); }
mkdir("$root/spl-made");
file_put_contents("$root/spl-made/new.txt", 'new');
show('made', array_map('relative', iterator_to_array(new FilesystemIterator("$root/spl-made", FilesystemIterator::SKIP_DOTS | FilesystemIterator::KEY_AS_FILENAME | FilesystemIterator::CURRENT_AS_PATHNAME))));
"#;

#[test]
fn check_memory_tree_matches_disk() {
    // The engine runs PHP code on the native stack: give it room.
    let test_thread = std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(compare_every_script)
        .expect("the test thread starts");
    if let Err(panic_payload) = test_thread.join() {
        std::panic::resume_unwind(panic_payload);
    }
}

fn compare_every_script() {
    let temp_root = std::env::temp_dir()
        .canonicalize()
        .expect("the temporary directory exists")
        .join(format!("nphp-file-access-test-{}", std::process::id()));
    for (script_name, expected_part_items) in [
        (
            "file_script.php",
            &[
                "read: array (\n  0 => 'hello\nworld\n'",
                "No such file or directory",
                "mkdir(): File exists",
                "Directory not empty",
                "'logged\nagain\n'",
            ][..],
        ),
        (
            "include_script.php",
            &[
                "int(42)\nhelper\n",
                "deep ok",
                "generated generated.php",
                "done",
            ][..],
        ),
        (
            "stream_script.php",
            &[
                "read: array (\n  0 => 'hello\n',\n  1 => 6,",
                "Failed to open stream: No such file or directory",
                "readdir: array (\n  0 => \n  array (\n    0 => '.',",
                "'via url'",
            ][..],
        ),
        (
            "spl_script.php",
            &[
                "'<root>/lib/nested/deep.php file 70'",
                "'deep.php nested/deep.php false'",
                "SplFileInfo::getSize(): stat failed for <root>/nope",
                "Failed to open directory: No such file or directory",
                "'new.txt' => '<root>/spl-made/new.txt'",
            ][..],
        ),
    ] {
        let script_path = temp_root.join(script_name);

        let memory_access = Rc::new(MemoryFileAccess::create_tree(&temp_root));
        let memory_output = run_tree_script(&script_path, memory_access.clone());

        if temp_root.exists() {
            std::fs::remove_dir_all(&temp_root).expect("the old test tree can be removed");
        }
        write_disk_tree(&temp_root);
        let disk_output = run_tree_script(&script_path, Rc::new(DiskFileAccess));
        std::fs::remove_dir_all(&temp_root).expect("the test tree can be removed");

        assert_eq!(
            String::from_utf8_lossy(&memory_output),
            String::from_utf8_lossy(&disk_output),
            "{script_name}: the memory tree and the disk differ"
        );
        let output_text = String::from_utf8_lossy(&disk_output);
        for expected_part in expected_part_items {
            assert!(
                output_text.contains(expected_part),
                "{script_name}: the output lacks {expected_part:?}:\n{output_text}"
            );
        }
        // The memory tree was really used: the script's writes are there.
        assert!(
            memory_access.is_path_present(&temp_root.join(match script_name {
                "file_script.php" => "out.txt",
                "spl_script.php" => "spl-made/new.txt",
                "stream_script.php" => "stream-out.txt",
                _ => "generated.php",
            }))
        );
    }
}

/// The settings `differential_run_test.rs` runs nphp with.
const INI_SETTING_ITEMS: &[(&str, &str)] = &[
    ("include_path", "."),
    ("display_errors", "1"),
    ("error_reporting", "-1"),
    ("html_errors", "0"),
    ("log_errors", "0"),
    ("precision", "14"),
    ("serialize_precision", "-1"),
];

/// Compiles the script read through `file_access` and runs it there;
/// returns its output.
fn run_tree_script(script_path: &Path, file_access: Rc<dyn FileAccess>) -> Vec<u8> {
    let source_code = file_access
        .read_file_bytes(script_path)
        .expect("the script is in the tree");
    let script_text = script_path.to_string_lossy();
    let parse_result = nphp_syntax::parse_source(&source_code);
    assert!(
        parse_result.error_items.is_empty(),
        "{script_text} has a syntax error"
    );
    let compiled_script = nphp_vm::unit_check::compile_unit(
        &parse_result.source_file,
        &source_code,
        &script_text,
        false,
    )
    .unwrap_or_else(|_| panic!("{script_text} compiles"));
    let mut vm_setting = VmSetting {
        extension_items: extension_list::collect_extension_items(),
        ..VmSetting::default()
    };
    for (setting_name, setting_value) in INI_SETTING_ITEMS {
        vm_setting.apply_ini_setting(setting_name, setting_value);
    }
    let mut script_output = Vec::new();
    run_script_with_file_access(
        Arc::new(compiled_script),
        &script_text,
        &vm_setting,
        &mut script_output,
        file_access,
    );
    script_output
}

fn write_disk_tree(root_path: &Path) {
    for (relative_path, file_text) in TREE_FILE_ITEMS {
        let file_path = root_path.join(relative_path);
        std::fs::create_dir_all(file_path.parent().expect("a file is in a folder"))
            .expect("the test folder can be created");
        std::fs::write(&file_path, file_text).expect("the test file can be written");
    }
}

/// The `errno` values the disk gives, so warnings read the same.
const NO_ENTRY_ERROR: i32 = 2;
const BAD_DESCRIPTOR_ERROR: i32 = 9;
const ENTRY_EXISTS_ERROR: i32 = 17;
const NOT_DIRECTORY_ERROR: i32 = 20;
const IS_DIRECTORY_ERROR: i32 = 21;
const INVALID_ARGUMENT_ERROR: i32 = 22;
const NOT_EMPTY_ERROR: i32 = 39;
const LINK_LOOP_ERROR: i32 = 40;

fn make_os_error(error_number: i32) -> io::Error {
    io::Error::from_raw_os_error(error_number)
}

/// What a path in the memory tree holds.
#[derive(Clone)]
enum NodeContent {
    FileBytes(Vec<u8>),
    DirectoryEntry,
    LinkTarget(PathBuf),
}

#[derive(Clone)]
struct MemoryNode {
    node_content: NodeContent,
    permission_mode: u32,
    access_time: i64,
    modify_time: i64,
    inode_number: u64,
}

/// A file tree kept in memory, by normalized absolute path.
struct MemoryFileAccess {
    node_map: Rc<RefCell<BTreeMap<PathBuf, MemoryNode>>>,
    created_count: Cell<u64>,
}

impl MemoryFileAccess {
    /// The test tree under `root_path`, with `root_path`'s parents as
    /// empty directories.
    fn create_tree(root_path: &Path) -> Self {
        let file_access = MemoryFileAccess {
            node_map: Rc::new(RefCell::new(BTreeMap::new())),
            created_count: Cell::new(0),
        };
        file_access
            .create_directory(root_path, 0o755, true)
            .expect("the root can be created");
        for (relative_path, file_text) in TREE_FILE_ITEMS {
            let file_path = root_path.join(relative_path);
            file_access
                .create_directory(
                    file_path.parent().expect("a file is in a folder"),
                    0o755,
                    true,
                )
                .expect("the folder can be created");
            file_access
                .write_file_bytes(
                    &file_path,
                    file_text.as_bytes(),
                    FileWriteMode::ReplaceContent,
                )
                .expect("the file can be written");
        }
        file_access
    }

    fn make_node(&self, node_content: NodeContent, permission_mode: u32) -> MemoryNode {
        self.created_count.set(self.created_count.get() + 1);
        let now_seconds = read_now_seconds();
        MemoryNode {
            node_content,
            permission_mode,
            access_time: now_seconds,
            modify_time: now_seconds,
            inode_number: self.created_count.get(),
        }
    }

    /// The path with symbolic links in its last part followed when
    /// `follow_link`, and whether something is there.
    fn resolve_node_path(&self, file_path: &Path, follow_link: bool) -> io::Result<PathBuf> {
        let mut node_path = normalize_memory_path(file_path);
        let node_map = self.node_map.borrow();
        for _ in 0..40 {
            match node_map.get(&node_path) {
                Some(MemoryNode {
                    node_content: NodeContent::LinkTarget(target_path),
                    ..
                }) if follow_link => {
                    let parent_path = node_path.parent().unwrap_or(Path::new("/"));
                    node_path = normalize_memory_path(&parent_path.join(target_path));
                }
                Some(_) => return Ok(node_path),
                None => {
                    let has_file_parent = node_path.ancestors().skip(1).any(|ancestor_path| {
                        node_map.get(ancestor_path).is_some_and(|ancestor_node| {
                            matches!(ancestor_node.node_content, NodeContent::FileBytes(_))
                        })
                    });
                    return Err(make_os_error(if has_file_parent {
                        NOT_DIRECTORY_ERROR
                    } else {
                        NO_ENTRY_ERROR
                    }));
                }
            }
        }
        Err(make_os_error(LINK_LOOP_ERROR))
    }

    /// Checks that a new entry can be made at the path: its parent is a
    /// directory and nothing is there yet.
    fn check_new_entry(&self, entry_path: &Path) -> io::Result<PathBuf> {
        let entry_path = normalize_memory_path(entry_path);
        let parent_path = entry_path.parent().unwrap_or(Path::new("/"));
        if !self.is_directory_path(parent_path) {
            return Err(make_os_error(
                if self.read_file_metadata(parent_path, true).is_ok() {
                    NOT_DIRECTORY_ERROR
                } else {
                    NO_ENTRY_ERROR
                },
            ));
        }
        if self.node_map.borrow().contains_key(&entry_path) {
            return Err(make_os_error(ENTRY_EXISTS_ERROR));
        }
        Ok(entry_path)
    }

    fn has_child_entry(&self, directory_path: &Path) -> bool {
        self.node_map
            .borrow()
            .keys()
            .any(|node_path| node_path.parent() == Some(directory_path))
    }
}

impl FileAccess for MemoryFileAccess {
    fn read_file_bytes(&self, file_path: &Path) -> io::Result<Vec<u8>> {
        let node_path = self.resolve_node_path(file_path, true)?;
        match &self.node_map.borrow()[&node_path].node_content {
            NodeContent::FileBytes(file_bytes) => Ok(file_bytes.clone()),
            _ => Err(make_os_error(IS_DIRECTORY_ERROR)),
        }
    }

    fn write_file_bytes(
        &self,
        file_path: &Path,
        file_bytes: &[u8],
        write_mode: FileWriteMode,
    ) -> Result<(), FileWriteError> {
        let node_path = match self.resolve_node_path(file_path, true) {
            Ok(node_path) => node_path,
            Err(_) => {
                let entry_path = self
                    .check_new_entry(file_path)
                    .map_err(FileWriteError::OpenFailure)?;
                let new_node = self.make_node(NodeContent::FileBytes(Vec::new()), 0o644);
                self.node_map
                    .borrow_mut()
                    .insert(entry_path.clone(), new_node);
                entry_path
            }
        };
        let mut node_map = self.node_map.borrow_mut();
        let memory_node = node_map.get_mut(&node_path).expect("the node exists");
        let NodeContent::FileBytes(old_bytes) = &mut memory_node.node_content else {
            return Err(FileWriteError::OpenFailure(make_os_error(
                IS_DIRECTORY_ERROR,
            )));
        };
        if write_mode == FileWriteMode::ReplaceContent {
            old_bytes.clear();
        }
        old_bytes.extend_from_slice(file_bytes);
        memory_node.modify_time = read_now_seconds();
        Ok(())
    }

    fn read_file_metadata(&self, file_path: &Path, follow_link: bool) -> io::Result<FileMetadata> {
        let node_path = self.resolve_node_path(file_path, follow_link)?;
        let memory_node = self.node_map.borrow()[&node_path].clone();
        Ok(describe_memory_node(&memory_node))
    }

    fn check_path_access(&self, file_path: &Path, access_mode: AccessMode) -> bool {
        self.read_file_metadata(file_path, true)
            .is_ok_and(|file_metadata| match access_mode {
                AccessMode::ExecuteAccess => file_metadata.file_mode & 0o111 != 0,
                AccessMode::ReadAccess | AccessMode::WriteAccess => true,
            })
    }

    fn read_directory_names(&self, directory_path: &Path) -> io::Result<Vec<Vec<u8>>> {
        let node_path = self.resolve_node_path(directory_path, true)?;
        if !self.is_directory_path(&node_path) {
            return Err(make_os_error(NOT_DIRECTORY_ERROR));
        }
        Ok(self
            .node_map
            .borrow()
            .keys()
            .filter(|child_path| child_path.parent() == Some(node_path.as_path()))
            .filter_map(|child_path| child_path.file_name())
            .map(|child_name| child_name.as_bytes().to_vec())
            .collect())
    }

    fn canonicalize_path(&self, file_path: &Path) -> io::Result<PathBuf> {
        self.resolve_node_path(file_path, true)
    }

    fn create_directory(
        &self,
        directory_path: &Path,
        permission_mode: u32,
        is_recursive: bool,
    ) -> io::Result<()> {
        let directory_path = normalize_memory_path(directory_path);
        if is_recursive {
            let mut ancestor_items: Vec<&Path> = directory_path.ancestors().collect();
            ancestor_items.reverse();
            for ancestor_path in ancestor_items {
                if self.is_directory_path(ancestor_path) {
                    continue;
                }
                let entry_path = if ancestor_path.parent().is_none() {
                    ancestor_path.to_path_buf()
                } else {
                    self.check_new_entry(ancestor_path)?
                };
                let new_node = self.make_node(NodeContent::DirectoryEntry, permission_mode);
                self.node_map.borrow_mut().insert(entry_path, new_node);
            }
            return Ok(());
        }
        let entry_path = self.check_new_entry(&directory_path)?;
        let new_node = self.make_node(NodeContent::DirectoryEntry, permission_mode);
        self.node_map.borrow_mut().insert(entry_path, new_node);
        Ok(())
    }

    fn remove_directory(&self, directory_path: &Path) -> io::Result<()> {
        let node_path = self.resolve_node_path(directory_path, false)?;
        if !matches!(
            self.node_map.borrow()[&node_path].node_content,
            NodeContent::DirectoryEntry
        ) {
            return Err(make_os_error(NOT_DIRECTORY_ERROR));
        }
        if self.has_child_entry(&node_path) {
            return Err(make_os_error(NOT_EMPTY_ERROR));
        }
        self.node_map.borrow_mut().remove(&node_path);
        Ok(())
    }

    fn remove_file(&self, file_path: &Path) -> io::Result<()> {
        let node_path = self.resolve_node_path(file_path, false)?;
        if matches!(
            self.node_map.borrow()[&node_path].node_content,
            NodeContent::DirectoryEntry
        ) {
            return Err(make_os_error(IS_DIRECTORY_ERROR));
        }
        self.node_map.borrow_mut().remove(&node_path);
        Ok(())
    }

    fn rename_path(&self, from_path: &Path, to_path: &Path) -> io::Result<()> {
        let from_path = self.resolve_node_path(from_path, false)?;
        let to_path = normalize_memory_path(to_path);
        if self.node_map.borrow().contains_key(&to_path) {
            self.remove_file(&to_path)?;
        }
        let to_path = self.check_new_entry(&to_path)?;
        let mut node_map = self.node_map.borrow_mut();
        let moved_path_items: Vec<PathBuf> = node_map
            .keys()
            .filter(|node_path| node_path.starts_with(&from_path))
            .cloned()
            .collect();
        for moved_path in moved_path_items {
            let memory_node = node_map.remove(&moved_path).expect("the node exists");
            let relative_path = moved_path
                .strip_prefix(&from_path)
                .expect("the path is under the moved one");
            node_map.insert(to_path.join(relative_path), memory_node);
        }
        Ok(())
    }

    fn set_file_time(
        &self,
        file_path: &Path,
        access_seconds: i64,
        modify_seconds: i64,
    ) -> io::Result<()> {
        let node_path = self.resolve_node_path(file_path, true)?;
        let mut node_map = self.node_map.borrow_mut();
        let memory_node = node_map.get_mut(&node_path).expect("the node exists");
        memory_node.access_time = access_seconds;
        memory_node.modify_time = modify_seconds;
        Ok(())
    }

    fn set_permission_mode(&self, file_path: &Path, permission_mode: u32) -> io::Result<()> {
        let node_path = self.resolve_node_path(file_path, true)?;
        let mut node_map = self.node_map.borrow_mut();
        node_map
            .get_mut(&node_path)
            .expect("the node exists")
            .permission_mode = permission_mode & 0o7777;
        Ok(())
    }

    fn change_file_owner(
        &self,
        file_path: &Path,
        _user_id: Option<u32>,
        _group_id: Option<u32>,
        follow_link: bool,
    ) -> io::Result<()> {
        self.resolve_node_path(file_path, follow_link).map(|_| ())
    }

    fn create_symbolic_link(&self, target_path: &Path, link_path: &Path) -> io::Result<()> {
        let entry_path = self.check_new_entry(link_path)?;
        let new_node = self.make_node(NodeContent::LinkTarget(target_path.to_path_buf()), 0o777);
        self.node_map.borrow_mut().insert(entry_path, new_node);
        Ok(())
    }

    fn create_hard_link(&self, target_path: &Path, link_path: &Path) -> io::Result<()> {
        let target_path = self.resolve_node_path(target_path, false)?;
        let entry_path = self.check_new_entry(link_path)?;
        let target_node = self.node_map.borrow()[&target_path].clone();
        self.node_map.borrow_mut().insert(entry_path, target_node);
        Ok(())
    }

    fn read_link_target(&self, link_path: &Path) -> io::Result<PathBuf> {
        let node_path = self.resolve_node_path(link_path, false)?;
        match &self.node_map.borrow()[&node_path].node_content {
            NodeContent::LinkTarget(target_path) => Ok(target_path.clone()),
            _ => Err(make_os_error(INVALID_ARGUMENT_ERROR)),
        }
    }

    fn create_temp_file(&self, directory_path: &Path, name_prefix: &[u8]) -> io::Result<PathBuf> {
        let mut file_name = name_prefix.to_vec();
        file_name.extend_from_slice(format!("t{:05}", self.created_count.get() + 1).as_bytes());
        let temp_path =
            normalize_memory_path(directory_path).join(std::ffi::OsStr::from_bytes(&file_name));
        let entry_path = self.check_new_entry(&temp_path)?;
        let new_node = self.make_node(NodeContent::FileBytes(Vec::new()), 0o600);
        self.node_map
            .borrow_mut()
            .insert(entry_path.clone(), new_node);
        Ok(entry_path)
    }

    fn open_file(
        &self,
        file_path: &Path,
        open_option: &FileOpenOption,
    ) -> io::Result<Box<dyn OpenFile>> {
        let node_path = match self.resolve_node_path(file_path, true) {
            Ok(node_path) => {
                if open_option.is_exclusive {
                    return Err(make_os_error(ENTRY_EXISTS_ERROR));
                }
                let mut node_map = self.node_map.borrow_mut();
                let memory_node = node_map.get_mut(&node_path).expect("the node exists");
                match &mut memory_node.node_content {
                    NodeContent::FileBytes(file_bytes) => {
                        if open_option.is_truncate {
                            file_bytes.clear();
                        }
                    }
                    _ if open_option.can_write => return Err(make_os_error(IS_DIRECTORY_ERROR)),
                    _ => {}
                }
                node_path
            }
            Err(io_error) => {
                if !open_option.can_create {
                    return Err(io_error);
                }
                let entry_path = self.check_new_entry(file_path)?;
                let new_node = self.make_node(NodeContent::FileBytes(Vec::new()), 0o644);
                self.node_map
                    .borrow_mut()
                    .insert(entry_path.clone(), new_node);
                entry_path
            }
        };
        Ok(Box::new(MemoryOpenFile {
            node_map: self.node_map.clone(),
            node_path,
            byte_position: 0,
            open_option: *open_option,
        }))
    }

    fn read_disk_space(&self, directory_path: &Path) -> io::Result<DiskSpace> {
        self.resolve_node_path(directory_path, true)?;
        Ok(DiskSpace {
            free_bytes: 1e9,
            total_bytes: 2e9,
        })
    }
}

/// `stat(2)` of a node of the memory tree.
fn describe_memory_node(memory_node: &MemoryNode) -> FileMetadata {
    let (file_kind, type_bits, file_size) = match &memory_node.node_content {
        NodeContent::FileBytes(file_bytes) => {
            (FileKind::PlainFile, 0o100000, file_bytes.len() as u64)
        }
        NodeContent::DirectoryEntry => (FileKind::DirectoryNode, 0o040000, 4096),
        NodeContent::LinkTarget(target_path) => (
            FileKind::SymbolicLink,
            0o120000,
            target_path.as_os_str().len() as u64,
        ),
    };
    FileMetadata {
        file_kind,
        file_mode: type_bits | memory_node.permission_mode,
        file_size,
        device_id: 1,
        inode_number: memory_node.inode_number,
        link_count: 1,
        user_id: 0,
        group_id: 0,
        special_device_id: 0,
        access_time: memory_node.access_time,
        modify_time: memory_node.modify_time,
        change_time: memory_node.modify_time,
        block_size: 4096,
        block_count: file_size.div_ceil(512),
    }
}

/// A file of the memory tree opened by `fopen()`: reads and writes go to
/// the node's bytes, with the errors the disk gives.
struct MemoryOpenFile {
    node_map: Rc<RefCell<BTreeMap<PathBuf, MemoryNode>>>,
    node_path: PathBuf,
    byte_position: u64,
    open_option: FileOpenOption,
}

impl OpenFile for MemoryOpenFile {
    fn read_bytes(&mut self, read_buffer: &mut [u8]) -> io::Result<usize> {
        if !self.open_option.can_read {
            return Err(make_os_error(BAD_DESCRIPTOR_ERROR));
        }
        let node_map = self.node_map.borrow();
        let NodeContent::FileBytes(file_bytes) = &node_map[&self.node_path].node_content else {
            return Err(make_os_error(IS_DIRECTORY_ERROR));
        };
        let start_index = (self.byte_position as usize).min(file_bytes.len());
        let read_count = read_buffer.len().min(file_bytes.len() - start_index);
        read_buffer[..read_count]
            .copy_from_slice(&file_bytes[start_index..start_index + read_count]);
        self.byte_position += read_count as u64;
        Ok(read_count)
    }

    fn write_bytes(&mut self, written_bytes: &[u8]) -> io::Result<usize> {
        if !self.open_option.can_write {
            return Err(make_os_error(BAD_DESCRIPTOR_ERROR));
        }
        let mut node_map = self.node_map.borrow_mut();
        let memory_node = node_map.get_mut(&self.node_path).expect("the node exists");
        let NodeContent::FileBytes(file_bytes) = &mut memory_node.node_content else {
            return Err(make_os_error(IS_DIRECTORY_ERROR));
        };
        if self.open_option.is_append {
            self.byte_position = file_bytes.len() as u64;
        }
        let start_index = self.byte_position as usize;
        let end_index = start_index + written_bytes.len();
        if end_index > file_bytes.len() {
            file_bytes.resize(end_index, 0);
        }
        file_bytes[start_index..end_index].copy_from_slice(written_bytes);
        self.byte_position = end_index as u64;
        memory_node.modify_time = read_now_seconds();
        Ok(written_bytes.len())
    }

    fn seek_position(&mut self, seek_from: io::SeekFrom) -> io::Result<u64> {
        let file_size = describe_memory_node(&self.node_map.borrow()[&self.node_path]).file_size;
        let new_position = match seek_from {
            io::SeekFrom::Start(start_offset) => Some(start_offset as i64),
            io::SeekFrom::Current(seek_offset) => {
                (self.byte_position as i64).checked_add(seek_offset)
            }
            io::SeekFrom::End(seek_offset) => (file_size as i64).checked_add(seek_offset),
        };
        match new_position {
            Some(new_position) if new_position >= 0 => {
                self.byte_position = new_position as u64;
                Ok(self.byte_position)
            }
            _ => Err(make_os_error(INVALID_ARGUMENT_ERROR)),
        }
    }

    fn truncate_file(&mut self, file_size: u64) -> io::Result<()> {
        if !self.open_option.can_write {
            return Err(make_os_error(INVALID_ARGUMENT_ERROR));
        }
        let mut node_map = self.node_map.borrow_mut();
        let memory_node = node_map.get_mut(&self.node_path).expect("the node exists");
        let NodeContent::FileBytes(file_bytes) = &mut memory_node.node_content else {
            return Err(make_os_error(INVALID_ARGUMENT_ERROR));
        };
        file_bytes.resize(file_size as usize, 0);
        Ok(())
    }

    fn read_open_metadata(&self) -> io::Result<FileMetadata> {
        Ok(describe_memory_node(
            &self.node_map.borrow()[&self.node_path],
        ))
    }

    fn lock_file(&mut self, _lock_kind: FileLockKind, _is_nonblocking: bool) -> io::Result<()> {
        Ok(())
    }

    fn sync_file(&mut self, _is_data_only: bool) -> io::Result<()> {
        Ok(())
    }
}

/// An absolute path without `.` and `..` (relative paths start at the
/// process's current directory).
fn normalize_memory_path(file_path: &Path) -> PathBuf {
    let absolute_path = if file_path.is_absolute() {
        file_path.to_path_buf()
    } else {
        std::env::current_dir()
            .expect("the current directory exists")
            .join(file_path)
    };
    let mut normal_path = PathBuf::from("/");
    for path_component in absolute_path.components() {
        match path_component {
            Component::ParentDir => {
                normal_path.pop();
            }
            Component::Normal(component_name) => normal_path.push(component_name),
            Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
        }
    }
    normal_path
}

fn read_now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed_time| elapsed_time.as_secs() as i64)
}
