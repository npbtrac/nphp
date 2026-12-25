<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// calls to functions whose results have types, void with them. The
// numbers are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
$returned_total = 0;
$returned_check = 0;
$returned_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $given_number = rand(-1000, 1000);
    $returned_total = $returned_total + double_number($given_number);
    $returned_check = $returned_check + $given_number * 2;
    if (is_above($given_number, 0) === $given_number > 0) { $returned_count++; }
    if (find_label($given_number) === ($given_number < 0 ? null : 'n' . $given_number)) { $returned_count++; }
    if (skip_number($given_number) === null) { $returned_count++; }
}
echo $returned_total === $returned_check ? 'same' : 'different', ' ', $returned_count, "\n";

function double_number($given_number): int {
    return $given_number * 2;
}
function is_above($given_number, $least_number): bool {
    return $given_number > $least_number;
}
function find_label($given_number): ?string {
    if ($given_number < 0) { return null; }
    return 'n' . $given_number;
}
function skip_number($given_number): void {
    if ($given_number > 0) { return; }
    $given_number++;
}
