<?php
// Loops that work with whole numbers until something in them doesn't. A
// compiled program runs such a loop in a copy without type checks, and
// must leave it at the right place, with the right values, each time a
// number grows too large, a variable gets another type or loses its
// value, or an included file or a function changes one.
function count_changes($start, $limit)
{
    $sum = $start;
    for ($i = 0; $i < $limit; $i++) {
        $sum = $sum + $i * 3 - 1;
        if ($sum % 7 === 3) {
            $sum += 2;
        }
    }
    return $sum;
}
echo count_changes(0, 50), ' ', count_changes(1.5, 5), ' ', count_changes('4', 5), ' ';
echo count_changes(PHP_INT_MAX - 20, 12), ' ', count_changes(PHP_INT_MIN, 3), ' ', count_changes(0, '9'), "\n";

// Too large, on the way up, on the way down and by a product.
$up = PHP_INT_MAX - 3;
$down = PHP_INT_MIN + 3;
$product = 3;
for ($i = 0; $i < 6; $i++) {
    $up++;
    $down--;
    $product = $product * 5000000;
    $copy = $up;
    echo $copy, ' ', $down, ' ', $product, ' ', $i - $down, "\n";
}

// The variable changes type in the loop, and back.
$total = 0;
for ($i = 0; $i < 12; $i++) {
    $total = $total + $i;
    if ($i == 3) {
        $total = $total / 4;
    }
    if ($i == 5) {
        $total = (int)$total;
    }
    if ($i == 7) {
        $total = "$total";
    }
    if ($i == 9) {
        unset($total);
    }
    echo $total ?? 'none', ' ';
}
echo "\n";

// Loops in loops, left and gone on with early, with values used before
// and after the step.
$sum = 0;
$i = 0;
while (true) {
    $i = $i + 1;
    for ($j = 10; 0 < $j; $j--) {
        if ($j == $i) {
            continue;
        }
        $sum = $sum + $j - $i++;
        if ($sum > 40 || $i > 60) {
            break;
        }
    }
    do {
        $sum = ($sum & 1023) ^ 5 | 1;
        $sum = $sum - ($i <=> 20);
        $j++;
    } while ($j < 4);
    if ($i > 70) {
        break;
    }
    echo $i, ':', $sum, ' ';
}
echo $i, ' ', $j, ' ', $sum, "\n";

// An included file writes the loop's variables.
$whole_number = 1;
for ($i = 0; $i < 6; $i++) {
    $whole_number = $whole_number + $i;
    $given = include 'whole_loops_part.inc';
    $whole_number = $whole_number + $given;
    echo $whole_number, ' ';
}
echo "\n";

// eval, and a variable found by its name, write them too.
$sum = 5;
for ($i = 0; $i < 5; $i++) {
    $sum = $sum + $i + 1;
    eval('if ($i == 2) { $sum = "8"; }');
    $name = $i == 3 ? 'sum' : 'other';
    $$name = 2.5;
    $sum = $sum + $i;
    echo $sum, ' ';
}
echo "\n";

// The step's value given to the variable itself.
$number = 5;
$number = $number++;
$float = 1.5;
$float = $float--;
$text = 'az';
$text = $text++;
$missing = $missing++;
echo $number, ' ', $float, ' ', $text, ' ', $missing === null ? 'null' : 'other', "\n";

// % by 0 stops the loop, at its line.
for ($i = 3; $i > -3; $i--) {
    echo 10 % $i, ' ';
}
