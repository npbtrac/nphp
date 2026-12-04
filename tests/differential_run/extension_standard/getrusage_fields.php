<?php
// getrusage() returns the same keys, in the same order, as php, and its
// times are integers that only move forward.
foreach ([0, 1, 7] as $usage_mode) {
    $usage_items = getrusage($usage_mode);
    echo implode(',', array_keys($usage_items)), "\n";
    foreach ($usage_items as $usage_value) {
        if (!is_int($usage_value) || $usage_value < 0) {
            echo "bad value\n";
        }
    }
}
$first_usage = getrusage();
for ($loop_index = 0, $loop_total = 0; $loop_index < 200000; $loop_index++) {
    $loop_total += $loop_index;
}
$second_usage = getrusage();
$read_micro_time = fn (array $usage_items): int
    => $usage_items['ru_utime.tv_sec'] * 1000000 + $usage_items['ru_utime.tv_usec'];
var_dump($read_micro_time($second_usage) >= $read_micro_time($first_usage));
var_dump(getrusage()['ru_maxrss'] > 0);
