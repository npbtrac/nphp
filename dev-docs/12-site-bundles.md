# Site bundles

Epic 10 (#20) runs WordPress and Laravel on shared hosting from **bundles**:
a site's files compiled ahead of time into one file each, so the server
never parses or compiles while serving requests. A site is an ordered list
of bundles, its **layers**: WordPress itself, then the site's own files.
Sites on the same WordPress version share the core layer.

This page grows with the epic. Done so far:

1. compiling a folder into a bundle (`nphp compile`);
2. running from a site's layers, with bundled files at their original
   paths (`nphp run --bundle`).
3. PHP settings as JSON (`--settings`), checked against the layers, and
   `.user.ini` files for sites that run from the disk.

## Compiling a folder

```bash
nphp compile ./wordpress -o wordpress-7.1.5.nphpc
nphp compile ./mysite --base wordpress-7.1.5.nphpc -o mysite.nphpc
```

`nphp compile <folder> -o <bundle>` compiles every `.php` file below the
folder. For each file the bundle holds its path relative to the folder,
its original bytes (WordPress reads plugin headers from them, error pages
show their lines) and its compiled unit.

- **Every error at once.** Each file is parsed and compiled as `nphp -l`
  would. Every error in the folder is printed to standard error, worded as
  PHP 8.5 words it (`Fatal error: Cannot redeclare A::f() in
  /site/a.php on line 2`); the command then exits with 1 and writes no
  bundle.
- **`--base <bundle>`**: a file the base bundle already holds with the
  same bytes is left out, so the second command above writes a bundle with
  `wp-config.php` and the site's own files only. A file the base holds
  with other bytes is an error naming the file, so a changed core file is
  never hidden. The base must come from the same nphp (see below).
- **`--data <pattern>`**: files that are not PHP (images, CSS, JavaScript,
  translations) stay on disk unless a pattern matches them. Patterns match
  the path relative to the folder like `.gitignore` patterns: `*` and `?`
  stop at `/`, `**` doesn't, and a pattern with no `/` matches the file
  name in any folder (`--data '*.mo'`, `--data 'wp-content/languages/**'`).
- **Byte-identical output.** The same files always give the same bundle,
  wherever the folder is and whenever it is compiled: entries are sorted
  by path and nothing that varies between builds (a time, an absolute path)
  is written. A unit holds no file paths (`nphp run --unit-round-trip`
  proves it on the whole pass list; see
  [07-compiler-and-vm.md](07-compiler-and-vm.md)), so a bundle runs
  wherever it is mounted.
- The bundle is written under a temporary name and renamed into place, so
  a server never reads a half-written bundle.

The pinned WordPress 7.1.5 (1,512 PHP files) compiles in about 1.2
seconds into a 53 MB bundle, and Laravel 13 with its `vendor/` (8,352
files) in about 3 seconds into 117 MB. CI compiles both, and a WordPress
site layer with `--base`, on every pull request (the corpus job).

## Running from layers

```bash
nphp run --bundle wordpress-7.1.5.nphpc --bundle mysite.nphpc --mount /srv/mysite index.php
```

`nphp run --bundle <bundle>` (repeatable, in layer order) runs a script
from a site's layers, each mounted at `--mount <folder>` (the current
folder by default). The site's file tree is its layers, then the disk
(`nphp_bundle::layered_site`, a `FileAccess` of its own, so every file
function and `include` see it):

- **Original paths.** A bundled file appears at its mount folder plus its
  path in the bundle. `__FILE__`, `__DIR__`, `get_included_files()`,
  `realpath()`, exception files and Reflection show the path where the
  layer is mounted on this server, not where it was compiled, since a unit
  holds no paths. One bundle mounted at two folders gives each its own
  paths.
- **One tree.** The folders of every layer and of the disk are merged:
  `scandir()`, `glob()`, `opendir()`, `DirectoryIterator` and
  `RecursiveDirectoryIterator` list them together, and a mount folder
  appears in its parent. Uploads, caches, logs and sessions stay on the
  disk; writing into a folder that is only in a layer makes it on the
  disk.
- **Compiled units.** `include` and `require` of a bundled PHP file run
  its compiled unit (loaded once per bundle and shared by every request
  and thread); nothing is parsed or compiled. Its original bytes are what
  `file_get_contents()`, `fopen()` and error pages read.
- **Read-only.** A bundled file is a plain file with mode `0444`, the
  bundle file's times, device and owner, and a made-up inode. Writing,
  removing, renaming, `touch()` or `chmod()` on it fails with "Read-only
  file system"; `is_writable()` is false. An opened bundled file is copied
  into a file in memory (`memfd_create`), so it has a descriptor for
  `stream_select()` and `proc_open()` as a disk file has.
- **Layers that don't fit are refused** before anything runs: a layer
  from another nphp, bytecode format or compile settings, a path that is a
  file in two layers (or a file in one and a folder in another), and a
  damaged bundle, each named in the message.

**The bundle check.** `nphp run --bundle-round-trip <file.php>` compiles
the script into a bundle of its own, mounted at its folder, and runs it
from there. The differential tests run every script that way too, and CI
runs the whole php-src pass list that way (the php-src jobs): every test
gives the same result as a normal run. The one exception,
`Zend/tests/exit/exit_statements.phpt`, writes over its own script, which
a read-only bundled file refuses by design (`BUNDLE_ROUND_TRIP_EXCLUDED_MAP`
in `tools/compare_phpt.py`). A relocation test
(`crates/nphp_cli/tests/bundle_run_test.rs`) compiles a site in one
folder, mounts it in another and compares `__FILE__`, `__DIR__`,
`include` and the file functions with PHP 8.5 running the same files from
the second folder.

## Settings as JSON

A site carries its PHP settings as a JSON file instead of a `php.ini`:

```json
{ "memory_limit": "256M", "display_errors": false, "precision": 17 }
```

`nphp run`, `nphp serve` and `nphp fpm` take it as `--settings <file>`
(`crates/nphp_cli/src/setting_json.rs`).

- **Values.** A string is the value itself, as `php.ini` gives it in
  quotes: constants and `${name}` are not read in it, so a mask is a
  number (`"error_reporting": 22527` for `E_ALL & ~E_DEPRECATED`). A
  number is its text, and `true` and `false` are what `On` and `Off` give
  in `php.ini` (`"1"` and `""`). `ini_get()`, `ini_set()`,
  `ini_restore()` and `ini_get_all()` then see the value as PHP 8.5 sees
  the same setting given with `-d`: it is the setting's startup value.
- **Order of precedence**, last wins: nphp's defaults (with any
  `php.ini`), the JSON settings, then `-d`. Hosts get their own JSON in
  story 4.
- **Errors stop nphp at startup**, naming the file and the key: a name
  that is no setting of the engine or of an extension built into this
  `nphp` (a typo, or `xdebug.mode` with no Xdebug), a value that is `null`,
  an array or an object, a key given twice, and JSON that isn't valid, with
  its line and column. The JSON reader
  (`crates/nphp_cli/src/json_document.rs`) is strict (RFC 8259), refuses
  nesting deeper than 64 and is fuzzed with random edits.
- **Compile settings must match the layers.** A setting that changes how
  a file compiles (`short_open_tag`, the only one nphp records) must have
  the value every layer was compiled with, wherever it comes from; a
  mismatch stops `nphp run --bundle` naming the setting and the layer:

  ```text
  nphp run: the setting short_open_tag is off here, but the layer site.bundle was compiled with it on; set short_open_tag=1 for this site
  ```

### `.user.ini`

Sites that run from the disk with `nphp fpm` or `nphp-cgi` read
`.user.ini` files as php-fpm and php-cgi do
(`crates/nphp_sapi/src/user_ini.rs`, php-src's
`php_cgi_ini_activate_user_config()`):

- the file named by `user_ini.filename` (`.user.ini`; empty turns this
  off) in every folder from `DOCUMENT_ROOT` down to the script's, a file
  further down winning; for a script outside the document root, its own
  folder's file only;
- only settings a folder may change (`INI_PERDIR`); others, and names that
  are no setting, are left out silently, as PHP does;
- over `PHP_VALUE`, but never over `PHP_ADMIN_VALUE`;
- each folder's result is kept for `user_ini.cache_ttl` seconds (300).

Like `PHP_VALUE`, a `.user.ini` value is the request's startup value in
nphp: `ini_restore()` doesn't go back to the `php.ini` value and
`get_cfg_var()` sees it, where PHP keeps the two apart.

## The format

`nphp_bundle::bundle_format` writes and reads it. It is laid out to be
used in place, from a read-only memory map, with no pointers to fix up:
every reference is an offset from the start of the file.

| Part | Content |
|---|---|
| Preamble | `NPHPBNDL`, the format version, and the offsets of the header and the entry table |
| Header | the nphp version, the PHP version, the bytecode format version and the compile settings (`short_open_tag`) |
| Entry table | one 56-byte entry per file, sorted by path: the path, the kind (PHP file or other file), the original bytes and the compiled unit, each as an offset and a length |
| Data | paths, sources and units, each on an 8-byte boundary |
| Content hash | SHA-256 of everything before it |

**Bundles are tied to the nphp that compiled them.** A bundle from another
nphp version, PHP version, bytecode format or compile settings is refused
with the difference and "compile it again"; upgrading nphp means compiling
every layer again, shared ones first.

**A bundle is hostile input.** `open_bundle` checks the content hash, then
every offset, length, path and kind, before anything reads an entry;
paths must be plain relative paths (no `..`, no empty or `.` part, no NUL
byte) and sorted, so a lookup is a binary search. A truncated, damaged or
hand-edited bundle is an error, never a panic, a hang or a huge
allocation. `crates/nphp_bundle/tests/bundle_format_test.rs` cuts a bundle
at every length, changes every byte, sets every field to awkward values
(with the hash made to match) and makes random edits
(`NPHP_FUZZ_ITERATIONS`, 2000 by default).
