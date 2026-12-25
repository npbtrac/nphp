<?php
// declare(strict_types=1) in some of a script's files (epic 19, story 2):
// the values of a call follow the file of the call, a returned value the
// file of the function.
declare(strict_types=1);

include 'typed_returns_1.inc';
include 'strict_types_loose.inc';
include 'strict_types_strict.inc';

function add_strict(int $first_value, float $second_value): float { return $first_value + $second_value; }
function give_half(float $given_value): float { return $given_value / 2; }
function give_whole(int $given_value): float { return $given_value; }

for ($turn_index = 0; $turn_index < 2; $turn_index++) {
    $some_number = rand(3, 3) + $turn_index;
    echo describe_value(add_strict($some_number, 1)), "\n";
    echo describe_value(add_strict($some_number, 1.5)), "\n";
    echo describe_value(give_half($some_number)), "\n";
    echo describe_value(give_whole($some_number)), "\n";
    // This file's calls are strict, that file's returned values are not.
    echo describe_value(return_loosely($some_number + 0.0)), "\n";
    echo describe_value(return_loosely('' . $some_number)), "\n";
    // That file's calls are not strict, even of this file's functions.
    echo describe_value(call_loosely('' . $some_number)), "\n";
    echo describe_value(call_loosely_by_name('add_strict', $some_number)), "\n";
    echo describe_value(return_strictly($some_number)), "\n";
    // nphp's own functions, with values of the right types.
    echo describe_value(rand($some_number, $some_number)), "\n";
    echo describe_value(function_exists('add_strict')), "\n";
    echo describe_value(call_user_func('add_strict', $some_number, 2)), "\n";
    echo describe_value(draw_loosely('' . $some_number)), "\n";
    echo describe_value(ini_set('max_execution_time', $turn_index)), "\n";
    echo describe_value(count([$some_number, [1]], 1)), "\n";
    echo describe_value(defined(5)), "\n";
}

// PHP calls these itself, with no strict types.
function note_message(string $error_level, string $error_text): bool {
    echo '<', describe_value($error_level), ' ', $error_text, ">\n";
    return true;
}
set_error_handler('note_message');
trigger_error('a note', E_USER_NOTICE);
function show_end(string $given_value) { echo 'end ', describe_value($given_value), "\n"; }
register_shutdown_function('show_end', 12);
register_shutdown_function('call_user_func', 'show_end', 1.5);

// Code from eval has strict_types of its own.
eval('function take_loosely(int $given_value) { return $given_value; } echo describe_value(take_loosely("8")), "\n"; echo describe_value(add_strict("8", "9")), "\n";');
eval('declare(strict_types=1); function take_evaluated(float $given_value): float { return $given_value; } echo describe_value(take_evaluated(8)), "\n";');
echo describe_value(take_evaluated(9)), "\n";
echo describe_value(take_loosely(9)), "\n";
call_loosely_at_last();
