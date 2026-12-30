<?php
// More than eight places with `rand` of two numbers written in the
// script, which then share one routine in compiler mode: without a seed
// every number is in its range, and each range gives all it has. The
// functions that take a seed are in `many_seeded_places.php`.
$outside_count = 0;
$seen_low = 0;
$seen_high = 0;
$number_total = 0;
for ($turn_index = 0; $turn_index < 20000; $turn_index++) {
    $first_number = rand(0, 3);
    $second_number = rand(3, 0);
    $third_number = rand(-5, 5);
    $fourth_number = rand(7, 7);
    $fifth_number = rand(1000000000000, 1000000000009);
    $sixth_number = rand(-9000000000000000000, 9000000000000000000);
    $seventh_number = rand(PHP_INT_MIN, PHP_INT_MAX);
    $eighth_number = rand(PHP_INT_MAX - 1, PHP_INT_MAX);
    $ninth_number = rand(PHP_INT_MIN, PHP_INT_MIN + 2);
    $tenth_number = rand(1, 100);
    if ($first_number < 0 || $first_number > 3 || $second_number < 0 || $second_number > 3) {
        $outside_count++;
    }
    if ($third_number < -5 || $third_number > 5 || $fourth_number !== 7) {
        $outside_count++;
    }
    if ($fifth_number < 1000000000000 || $fifth_number > 1000000000009) {
        $outside_count++;
    }
    if ($sixth_number < -9000000000000000000 || $sixth_number > 9000000000000000000) {
        $outside_count++;
    }
    if (!is_int($seventh_number) || $eighth_number < PHP_INT_MAX - 1) {
        $outside_count++;
    }
    if ($ninth_number > PHP_INT_MIN + 2 || $tenth_number < 1 || $tenth_number > 100) {
        $outside_count++;
    }
    if ($third_number === -5) {
        $seen_low = 1;
    }
    if ($third_number === 5) {
        $seen_high = 1;
    }
    $number_total += $tenth_number;
}
echo $outside_count, ' ', $seen_low, ' ', $seen_high, "\n";
// The middle of 1 to 100 is 50.5: 20,000 of them are far from it only
// when the numbers are not spread evenly.
echo $number_total > 970000 && $number_total < 1050000 ? 'even' : $number_total, "\n";
