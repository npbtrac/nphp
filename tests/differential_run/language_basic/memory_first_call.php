<?php
// The engine's per-function lookup caches (php-src's run-time cache) are
// made at a function's first call; like php-src's, they don't show in
// memory_get_usage(). php-src's curl bug45161.phpt measures a loop whose
// first pass makes the first calls of several functions and expects at
// most 1 KB more: with the caches counted, the cache table's growth could
// land in that pass. Exact byte counts differ between engines (values
// are laid out differently), so only the bound is printed.
function first_user_function() { return 1; }
class SampleCounter {
    public function bumpValue(int $value): int { return $value + 1; }
}
$counter = new SampleCounter();
// Many functions, so the cache table grows while they are first called.
for ($index = 0; $index < 200; $index++) {
    eval("function generated_function_$index() { return $index; }");
}

$start = memory_get_usage() + 1024;
for ($pass = 0; $pass < 3; $pass++) {
    first_user_function();
    $counter->bumpValue($pass);
    abs(-$pass);
    intdiv($pass + 4, 2);
    max($pass, 2);
    min($pass, 2);
    strrev('ab');
    ucfirst('ab');
    for ($index = 0; $index < 200; $index++) {
        ("generated_function_$index")();
    }
}
var_dump($start >= memory_get_usage());
