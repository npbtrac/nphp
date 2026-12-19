<?php
// One part of script-epic-12.php alone, in its loop of 1,000,000 turns:
// + with zero, each sign, variables, written numbers and several in a
// row. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$plus_total = 0;
$plus_check = 0;
$step_total = 0;
$step_check = 0;
$loop_total = 0;
$loop_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    // Values the other parts give it in the whole script.
    $small_number = rand(1, 10);
    $large_number = rand(0, 1000000000000);
    $negative_number = rand(-1000000, -1);
    $any_number = rand(-1000000, 1000000);
    $same_number = rand(7, 7);
    $copied_number = $any_number;
    $turn_count++;
    // +: zero, each sign, variables, written numbers, several in a row.
    $zero_left = 0 + rand(0, 1000000);
    $zero_right = rand(0, 1000000) + 0;
    $mixed_signs = rand(-1000000, -1) + rand(0, 1000000);
    $both_negative = rand(-1000000, -1) + rand(-1000000, -1);
    $both_positive = rand(0, 1000000) + rand(0, 1000000);
    $two_variables = $small_number + $negative_number;
    $number_right = $any_number + 12345;
    $number_left = 12345 + $any_number;
    $very_large = $large_number + rand(0, 1000000000000);
    $long_sum = $small_number + $large_number + $negative_number + $copied_number + $same_number + rand(1, 9);
    $plus_total = $plus_total + $zero_left + $zero_right + $mixed_signs + $both_negative + $both_positive;
    $plus_total = $plus_total + $two_variables + $number_right + $number_left;
    $plus_check = $plus_check + $number_left + $number_right + $two_variables;
    $plus_check = $both_positive + $both_negative + $mixed_signs + $zero_right + $zero_left + $plus_check;
}
?>

totals
<?php
echo $plus_total;
?> <?php
echo $plus_check;
?>

<?php
echo $step_total;
?> <?php
echo $step_check;
?>

<?php
echo $loop_total;
?> <?php
echo $loop_check;
?>

<?php
echo $turn_count;
?> <?php
echo $turn_index;
