<?php
// One part of script-epic-13.php alone, in its loop of 1,000,000 turns:
// echo with four values. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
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
    // Values the other parts give it in the whole script.
    $left_number = rand(-1000000, 1000000);
    $right_number = rand(1, 1000);
    $product = $left_number * $right_number;
    $eighths = rand(-8000, 8000) / 8;
    $too_large = 9223372036854775807 + rand(1, 9);
    $number_text = 'n' . rand(0, 999);
    $turn_count++;
    // echo with several values.
    echo $number_text, ' ', $eighths, ' ', $product, ' ', $too_large, "\n";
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
