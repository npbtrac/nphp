<?php
// Every step the fast loop for whole numbers knows, with values it works
// on and values it must leave to the others: both signs, numbers past 32
// bits, division by zero, results too large, true and false, and a
// variable whose type changes while the loop runs.
$divisors = 0;
for ($i = 0; $i < 48; $i++) {
    $left = ($i - 24) * 1234567891;
    $right = $i % 9 - 4;
    $small = $i - 24;
    $total = $left + $right;
    $total = $total - $small;
    $remainder = 'none';
    $quotient = 'none';
    if ($right != 0) {
        $remainder = $left % $right;
        $quotient = $left / $right;
        $divisors = $divisors + $right;
    }
    $small_rest = $small % 5;
    $small_part = $small / 4;
    $is_less = $left < $right;
    $is_same = $small == $right;
    $is_more = $small >= $right;
    $sum = $is_less + $small;
    $product = $is_more * $left;
    $difference = $is_same - $right;
    $both = $is_less + $is_more;
    echo $total, ' ', $remainder, ' ', $quotient, ' ', $small_rest, ' ', $small_part, ' ';
    echo $sum, ' ', $product, ' ', $difference, ' ', $both, ' ', $is_less ? 'y' : 'n', $is_same ? 'y' : 'n', "\n";
}
echo $divisors, "\n";

// The largest and the smallest numbers.
$largest = PHP_INT_MAX;
$smallest = PHP_INT_MIN;
for ($i = 0; $i < 6; $i++) {
    $one = $i - 3;
    $rest = 0;
    $part = 0;
    if ($one != 0) {
        $rest = $smallest % $one;
        $part = $smallest / $one;
        $large_rest = $largest % $one;
        $large_part = $largest / $one;
        echo $rest, ' ', $part, ' ', $large_rest, ' ', $large_part, ' ';
    }
    $is_large = $largest > $one;
    $over = $largest + $is_large;
    $under = $smallest - $is_large;
    echo $over, ' ', $under, ' ', $is_large * $largest, "\n";
}

// Exact and inexact divisions, near and past 32 bits.
$base = 4294967290;
for ($i = 1; $i < 13; $i++) {
    $value = $base + $i;
    $half = $value / 2;
    $negative = 0 - $value;
    $third = $negative / 3;
    $rest = $negative % 7;
    $whole = $value % 65536;
    $huge = $value * $value;
    echo $half, ' ', $third, ' ', $rest, ' ', $whole, ' ', $huge, "\n";
}

// A variable that becomes a float, a string, null and a number again.
$changing = 7;
$kept = 0;
for ($i = 1; $i < 15; $i++) {
    $quotient = $changing / 2;
    $rest = $changing % 4;
    $is_big = $changing > $i;
    $kept = $kept + $rest;
    $kept = $kept + $is_big;
    echo $quotient, ' ', $rest, ' ', $kept, ' ', $is_big ? 'big' : 'small', "\n";
    if ($i == 3) {
        $changing = 9.5;
    }
    if ($i == 5) {
        $changing = '12';
    }
    if ($i == 8) {
        $changing = null;
    }
    if ($i == 11) {
        $changing = -21;
    }
}

// Stopped by a division by zero.
for ($i = 6; $i > -3; $i--) {
    $value = 100 / $i;
    $rest = 100 % $i;
    echo $value, ' ', $rest, "\n";
}
