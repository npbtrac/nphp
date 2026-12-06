# Site bundles

Epic 10 (#20) runs WordPress and Laravel on shared hosting from **bundles**:
a site's files compiled ahead of time into one file each, so the server
never parses or compiles while serving requests. A site is an ordered list
of bundles, its **layers**: WordPress itself, then the site's own files.
Sites on the same WordPress version share the core layer.

This page grows with the epic. Done so far:

1. compiling a folder into a bundle (`nphp compile`).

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
