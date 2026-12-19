<?php
// One part of script-epic-13.php alone, in its loop of 1,000,000 turns:
// while of random length, one that never runs, one counting down. The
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
    // while: random length, one that never runs, one counting down.
    $while_index = rand(0, 6);
    $while_end = rand(0, 6);
    $while_check = $while_check + ($while_end - $while_index) * ($while_end > $while_index);
    while ($while_index < $while_end) {
        $while_total++;
        $while_index++;
    }
    $while_down = rand(1, 4);
    $while_check = $while_check + $while_down;
    while ($while_down > 0) {
        $while_total++;
        $while_down--;
    }
    while (false) {
        $while_total = $while_total + 1000;
    }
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
