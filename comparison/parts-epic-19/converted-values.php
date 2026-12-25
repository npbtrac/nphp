<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// values that have to be converted to the type of a parameter or of a
// returned value. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$converted_total = 0;
$converted_check = 0;
$converted_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $given_number = rand(-1000, 1000);
    $number_text = '' . $given_number;
    $converted_total = $converted_total + add_whole($number_text) + round_down($given_number / 1);
    $converted_check = $converted_check + $given_number * 2 + 5;
    if (halve_number($given_number) === $given_number * 0.5) { $converted_count++; }
    if (label_number($given_number) === $number_text) { $converted_count++; }
}
echo $converted_total === $converted_check ? 'same' : 'different', ' ', $converted_count, "\n";

function add_whole(int $given_number) {
    return $given_number + 5;
}
function round_down($given_number): int {
    return $given_number * 1.0;
}
function halve_number(float $given_number) {
    return $given_number / 2;
}
function label_number(string $given_label) {
    return $given_label;
}
