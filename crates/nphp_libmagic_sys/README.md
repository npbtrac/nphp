# nphp_libmagic_sys

libmagic as PHP 8.5.13 bundles it: `fileinfo/libmagic/` and
`fileinfo/data_file.c` are php-src's `ext/fileinfo/libmagic/` (file 5.46
with php-src's changes) and the compiled magic database, taken from the
PHP 8.5.13 source release (`php-8.5.13.tar.xz`, the `/usr/src/php.tar.xz`
of the `php:8.5.13-cli-trixie` image), with libmagic's `LICENSE`,
php-src's `LICENSE` (`PHP_LICENSE`) and `ext/fileinfo/CREDITS`.

php-src's libmagic calls PHP's API; `shim/` gives it that API (see
`shim/php.h`): `php.h` and `php_libmagic.h` take the place of php-src's,
and `php_shim.c` holds `convert_libmagic_pattern()` (from php-src's
`php_libmagic.c`), memory, `zend_string`, PCRE on the bundled PCRE2, and
the streams, which call back into nphp's fileinfo extension.

One change to the vendored sources: `softmagic.c`'s `FILE_REGEX` test
calls `nphp_pcre_match_first()` where php-src calls
`php_pcre_match_impl()` and reads the match from PHP arrays.

To update, replace `fileinfo/` with the same files of a newer PHP
release, apply the `softmagic.c` change again, and check `shim/` against
the PHP API the new libmagic calls.
