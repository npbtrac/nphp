<?php
declare(strict_types=1);
// call_user_func with named values, of small functions with types: it
// converts values as a file without strict_types does, whatever this one
// says, and the error of a type names no place the function was called in.
function add_whole(int $some_number, int $step_number = 3): int {
    return $some_number + $step_number;
}
function add_part(float $some_number, ?string $end_text = null): string {
    return $some_number * 2 . ($end_text ?? 'none');
}
function show_handled($error_level, $error_text, $error_file, $error_line) {
    echo "[$error_text]\n";
    return true;
}
function show_value($some_value) {
    echo $some_value === (string) $some_value ? 'string ' : 'number ', $some_value, "\n";
}
set_error_handler('show_handled');
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $some_text = (string) $turn_index;
    show_value(call_user_func('add_whole', step_number: $turn_index, some_number: 5));
    show_value(call_user_func('add_whole', step_number: $some_text, some_number: true));
    show_value(call_user_func('add_whole', some_number: 2.0));
    show_value(call_user_func('add_whole', some_number: 2.5));
    show_value(call_user_func('add_part', end_text: $turn_index, some_number: '1.5'));
    show_value(call_user_func('add_part', some_number: $turn_index));
}
echo call_user_func('add_whole', step_number: 'word', some_number: 1);
