<?php
// PHP's functions on numbers in a file with declare(strict_types=1): the
// values are of the parameters' types, or whole numbers for floats. A call
// from the file without it converts them.
declare(strict_types=1);

include 'strict_numbers_loose.inc';

function find_length(int $first_side, int $second_side): float { return sqrt($first_side * $first_side + $second_side * $second_side); }
function find_distance(float $first_value, float $second_value): float { return abs($first_value - $second_value); }

for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $some_number = rand(6, 6) + $turn_index;
    $some_float = $some_number / 4;
    $some_text = '1' . decbin($some_number);
    echo abs(-$some_number), ' ', abs(-$some_float), ' ', floor($some_number), ' ', ceil($some_float), "\n";
    echo round($some_float), ' ', round($some_float, 1), ' ', sqrt($some_number), ' ', hypot($some_number, $some_float), "\n";
    echo intdiv($some_number, 4), ' ', fmod($some_number, 4), ' ', fdiv($some_float, 2), ' ', pow('3', $some_number), "\n";
    echo bindec($some_text), ' ', hexdec($some_text), ' ', base_convert($some_text, 2, 16), "\n";
    echo min($some_number, '7', 8.5), ' ', max([$some_float, '3', null]), ' ', min(true, $some_number), "\n";
    echo find_length($some_number, 8), ' ', find_distance($some_number, $some_float), "\n";
    // The file of the call decides.
    echo convert_loosely('' . $some_number, $turn_index), ' ', call_loosely('sqrt', '16'), ' ', call_loosely('floor', '2.5'), "\n";
    echo call_user_func('abs', -$some_number), ' ', call_user_func_array('intdiv', [$some_number, 2]), "\n";
    $function_name = $turn_index % 2 === 0 ? 'floor' : 'ceil';
    echo $function_name($some_float), ' ', $function_name(num: $some_number), ' ', $function_name(...[$some_float]), "\n";
}
// Code from eval has strict_types of its own.
eval('echo abs("-5"), " ", intdiv("9", "2"), "\n";');
eval('declare(strict_types=1); echo abs(-5), " ", sqrt(9), "\n";');
echo sqrt(num: 16), "\n";
