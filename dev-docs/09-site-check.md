# What a site needs that nphp lacks: `nphp check`

`nphp check <folder>` (epic 34, #155, story 2) reads every PHP file below
a folder, runs none of them, and lists what they use of PHP 8.5.13 that
nphp doesn't have.

```bash
nphp check /var/www/site
nphp check /var/www/site --leave-out vendor/tests --leave-out storage
nphp check /var/www/site --format json
```

```
Missing in nphp: 498 functions, 53 classes, 181 constants, 2 settings
...
mbstring:
  function mb_check_encoding: 4 files, first wp-includes/PHPMailer/PHPMailer.php:1624
...

Missing in nphp, and the files have another way: 143 functions, 4 classes, 21 constants
...
mbstring:
  function mb_chr: 1 file, first wp-includes/html-api/class-wp-html-decoder.php:503 (the files declare it)
  function mb_scrub: 1 file, first wp-includes/utf8.php:118 (only behind a check)
...

For compiler mode (dev-docs/00-overview.md, "Which mode to choose"):
  include with a worked-out path: 281 files, first wp-admin/about.php:43

1900 files read.
```

| What | How it is |
|---|---|
| The first list | each function, class (also interfaces, traits and enums), constant and setting that nphp lacks, below the extension it belongs to in PHP: how many files name it, and the file and line of its first use that is behind no check. Files are taken in the byte order of their paths, so the list is the same on every machine |
| The second list | the names the files have another way for: used only behind a check that they are there, or declared by the files themselves (a polyfill) |
| For compiler mode | what of [the two modes' table](00-overview.md#which-mode-to-choose) the files use: `eval`, an `include` (or `require`, `_once`) whose path is not fixed text, `__DIR__` and `__FILE__` joined with `.`, and `$$name` |
| Not read | the files PHP can't read (with the line and the reason; what they name before that is on the lists), and the files and folders that can't be opened |
| `--leave-out <folder>` | leaves a folder below the checked one out: its path from there, or a full path. As often as needed |
| `--format text\|json` | text when left out |
| Exit code | `0`: nothing is missing and every file was read; `1`: something is missing, or a file couldn't be read, so nobody knows; `2`: wrong use |

## Which files

Files that end with `.php`, `.inc` or `.phtml` (in any case), and files
with no ending whose first line starts with `<?php`, or with `#!` and
names `php` (Laravel's `artisan`). Files with other endings are not read,
also when an `include` runs them.

No link is followed. What a link leads to inside the folder is read where
it is; a link that leads out of the folder, or to nothing, is on the list
of what wasn't read. A file larger than 64 MiB isn't read, and one that
nests deeper than 5,000 levels is read up to there; both are on that
list.

## How a name is found

`site_lexer.rs` splits a file as PHP's own scanner does, and
`site_reader.rs` follows PHP 8.5's grammar. So a name in a comment or a
string is not a use, nor is a method (`$x->strlen()`), a member's name, a
named argument or an array's key. Short tags (`<?`) open PHP, as with
`php -n`.

Names are looked up as PHP does it: through `use`, `use function`,
`use const`, groups and aliases, and the file's namespace. A function or a
constant written with no `\` in a namespace is the namespace's when one
of the files declares it there, and else PHP's own. Functions and classes
are found in any case of letters, constants only as written.

A class is named by `new`, `::` (also `X::class`), `extends`,
`implements`, `instanceof`, `catch`, a type, an attribute or a trait's
`use`; a `use` at the top of a file alone is no use. A setting is a string
written as the first argument of `ini_get`, `get_cfg_var`, `ini_restore`,
`ini_set` or `ini_alter`: one that is only read counts as missing when
nphp doesn't give PHP's value for it, one that is changed when nphp can't
change it. `` `command` `` counts as `shell_exec`. PHP's words that look
like functions (`isset`, `exit`, `clone`) are not on the lists.

## Behind a check

The checks are `function_exists`, `class_exists`, `interface_exists`,
`trait_exists`, `enum_exists`, `defined` and `extension_loaded` (which
stands for every name of the extension), with the name written there as a
string or as `X::class`.

The reader works out what each condition says when it is true and when it
is false, through `!`, `&&`, `||`, `and`, `or`, `? :`, `=`, and a
comparison with `true` or `false`. A name is behind a check where that
says it is there:

- in the body of `if`, `elseif`, `while` or `for`, and in the `else` of
  the opposite check;
- in the rest of a block after `if (!check) { ... }` whose every path ends
  with `return`, `throw`, `exit`, `continue` or `break`, and after
  `check || exit;`;
- on the right of `check &&` and `!check ||`, in the side of `? :` it
  belongs to, and in the arm of a `match (true)` it opens;
- in functions and classes written inside such a place.

Code PHP 8.5.13 never reaches counts as behind a check too, and declares
nothing: the wrong side of a comparison of `PHP_VERSION_ID` (or
`PHP_MAJOR_VERSION` ...) with a number or of
`version_compare(PHP_VERSION, '8.1', '<')`, and what follows a `return`.

**When it isn't sure, a name counts as missing.** So these are on the
first list, though their site may be fine:

- a use after a label (`goto` may reach it with no check);
- a check whose answer is kept first (`$has = function_exists('x'); if
  ($has)`, a constant, a property), asked in another function or file, or
  asked in another way (`is_callable`, `method_exists`,
  `PHP_VERSION >= '8.1'`);
- a check in a `case` of `switch (true)`;
- a function, or a class whose parents no check names, written outside
  every block after `if (!check) return;`: PHP declares it before the
  first line runs.

**And these are on the second list, though the site may need them:**

- a name that one of the files declares, whichever file it is and whether
  it is ever included: a folder with declarations for an editor (stubs)
  should be left out with `--leave-out`;
- a check that is right about PHP, and a site that does nothing useful
  without the name.

## What can't be seen

- **A name worked out while the site runs**: `$name()`, `new $class`,
  `constant($name)`, `ini_get($name)`.
- **A name in a plain string that is called or read later**:
  `array_map('mb_strtoupper', $list)`, `call_user_func('x')`,
  `constant('X')`. The function that takes it is on the list, the string
  isn't.
- **Methods, properties and class constants**: that a class is there says
  nothing of what it has.
- **How much of a function nphp has**: a name nphp knows is never on the
  list, whatever its arguments.
- **PHP's language itself**: that a file uses `class` or `foreach`, which
  nphp may not run yet, isn't said. [What nphp
  understands](00-overview.md#what-nphp-understands) is.
- **Extensions that php-src doesn't bundle** (`redis`, `imagick`, `apcu`,
  `memcached`): their names are nobody's here, and are not on the lists.

## Where the names come from

`crates/nphp/src/php_name_catalogue.txt` has every function, class,
constant and setting of PHP 8.5.13's core and of all the extensions
php-src bundles, with its extension: also of those a usual build of PHP
lacks, and the names that are only there on Windows (`com_dotnet`,
`sapi_windows_cp_get`). `crates/nphp/write_php_names.py` writes it from
php-src's stub files; `php_name_test` compares it with what PHP 8.5.13
says by reflection.

What nphp has is asked of nphp's own tables, so a function nphp learns
leaves the list by itself: functions in `value_rules.rs`
(`OWN_FUNCTION_ITEMS`), constants in `php_messages.rs` and
`value_rules.rs`, settings in `php_settings.rs`. nphp has no classes yet
and so no table of them: `OWN_CLASS_ITEMS` in `php_name_catalogue.rs` is
empty, and a test there asks nphp's reader about each class of PHP's and
fails when nphp takes one that isn't in it.

## The two reference sites

`comparison/site_check/wordpress.txt` and `laravel.txt` are the lists for
WordPress 7.1.5 and for a Laravel 13 application (laravel/laravel 13.11.0)
with its packages, without those for development. They get shorter with
each epic, and `site_list_test` fails when one is not what `nphp check`
prints. A pull request that brings nphp something they use writes them
again:

```bash
sh comparison/site_check/fetch_sites.sh        # once: into target/sites
sh comparison/site_check/write_site_lists.sh
```

`fetch_sites.sh` fetches both at pinned versions and checks a checksum of
all their files; Laravel's packages are those of
`comparison/site_check/laravel/composer.lock`. It needs `composer`. The
sites are read, never run.

## How it is tested

| Test (`crates/nphp/tests/`) | What it does | Needs |
|---|---|---|
| `site_check_test` | each rule above on a small folder; wrong use; broken files, deep nesting, cut and random files, links | nothing |
| `site_token_test` | the tokens and their lengths against PHP's `token_get_all()`, on php-src's tests and both sites; the files PHP's parser refuses against those `nphp check` can't read | PHP, php-src's tests, the sites |
| `php_name_test` | the catalogue against PHP's reflection | PHP |
| `site_list_test` | the kept lists of the two sites | the sites |
