<?php
// Everything epic 12 built, in a loop of 1,000,000 turns. Every number
// comes from rand(), so no turn can use what another worked out. Totals
// that must be the same are counted in two ways and printed in pairs.
$plus_total = 0;
$plus_check = 0;
$step_total = 0;
$step_check = 0;
$loop_total = 0;
$loop_check = 0;
$part_total = 0;
$part_count = 0;
$include_total = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    // rand() and =: small, large, negative, one possible value.
    $small_number = rand(1, 10);
    $large_number = rand(0, 1000000000000);
    $negative_number = rand(-1000000, -1);
    $any_number = rand(-1000000, 1000000);
    $same_number = rand(7, 7);
    $copied_number = $any_number;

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

    // ++ on a random number, below zero and above.
    $stepped_number = rand(-5, 5);
    $step_check = $step_check + $stepped_number + 3;
    $stepped_number++;
    $stepped_number++;
    $stepped_number++;
    $step_total = $step_total + $stepped_number;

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

    // echo, and text outside the tags.
    echo $any_number;
    echo $very_large + $long_sum;
    ?> text between the tags
<?php
    // include: a file that prints, one that only counts, one with no code.
    $shown_number = rand(1, 100) + rand(1, 100);
    echo include('parts-epic-12/view.php');
    $include_total = $include_total + include('parts-epic-12/add.php');
    include('parts-epic-12/text.php');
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
echo $part_count;
?> <?php
echo $include_total;
