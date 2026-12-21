<?php
// A comparison's result added to, taken from or multiplied with a number,
// as PHP does it: true counts 1 and false 0, also with floats and in loops.
function count_matches($limit)
{
    $match_count = 0;
    $float_total = 0.5;
    for ($i = 0; $i < $limit; $i++) {
        $match_count = $match_count + ($i % 3 == 0);
        $match_count = $match_count - ($i % 5 === 1);
        $match_count = ($i > 4) * 2 + $match_count;
        $float_total = $float_total + ($i % 2 != 0);
        $float_total = ($i < 3) * $float_total + $float_total;
        $is_even = !($i % 2);
        $match_count = $match_count + $is_even * 3;
    }
    return $match_count . ' ' . $float_total;
}
echo count_matches(10), ' ', count_matches(0), ' ', count_matches(97), "\n";
$always_true = true;
$always_false = false;
echo $always_true + 1, ' ', $always_false - 1, ' ', $always_true * 2.5, ' ', PHP_INT_MAX + $always_true, "\n";
