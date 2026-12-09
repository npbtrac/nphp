<?php
// Script 3: one variable holds a whole number, then a float or a string.
$even_count = 0;
$float_total = 0.5;
$last_label = '';
$loop_index = 0;
while ($loop_index < 10000000) {
    $loop_value = $loop_index % 100;
    if ($loop_value % 2 == 0) {
        $loop_value = $loop_value / 8;
        $float_total = $float_total + $loop_value;
        $even_count++;
    } elseif ($loop_value < 10) {
        $loop_value = 'n' . $loop_value;
        $last_label = $loop_value;
    }
    $loop_index++;
}
echo $even_count, ' ', $float_total, ' ', $last_label, "\n";
