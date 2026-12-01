# The standard library

Roadmap step 3 ([issue #5](https://github.com/npbtrac/nphp/issues/5)): enough
of PHP's built-in functions and classes for Composer and PHPUnit to run,
and an `nphp` command that works wherever a tool expects `php`.

## What to write first: the census

PHP has thousands of built-in functions and classes, and the applications
use a fraction of them. `tools/census_builtin.php` counts the ones they
use, so they are written in that order:

```sh
php8.5 tools/census_builtin.php --nphp target/debug/nphp
```

It reads the corpus (see [00-overview.md](00-overview.md#real-world-corpus)):
WordPress, Laravel's `vendor/` without PHPUnit, PHPUnit, and Composer (the
`composer` phar on `PATH`). It tokenizes every file with PHP's own lexer,
resolves names as PHP does (`use` imports, namespaces, and the global
fallback that functions have and classes don't), and counts each built-in
function that is called and each built-in class that is created, extended,
implemented, caught, checked with `instanceof` or named in a type.

The report, [builtin_census.txt](builtin_census.txt), has one section per
project. Each lists what that project uses and the projects before it
don't, most used first, with the extension each name belongs to. With
`--nphp`, every name is also checked with `function_exists()` and
`class_exists()` under nphp and marked `done` or `missing`.

Run it again after adding functions, and commit the new report with them.
