//! Running from bundles (`nphp run --bundle`): a site compiled in one
//! folder and mounted in another prints what PHP 8.5 prints running the
//! same files from that folder, bundled PHP files run their compiled
//! units, and bundles that don't fit are refused.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn create_work_dir(test_name: &str) -> PathBuf {
    let work_dir = std::env::temp_dir().join(format!(
        "nphp-bundle-run-{test_name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&work_dir);
    std::fs::create_dir_all(&work_dir).expect("the work folder is created");
    work_dir
}

fn write_site_file(folder_path: &Path, relative_path: &str, file_text: &str) {
    let file_path = folder_path.join(relative_path);
    std::fs::create_dir_all(file_path.parent().expect("a parent folder"))
        .expect("the folder is created");
    std::fs::write(file_path, file_text).expect("the file is written");
}

fn show_path_text(file_path: &Path) -> &str {
    file_path.to_str().expect("a UTF-8 path")
}

fn run_nphp(arg_items: &[&str], current_dir: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nphp"))
        .args(arg_items)
        .current_dir(current_dir)
        .output()
        .expect("nphp runs")
}

/// The site's PHP files: they print paths, include each other and use
/// the file functions on themselves and on the disk's `data/` folder.
const SITE_FILE_ITEMS: &[(&str, &str)] = &[
    ("index.php", INDEX_SCRIPT_SOURCE),
    (
        "lib/helper.php",
        "<?php\nfunction helper_dir() { return __DIR__; }\nfunction helper_line() { return [__FILE__, __LINE__]; }\nreturn basename(__FILE__);\n",
    ),
    (
        "lib/deeper/inner.php",
        "<?php\nreturn [__FILE__, __DIR__, realpath(__DIR__ . '/../helper.php')];\n",
    ),
    (
        "lib/broken.php",
        "<?php\nfunction broken_call() { throw new RuntimeException('from the bundle'); }\n",
    ),
    ("assets/readme.txt", "first line\nsecond line\n"),
];

const INDEX_SCRIPT_SOURCE: &str = r#"<?php
function show($label, $value) { echo $label, ': ', var_export($value, true), "\n"; }
$root = __DIR__;
show('file', [__FILE__, __DIR__, __LINE__]);
show('include', [require __DIR__ . '/lib/helper.php', include 'lib/deeper/inner.php', helper_dir(), helper_line()]);
show('once', [require_once __DIR__ . '/lib/../lib/helper.php', include_once "$root/lib/helper.php"]);
show('included', array_map(fn ($path) => substr($path, strlen($root)), get_included_files()));
show('tests', [file_exists("$root/lib/helper.php"), is_file("$root/lib"), is_dir("$root/lib/deeper"), is_dir("$root/data"), file_exists("$root/lib/missing.php"), is_readable("$root/index.php")]);
show('sizes', [filesize("$root/lib/broken.php"), filesize("$root/data/disk.txt"), filetype("$root/lib"), filetype("$root/index.php")]);
show('read', [file_get_contents("$root/lib/helper.php", false, null, 6, 17), file("$root/assets/readme.txt", FILE_IGNORE_NEW_LINES), file_get_contents("$root/data/disk.txt")]);
show('realpath', [realpath("$root/lib/deeper/../helper.php"), realpath('lib/deeper'), realpath("$root/nope")]);
$top = scandir($root);
show('scandir', [$top, scandir("$root/lib"), scandir("$root/lib", SCANDIR_SORT_DESCENDING)]);
show('glob', [array_map('basename', glob("$root/lib/*.php")), array_map('basename', glob("$root/*", GLOB_ONLYDIR)), array_map('basename', glob("$root/{lib,data}/*", GLOB_BRACE))]);
$names = [];
$handle = opendir("$root/lib");
while (($name = readdir($handle)) !== false) { $names[] = $name; }
closedir($handle);
sort($names);
show('readdir', $names);
$file = fopen("$root/assets/readme.txt", 'r');
fseek($file, 6);
show('fopen', [fgets($file), ftell($file), feof($file), fread($file, 100), feof($file)]);
fclose($file);
$info = new SplFileInfo("$root/lib/helper.php");
show('spl', [$info->getSize(), $info->getRealPath(), $info->isFile(), $info->getExtension()]);
$entries = [];
foreach (new DirectoryIterator("$root/lib") as $entry) { if (!$entry->isDot()) { $entries[] = [$entry->getFilename(), $entry->isDir()]; } }
sort($entries);
show('iterator', $entries);
$found = [];
foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator("$root/lib", FilesystemIterator::SKIP_DOTS)) as $path => $entry) { $found[] = substr($path, strlen($root)); }
sort($found);
show('recursive', $found);
show('reflection', [(new ReflectionFunction('helper_dir'))->getFileName(), (new ReflectionFunction('helper_dir'))->getStartLine()]);
require "$root/lib/broken.php";
try { broken_call(); } catch (RuntimeException $exception) { show('exception', [$exception->getFile(), $exception->getLine(), $exception->getTrace()[0]['file']]); }
show('write', [file_put_contents("$root/data/out.txt", 'written'), file_get_contents("$root/data/out.txt"), unlink("$root/data/out.txt")]);
"#;

/// The same site, compiled in one folder and mounted in another, prints
/// what PHP prints running the files from that other folder.
#[test]
fn test_bundle_mounted_elsewhere_matches_php() {
    let Some(php_binary) = find_php_binary() else {
        assert!(
            std::env::var_os("NPHP_REQUIRE_PHP").is_none(),
            "no PHP 8.5 binary (php or php8.5) found on PATH"
        );
        eprintln!("skipped: no PHP 8.5 binary found on PATH");
        return;
    };
    let work_dir = create_work_dir("relocated");
    let compiled_path = work_dir.join("compiled/here");
    let served_path = work_dir.join("served/over/there");
    for (relative_path, file_text) in SITE_FILE_ITEMS {
        write_site_file(&compiled_path, relative_path, file_text);
        write_site_file(&served_path, relative_path, file_text);
    }
    write_site_file(&served_path, "data/disk.txt", "on the disk\n");
    let bundle_path = work_dir.join("site.nphpc");
    let compile_output = run_nphp(
        &[
            "compile",
            show_path_text(&compiled_path),
            "-o",
            show_path_text(&bundle_path),
            "--data",
            "*.txt",
        ],
        &work_dir,
    );
    assert!(
        compile_output.status.success(),
        "{}",
        String::from_utf8_lossy(&compile_output.stderr)
    );

    let php_output = Command::new(&php_binary)
        .args(["-n", "-d", "include_path=.", "index.php"])
        .current_dir(&served_path)
        .output()
        .expect("php runs");
    assert!(php_output.status.success());

    // The served folder now has the disk's files only; the rest comes
    // from the bundle.
    for (relative_path, _) in SITE_FILE_ITEMS {
        std::fs::remove_file(served_path.join(relative_path)).expect("removed");
    }
    let nphp_output = run_nphp(
        &[
            "run",
            "-n",
            "-d",
            "include_path=.",
            "--bundle",
            show_path_text(&bundle_path),
            "index.php",
        ],
        &served_path,
    );
    assert_eq!(
        String::from_utf8_lossy(&nphp_output.stdout),
        String::from_utf8_lossy(&php_output.stdout),
        "stderr: {}",
        String::from_utf8_lossy(&nphp_output.stderr)
    );
    assert_eq!(nphp_output.status.code(), php_output.status.code());

    // --mount gives the folder explicitly, from anywhere.
    let mounted_output = run_nphp(
        &[
            "run",
            "-n",
            "-d",
            "include_path=.",
            "--bundle",
            show_path_text(&bundle_path),
            "--mount",
            show_path_text(&served_path),
            show_path_text(&served_path.join("index.php")),
        ],
        &served_path,
    );
    assert_eq!(mounted_output.stdout, nphp_output.stdout);
    let _ = std::fs::remove_dir_all(&work_dir);
}

/// A bundled file runs its compiled unit, not its source: a bundle whose
/// unit says something else than its source runs the unit.
#[test]
fn test_bundled_script_runs_its_unit() {
    let work_dir = create_work_dir("unit");
    let source_text = "<?php echo 'from the source';";
    let unit_text =
        "<?php echo 'from the unit', \"\\n\", __FILE__, \"\\n\"; include __DIR__ . '/other.php';";
    let other_source = "<?php echo 'other source';";
    let other_unit = "<?php echo 'other unit', \"\\n\";";
    let mut bundle_builder =
        nphp_bundle::BundleBuilder::new(nphp_bundle::BundleSetting::create_current("8.5"));
    for (relative_path, shown_source, compiled_source) in [
        ("index.php", source_text, unit_text),
        ("other.php", other_source, other_unit),
    ] {
        let parse_result = nphp_syntax::parse_source(compiled_source.as_bytes());
        let compiled_script = nphp_compiler::compile_script(
            &parse_result.source_file,
            compiled_source.as_bytes(),
            "/elsewhere.php",
        )
        .expect("compiles");
        bundle_builder
            .add_script_entry(
                relative_path.as_bytes(),
                shown_source.as_bytes().to_vec(),
                &compiled_script,
            )
            .expect("added");
    }
    let bundle_path = work_dir.join("unit.nphpc");
    std::fs::write(&bundle_path, bundle_builder.write_bundle_bytes()).expect("written");
    let run_output = run_nphp(
        &[
            "run",
            "-n",
            "--bundle",
            show_path_text(&bundle_path),
            "index.php",
        ],
        &work_dir,
    );
    assert_eq!(
        String::from_utf8_lossy(&run_output.stdout),
        format!(
            "from the unit\n{}\nother unit\n",
            show_path_text(&work_dir.join("index.php"))
        )
    );
    let _ = std::fs::remove_dir_all(&work_dir);
}

#[test]
fn test_bundles_that_do_not_fit_are_refused() {
    let work_dir = create_work_dir("refused");
    write_site_file(&work_dir.join("core"), "index.php", "<?php echo 1;");
    write_site_file(&work_dir.join("site"), "index.php", "<?php echo 2;");
    for layer_name in ["core", "site"] {
        let compile_output = run_nphp(
            &["compile", layer_name, "-o", &format!("{layer_name}.nphpc")],
            &work_dir,
        );
        assert!(compile_output.status.success());
    }
    let overlap_output = run_nphp(
        &[
            "run",
            "-n",
            "--bundle",
            "core.nphpc",
            "--bundle",
            "site.nphpc",
            "--mount",
            "/srv/site",
            "/srv/site/index.php",
        ],
        &work_dir,
    );
    assert_eq!(overlap_output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&overlap_output.stderr),
        "nphp run: /srv/site/index.php is in two layers: core.nphpc and site.nphpc\n"
    );

    std::fs::write(work_dir.join("damaged.nphpc"), b"NPHPBNDL").expect("written");
    let damaged_output = run_nphp(
        &["run", "-n", "--bundle", "damaged.nphpc", "index.php"],
        &work_dir,
    );
    assert_eq!(damaged_output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&damaged_output.stderr),
        "nphp run: damaged.nphpc: not an nphp bundle\n"
    );

    let missing_output = run_nphp(
        &["run", "-n", "--bundle", "core.nphpc", "missing.php"],
        &work_dir,
    );
    assert_eq!(missing_output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&missing_output.stderr),
        "Could not open input file: missing.php\n"
    );
    let _ = std::fs::remove_dir_all(&work_dir);
}

/// `--bundle-round-trip` runs the script from a bundle of its own and
/// prints what a normal run prints.
#[test]
fn test_bundle_round_trip_matches_a_normal_run() {
    let work_dir = create_work_dir("round-trip");
    write_site_file(
        &work_dir,
        "script.php",
        "<?php\necho __FILE__, ' ', __LINE__, \"\\n\";\nvar_dump(file_exists(__FILE__), filesize(__FILE__), is_file(__DIR__ . '/data.txt'), scandir(__DIR__));\ninclude __DIR__ . '/data.txt';\n",
    );
    write_site_file(&work_dir, "data.txt", "plain text from the disk\n");
    let normal_output = run_nphp(&["run", "-n", "script.php"], &work_dir);
    let bundle_output = run_nphp(
        &["run", "-n", "--bundle-round-trip", "script.php"],
        &work_dir,
    );
    assert!(normal_output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&bundle_output.stdout),
        String::from_utf8_lossy(&normal_output.stdout)
    );
    // A script that doesn't compile is reported as in a normal run.
    write_site_file(&work_dir, "broken.php", "<?php\nfunction f() {\n");
    let broken_normal = run_nphp(&["run", "-n", "broken.php"], &work_dir);
    let broken_bundle = run_nphp(
        &["run", "-n", "--bundle-round-trip", "broken.php"],
        &work_dir,
    );
    assert_eq!(broken_bundle.stdout, broken_normal.stdout);
    assert_eq!(broken_bundle.status.code(), broken_normal.status.code());
    let _ = std::fs::remove_dir_all(&work_dir);
}

fn find_php_binary() -> Option<String> {
    ["php8.5", "php"].into_iter().find_map(|binary_name| {
        let version_output = Command::new(binary_name)
            .args([
                "-n",
                "-r",
                "echo PHP_MAJOR_VERSION . '.' . PHP_MINOR_VERSION;",
            ])
            .output()
            .ok()?;
        (version_output.stdout == b"8.5").then(|| binary_name.to_string())
    })
}
