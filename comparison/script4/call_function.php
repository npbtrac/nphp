<?php
// Script 4: the work of Script 3, done by functions that a loop calls ten million times.
// Some of its names are only known while the script runs, and it checks
// where it is (__FILE__ and __DIR__) in every 100th turn, where it also
// reads a variable that has no value with @, which hides PHP's warning.
// An error handler takes those warnings, and the loop counts them; a
// function for the end prints the count. At its end it gives a notice
// of its own, which the handler leaves to PHP, which prints it with its
// file and line. It turns on PHP's messages at its start, sets a memory
// limit of 16 MB, reads it in every 100th turn, and at its end prints
// whether its peak of memory stayed under 8 MB. It runs under a time
// limit of 30 seconds, set at its start.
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
function take_warning($error_level, $error_message) {
    return $error_level == E_WARNING;
}
function print_count($warning_count) {
    echo 'warnings: ', $warning_count, "\n";
}
set_time_limit(30);
ini_set('display_errors', '1');
ini_set('memory_limit', '16M');
set_error_handler('take_warning');
define('SCALE_' . 'DIVISOR', 8);
$label_function = 'make_label';
$even_count = 0;
$float_total = 0.5;
$last_label = '';
$place_count = 0;
$warning_count = 0;
$memory_limit = '';
for ($loop_index = 0; $loop_index < 10000000; $loop_index++) {
    $loop_value = $loop_index % 100;
    if (check_even($loop_value)) {
        $float_total = add_scaled($float_total, $loop_value);
        $even_count++;
    } elseif ($loop_value < 10) {
        if ($loop_value == 1) {
            if (__FILE__ === __DIR__ . '/call_function.php') {
                $place_count++;
            }
            $memory_limit = ini_get('memory_limit');
            $hidden_value = @$missing_value;
            $warning_count++;
        }
        $loop_value = $label_function($loop_value);
        $last_label = $loop_value;
    }
}
show_totals($even_count, $float_total, $last_label);
echo $place_count, ' ', $memory_limit, "\n";
if (memory_get_peak_usage() < 8 * 1024 * 1024) {
    echo "peak under 8 MB\n";
} else {
    echo "peak over 8 MB\n";
}
register_shutdown_function('print_count', $warning_count);
trigger_error('done', E_USER_NOTICE);
