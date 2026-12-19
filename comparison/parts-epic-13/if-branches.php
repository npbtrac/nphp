<?php
// One part of script-epic-13.php alone, in its loop of 1,000,000 turns:
// if, elseif, else if and else, with any value as a condition. The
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
    // if, elseif, else if and else; any value as a condition.
    $branch_value = rand(0, 5);
    if ($branch_value == 0) {
        $branch_count = $branch_count + 1;
    } elseif ($branch_value == 1) {
        $branch_count = $branch_count + 2;
    } else if ('0' . $branch_value == '02') {
        $branch_count = $branch_count + 3;
    } else {
        $branch_count = $branch_count + 4;
    }
    $branch_check = $branch_check + $branch_value + 1 - ($branch_value > 3) * ($branch_value - 3);
    if ($branch_value % 2) { $branch_count++; $branch_check++; }
    if ('') { $branch_count = $branch_count + 1000; }
    if (0.0 || '0' || null || false) { $branch_count = $branch_count + 1000; }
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
