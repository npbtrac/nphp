<?php
// One part of script-epic-12.php alone, in its loop of 1,000,000 turns:
// for and < with random starts and ends, a loop that never runs, one in
// another. The numbers are in dev-docs/08-benchmarks.md;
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
    $negative_number = rand(-1000000, -1);
    $turn_count++;
    // for and <: random starts and ends, a loop that never runs, one in
    // another, and a limit worked out again in every turn.
    $end_number = rand(1, 8);
    for ($inner_index = 0; $inner_index < $end_number; $inner_index++) {
        $loop_total++;
    }
    $loop_check = $loop_check + $end_number;
    for ($inner_index = rand(5, 9); $inner_index < rand(0, 5); $inner_index++) {
        $loop_total = $loop_total + 1000000;
    }
    for ($outer_index = rand(-2, 0); $outer_index < 1; $outer_index++) {
        for ($inner_index = $outer_index; $inner_index < 2; $inner_index++) {
            $step_total++;
            $step_check++;
        }
    }
    for ($inner_index = rand(0, 3); $inner_index < $small_number + 1; $inner_index++) {
    }
    for ($inner_index = rand(1, 4); 0 < $inner_index; $inner_index = $inner_index + -1) {
        $step_total = $step_total + $inner_index;
        $step_check = $inner_index + $step_check;
    }
    for ($inner_index = -3; $inner_index + rand(0, 2) < $negative_number + 1000; $inner_index = $inner_index + 100) {
        $loop_total++;
        $loop_check++;
    }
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
