<?php
// One part of script-epic-13.php alone, in its loop of 1,000,000 turns:
// strings that are numbers, and true, false and null as numbers. The
// numbers are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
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
    // Strings that are numbers, and true, false and null as numbers.
    $numeric_text = '' . rand(0, 1000);
    $numeric_sum = $numeric_text + 1 + ' 2.5' + true + false + null;
    $numeric_total = $numeric_total + $numeric_sum;
    $numeric_check = $numeric_check + $numeric_text + 4.5;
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
