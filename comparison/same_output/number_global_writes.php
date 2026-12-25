<?php
// Functions that write the script's variables through $GLOBALS while its
// loops work on numbers: what a compiled program knows of a variable's
// type ends where such a call, or a warning's handler, may change it.
$some_total = 0;
$some_number = rand(4, 4);
$some_float = 2.5;
$other_number = 10;

function make_float() { $GLOBALS['some_number'] = $GLOBALS['some_number'] + 0.5; return 1; }
function make_text($given_number) { $GLOBALS['some_float'] = 'text ' . $given_number; return $given_number; }
function make_array() { $GLOBALS['other_number'] = [1, 2]; }
function remove_number() { unset($GLOBALS['other_number']); return 3; }
function step_number() { return $GLOBALS['some_total']++; }

for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $some_number = rand(4, 4);
    echo abs($some_number), ' ', make_float(), ' ', abs($some_number), ' ', floor($some_number), "\n";
    $some_number = 7;
    $some_sum = $some_number + make_float() + $some_number;
    echo $some_sum, ' ', sqrt($some_number * $some_number), ' ', max($some_number, 7), "\n";
    $some_float = sqrt(16);
    echo $some_float, ' ', make_text($turn_index), ' ', $some_float, "\n";
    $some_float = 1.5;
    echo $some_float * 2 + make_text(5), ' ', $some_float, "\n";
    step_number();
    $some_total = $some_total + step_number() + abs(-3);
    echo $some_total, ' ', intdiv($some_total, 2), "\n";
}
$other_number = 10;
echo min($other_number, 20), ' ';
make_array();
echo max($other_number), ' ', count($other_number), "\n";
$other_number = 12;
echo round($other_number + 0.5) + remove_number(), ' ', $other_number ?? 'gone', "\n";

// The handler of a warning writes them too.
set_error_handler('keep_message');
function keep_message(int $error_level, string $error_text): bool {
    $GLOBALS['some_number'] = 'changed';
    $GLOBALS['some_float'] = -2.5;
    echo '<', $error_text, ">\n";
    return true;
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $some_number = 5;
    $some_float = 8;
    echo $some_number + 1, $missing_name, ' ', $some_number, ' ', abs($some_float), "\n";
    $some_number = $turn_index;
    $some_value = $some_number . $missing_name . $some_number;
    echo $some_value, ' ', $some_number, ' ', floor($some_float), "\n";
}
