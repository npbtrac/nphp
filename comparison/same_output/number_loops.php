<?php
// Long runs of whole-number steps in loops, which interpreter mode runs
// in a loop of their own: it must leave it at the right step, with
// nothing done twice or left out, when a value stops being a whole
// number, has no value, or grows too large.
function run_steps($first, $second, $limit)
{
    $sum = 0;
    $count = 0;
    $last = 0;
    for ($i = 0; $i < $limit; $i++) {
        $a = $first + $i;
        $b = $a + $second;
        $c = $b + 7;
        $sum = $sum + $a + $b + $c;
        $d = 5 + $c;
        $count++;
        $last = $d;
        $e = $d - $a;
        $f = $e * 3;
        for ($j = $i; $j < 4; $j++) {
            $count++;
            $sum = $sum + $j;
        }
        if ($e < $f) {
            $count = $count + 2;
        } else {
            $count--;
        }
        $first = $first + 1;
    }
    return $sum . ' ' . $count . ' ' . $last . ' ' . $e . ' ' . $f . ' ' . $first;
}
echo run_steps(1, 2, 9), "\n";
echo run_steps(1.5, 2, 9), "\n";
echo run_steps(1, -2.25, 9), "\n";
echo run_steps('3', 2, 5), "\n";
echo run_steps(true, null, 5), "\n";
echo run_steps(-4, 2, 6.5), "\n";
echo run_steps(PHP_INT_MAX - 12, 2, 9), "\n";
echo run_steps(PHP_INT_MIN, -3, 4), "\n";

// The type changes in the middle of the loop, and back.
$sum = 0;
$step = 1;
$copy = 0;
$number = 0;
for ($i = 0; $i < 12; $i++) {
    $number = $i + 1;
    $copy = $number;
    $sum = $sum + $step;
    $sum = $sum + $copy;
    $number++;
    $number--;
    $copy = $copy + $number + $step + $sum;
    $left = $copy - $sum;
    $right = $left % 5;
    if ($i == 3) {
        $step = '2';
    }
    if ($i == 5) {
        $step = 0.5;
    }
    if ($i == 7) {
        unset($step);
    }
    if ($i == 9) {
        $step = 4;
        $sum = 100;
    }
    echo $i, ' ', $sum, ' ', $copy, ' ', $left, ' ', $right, "\n";
}

// Numbers at the ends of what 64 bits hold, stepped past them.
$up = PHP_INT_MAX - 2;
$down = PHP_INT_MIN + 2;
for ($i = 0; $i < 5; $i++) {
    $a = $i + 1;
    $b = $a + $i;
    $c = $b + $a;
    $d = $c + $b + $a;
    $e = $d;
    $f = $e + 1;
    $g = $f + 1;
    $up++;
    $down--;
    $h = $up + $g;
    echo $up, ' ', $down, ' ', $h, ' ', $d, "\n";
}

// rand(): picked once, whatever the sum that follows does with it.
$text = 'x';
$seen = 0;
for ($i = 0; $i < 300; $i++) {
    $a = rand(3, 3);
    $b = 1 + rand(4, 4);
    $c = $a + rand(5, 5);
    $d = 0.5 + rand(6, 6);
    $e = $d + rand(7, 7);
    $f = rand(-2, 2);
    $g = $f + rand(10, 20);
    $h = $g + $f;
    if ($f < -2 || $f > 2 || $g < 8 || $g > 22 || $h != $g + $f) {
        echo "out of range\n";
    }
    $seen = $seen + $a + $b + $c + $d + $e;
}
echo $seen, "\n";
