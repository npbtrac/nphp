<?php
// One part of script-epic-12.php alone, in its loop of 1,000,000 turns:
// ++ on a random number. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$plus_total = 0;
$plus_check = 0;
$step_total = 0;
$step_check = 0;
$loop_total = 0;
$loop_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // ++ on a random number, below zero and above.
    $stepped_number = rand(-5, 5);
    $step_check = $step_check + $stepped_number + 3;
    $stepped_number++;
    $stepped_number++;
    $stepped_number++;
    $step_total = $step_total + $stepped_number;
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
