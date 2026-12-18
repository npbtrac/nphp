<?php
// Whole numbers of every length and sign, and texts of every length up to
// 1,100 bytes, across many fillings of the output buffer.
echo 0, ' ', -0, ' ', PHP_INT_MAX, ' ', PHP_INT_MIN, "\n";
for ($power = 1, $count = 0; $count < 19; $count++) {
    echo $power - 1, ' ', $power, ' ', $power + 1, ' ', -$power, ' ', 1 - $power, ' ', -$power - 1, ' ', $power * 9, "\n";
    $power = $power * 10;
}
for ($power = 1, $count = 0; $count < 63; $count++) {
    echo $power - 1, ' ', $power, ' ', -$power, "\n";
    $power = $power << 1;
}
for ($number = -1200; $number < 1200; $number++) {
    echo $number;
    echo ' ';
}
$text = '';
for ($count = 0; $count < 1100; $count++) {
    echo $text, '|';
    $text = $text . ($count % 10);
}
for ($count = 0; $count < 40000; $count++) {
    echo $count * 7919;
    echo 'ab';
    if ($count < 300) {
        echo $text;
    }
}
