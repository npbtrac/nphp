<?php
// Epic 16, story 5: the memory limit, as `php -n` has it: the limits
// ini_set refuses below the memory a script holds, with PHP's warnings,
// and memory_get_usage, memory_get_peak_usage and
// memory_reset_peak_usage, whose numbers are nphp's own: the script
// prints only what it compares, and the whole pieces of 2 MiB PHP gives
// with true. No script here passes its limit: tests/memory_limit_test.rs
// checks that.
function try_limit($limit_value) {
    $old_value = ini_set('memory_limit', $limit_value);
    if ($old_value === false) {
        echo 'false';
    } else {
        echo $old_value;
    }
    echo ' -> ', ini_get('memory_limit'), "\n";
}
try_limit('0');
try_limit('-5');
try_limit('9999999999999G');
try_limit('3m');
try_limit('');
try_limit('abc');
try_limit('2097151');
try_limit('2097152');
try_limit('-1');
try_limit('1k');
try_limit('16M');
echo memory_get_usage(true), ' ', memory_get_peak_usage(true), "\n";
if (memory_get_usage() > 0) {
    echo "usage counts\n";
}
if (memory_get_usage(null) <= memory_get_peak_usage()) {
    echo "peak holds\n";
}
$big_text = 'x';
for ($i = 0; $i < 22; $i++) {
    $big_text = $big_text . $big_text;
}
if (memory_get_usage(true) > 2 * 1024 * 1024) {
    echo "strings count\n";
}
$big_text = '';
if (memory_get_peak_usage(true) > memory_get_usage(true)) {
    echo "peak stays\n";
}
if (memory_reset_peak_usage() === null) {
    echo "reset gives null\n";
}
if (memory_get_peak_usage(true) == memory_get_usage(true)) {
    echo "peak starts again\n";
}
if (memory_get_peak_usage('yes') == memory_get_usage(1.5)) {
    echo "true in other types\n";
}
