<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// calls to functions declared inside if (!function_exists(...)) and
// inside another function. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$polyfill_total = 0;
$polyfill_check = 0;
if (!function_exists('scale_number')) {
    function scale_number($given_number, $scale_factor) {
        return $given_number * $scale_factor;
    }
}
function declare_helpers() {
    function shift_number($given_number, $shift_size) {
        return $given_number + $shift_size;
    }
}
declare_helpers();
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $given_number = rand(-1000, 1000);
    $scale_factor = rand(1, 9);
    $polyfill_total = $polyfill_total + scale_number($given_number, $scale_factor)
        + shift_number($given_number, $scale_factor);
    $polyfill_check = $polyfill_check + $given_number * ($scale_factor + 1) + $scale_factor;
}
echo $polyfill_total === $polyfill_check ? 'same' : 'different', "\n";
