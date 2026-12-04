<?php
// PHP 8 skips the `#!` first line of an included file, as Composer's
// bin proxies rely on, so `declare(strict_types=1)` may follow it; only
// that one line is skipped, and the line numbers stay the file's.
var_dump(include __DIR__ . '/included/shebang_script.inc');
var_dump(add_strict_numbers(2, 3));
var_dump(include __DIR__ . '/included/shebang_text.inc');
