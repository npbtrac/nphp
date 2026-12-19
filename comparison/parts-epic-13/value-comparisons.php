<?php
// One part of script-epic-13.php alone, in its loop of 1,000,000 turns:
// comparisons of every pair of types, and !, && and ||. The numbers are
// in dev-docs/08-benchmarks.md; comparison/compare_parts.py measures
// them.
$whole_total = 0;
$whole_check = 0;
$float_total = 0.5;
$float_check = 0.5;
$text_same = 0;
$text_check = 0;
$numeric_total = 0.5;
$numeric_check = 0.5;
$compare_count = 0;
$compare_check = 0;
$branch_count = 0;
$branch_check = 0;
$while_total = 0;
$while_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // Comparisons on every pair of types, and !, && and ||.
    $first_value = rand(0, 20);
    $second_value = rand(0, 20) . '';
    $third_value = rand(0, 20) / 2;
    if ($first_value == $second_value) { $compare_count++; }
    if ($first_value != $second_value) { $compare_count++; }
    if ($first_value === $first_value + 0) { $compare_count++; }
    if ($third_value !== $first_value) { $compare_count++; }
    if ($first_value <= $third_value && $second_value >= 'a') { $compare_count++; }
    if ($first_value > $third_value || $second_value < '10') { $compare_count++; }
    if (!($first_value == $second_value) && !null) { $compare_count++; }
    $compare_check = $compare_check + 2 + ($first_value != $third_value) + ($third_value < $first_value || $second_value + 0 < 10) + !($first_value == $second_value);
}
?>

totals
<?php
echo $whole_total, ' ', $whole_check, "\n";
echo $float_total, ' ', $float_check, "\n";
echo $text_same, ' ', $text_check, "\n";
echo $numeric_total, ' ', $numeric_check, "\n";
echo $compare_count, ' ', $compare_check, "\n";
echo $branch_count, ' ', $branch_check, "\n";
echo $while_total, ' ', $while_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
