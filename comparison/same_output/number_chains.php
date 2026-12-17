<?php
// Long sums, numbers on the left of an operator, and constants on the
// left of a comparison: the interpreter does each in one step, for every
// type of the variables, and warns in PHP's order.
for ($turn = 0; $turn < 2; $turn++) {
    echo 5 + $missing_a, (0 < $missing_b) ? 'y' : 'n', "\n";
    if (3 > $missing_c) {
        echo "greater\n";
    }
    if (0 == $missing_d) {
        echo "equal\n";
    }
    if (0 === $missing_e) {
        echo "identical\n";
    }
    $text = '7';
    $float = 1.5;
    $nothing = null;
    $yes = true;
    $most = PHP_INT_MAX;
    echo $text + $float + $nothing + $yes + $turn, ' ', $most + $turn + $yes, ' ';
    echo $turn + $most + $yes, ' ', 1 + $most, ' ', $turn + $missing_f + $text, "\n";
    echo $text + $text + $text, ' ', $float + $float + $float, ' ', -0.0 + $float, ' ';
    echo 5 + '5 apples', ' ', '3' + $turn + $turn + $turn + $turn + $turn + $turn + $turn + $turn, "\n";
    for ($count = 3; 0 < $count; $count--) {
        echo 2 <= $count ? $count : '-', 2 >= $count ? 'b' : '-', 2 != $count ? 'c' : '-';
    }
    $word = 'abc';
    $number = NAN;
    echo 0 < $word ? 'less' : 'not', 0 > $word ? 'more' : 'not', 0 < $number ? 'less' : 'not', "\n";
}
for ($turn = 0; $turn < 2; $turn++) {
    echo 5 + $word;
}
