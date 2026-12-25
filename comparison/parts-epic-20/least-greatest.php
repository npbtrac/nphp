<?php
// One part of script-epic-20.php alone, in its loop of 1,000,000
// turns: the least and the greatest: min and max. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures
// them.
$extreme_total = 0;
$extreme_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // The least and the greatest of two and of three numbers.
    $first_number = rand(0, 1000);
    $second_number = rand(0, 1000);
    $extreme_total += max($first_number, $second_number) + min($first_number, $second_number);
    $extreme_check += $first_number + $second_number;
    $extreme_total += max($first_number, 500, $second_number);
    $extreme_check += $first_number > 500 || $second_number > 500 ? ($first_number > $second_number ? $first_number : $second_number) : 500;
    $extreme_total += min($first_number / 2, $second_number / 2) * 2;
    $extreme_check += $first_number < $second_number ? $first_number : $second_number;
}
?>

totals
<?php
echo $extreme_total, ' ', $extreme_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
