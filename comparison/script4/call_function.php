<?php
// Script 4: the work of Script 3, done by functions that a loop calls ten million times.
// Some of its names are only known while the script runs.
function check_even($loop_value) {
    return $loop_value % 2 == 0;
}
function add_scaled($float_total, $loop_value) {
    $scaled_value = $loop_value / SCALE_DIVISOR;
    return $float_total + $scaled_value;
}
function make_label($loop_value) {
    return 'n' . $loop_value;
}
function show_totals($even_count, $float_total, $last_label) {
    $label_name = 'last_label';
    eval('eval(\'echo $even_count, " ", $float_total, " ", $$label_name, "\n";\');');
}
define('SCALE_' . 'DIVISOR', 8);
$label_function = 'make_label';
$even_count = 0;
$float_total = 0.5;
$last_label = '';
for ($loop_index = 0; $loop_index < 10000000; $loop_index++) {
    $loop_value = $loop_index % 100;
    if (check_even($loop_value)) {
        $float_total = add_scaled($float_total, $loop_value);
        $even_count++;
    } elseif ($loop_value < 10) {
        $loop_value = $label_function($loop_value);
        $last_label = $loop_value;
    }
}
show_totals($even_count, $float_total, $last_label);
