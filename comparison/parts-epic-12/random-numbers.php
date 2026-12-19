<?php
// One part of script-epic-12.php alone, in its loop of 1,000,000 turns:
// rand() and = on small, large, negative and fixed ranges. The numbers
// are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
$plus_total = 0;
$plus_check = 0;
$step_total = 0;
$step_check = 0;
$loop_total = 0;
$loop_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // rand() and =: small, large, negative, one possible value.
    $small_number = rand(1, 10);
    $large_number = rand(0, 1000000000000);
    $negative_number = rand(-1000000, -1);
    $any_number = rand(-1000000, 1000000);
    $same_number = rand(7, 7);
    $copied_number = $any_number;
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
