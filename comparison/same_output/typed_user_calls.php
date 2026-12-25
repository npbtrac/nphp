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
// Values whose types are known where the call is, and that fit or don't.
function refuse_part(int $some_number, string $end_text = 'end', float $some_part = 0.5): int {
    return $some_number > 2 ? $end_text : $some_number;
}
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $random_number = rand(7, 7);
    $whole_text = 'a' . $random_number;
    show_value(call_user_func('add_whole', step_number: $random_number, some_number: 5));
    show_value(call_user_func('ADD_WHOLE', some_number: $random_number));
    show_value(call_user_func('add_part', end_text: $whole_text, some_number: 1.5));
    show_value(call_user_func('add_part', end_text: $whole_text, some_number: $random_number));
    show_value(call_user_func('add_part', end_text: $random_number, some_number: 2.5));
    if ($turn_index === 2) { $random_number = 1.0; }
    show_value(call_user_func('add_whole', step_number: 2, some_number: $random_number));
    show_value(call_user_func('refuse_part', end_text: '12', some_number: $turn_index));
}
