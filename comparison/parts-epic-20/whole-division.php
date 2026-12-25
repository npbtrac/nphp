<?php
// One part of script-epic-20.php alone, in its loop of 1,000,000
// turns: whole division and absolute numbers: intdiv and abs. The
// numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$division_total = 0;
$division_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // Whole division and absolute numbers, worked out again with % and
    // a comparison.
    $division_number = rand(-1000000, 1000000);
    $division_part = rand(1, 999);
    $division_total += intdiv($division_number, $division_part) * $division_part + $division_number % $division_part;
    $division_check += $division_number;
    $division_total += abs($division_number);
    $division_check += $division_number < 0 ? -$division_number : $division_number;
}
?>

totals
<?php
echo $division_total, ' ', $division_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
