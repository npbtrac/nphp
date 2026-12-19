<?php
// One part of script-epic-12.php alone, in its loop of 1,000,000 turns:
// echo of numbers, and text outside the tags. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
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
    $very_large = $large_number + rand(0, 1000000000000);
    $long_sum = $small_number + $large_number + $negative_number + $copied_number + $same_number + rand(1, 9);
    $turn_count++;
    // echo, and text outside the tags.
    echo $any_number;
    echo $very_large + $long_sum;
    ?> text between the tags
<?php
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
