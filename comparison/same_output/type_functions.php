<?php
// PHP's functions that say what a value is or make it another type
// (epic 20, story 1): called by name, by a name in a variable, in
// conditions, in functions and in eval, for every type of value.
function show_value($shown_value) {
    if (is_null($shown_value)) { return 'null'; }
    if (is_bool($shown_value)) { return $shown_value ? 'true' : 'false'; }
    if (is_array($shown_value)) { return 'array of ' . count($shown_value); }
    if (is_object($shown_value)) { return 'object'; }
    return gettype($shown_value) . ' ' . strval($shown_value);
}
$value_list = [null, true, false, 0, 1, -5, 1.5, -0.0, 1e30, NAN, INF, '', '0', 'abc', '12abc', ' 12', '12 ', '1e3', '0x1A', '0b11', '0o17', '017', '-0x1A', ' 0x1A', '.5', '9999999999999999999', [], [1], fn() => 1];
$name_list = ['is_array', 'is_bool', 'is_double', 'is_float', 'is_int', 'is_integer', 'is_long', 'is_null', 'is_numeric', 'is_object', 'is_resource', 'is_scalar', 'is_string', 'is_countable', 'is_iterable', 'gettype', 'get_debug_type', 'intval', 'floatval', 'doubleval', 'boolval'];
foreach ($value_list as $value_index => $listed_value) {
    echo $value_index, ': ';
    foreach ($name_list as $function_name) { echo $function_name, ' ', show_value($function_name($listed_value)), ', '; }
    if (!is_object($listed_value)) { echo show_value(strval($listed_value)); }
    echo "\n  ";
    foreach ([0, 2, 8, 10, 16, 36, 7, 1, 37, -1] as $base_number) { echo $base_number, ' ', intval($listed_value, $base_number), ' '; }
    echo "\n";
    // The same, each by its own name.
    echo '  ', show_value(is_array($listed_value)), show_value(is_bool($listed_value)), show_value(is_double($listed_value)), show_value(is_float($listed_value));
    echo show_value(is_int($listed_value)), show_value(is_integer($listed_value)), show_value(is_long($listed_value)), show_value(is_null($listed_value));
    echo show_value(is_numeric($listed_value)), show_value(is_object($listed_value)), show_value(is_resource($listed_value)), show_value(is_scalar($listed_value));
    echo show_value(is_string($listed_value)), show_value(is_countable($listed_value)), show_value(is_iterable($listed_value)), gettype($listed_value), get_debug_type($listed_value);
    echo show_value(intval($listed_value)), show_value(floatval($listed_value)), show_value(doubleval($listed_value)), show_value(boolval($listed_value)), "\n";
}
// Digits in bases, with the marks each reads.
foreach (['0x', '0b-11', '-0b-11', '0b 11', '+0b11', '0b', '0b2', '0O17', '-0o17', '19', 'zz', '-8000000000000000', '8000000000000000', '7fffffffffffffff', '0b1111111111111111111111111111111111111111111111111111111111111111111', "\v\f0b11", '0x 1A', '0X1f', '--1', '+-1', '000000000000000000012', '123456789012345678'] as $digit_text) {
    echo $digit_text;
    foreach ([0, 2, 8, 16, 36, 4294967296, 4294967298, 11] as $base_number) { echo ' ', intval($digit_text, $base_number); }
    echo "\n";
}
// Conditions, in a loop the interpreter runs apart.
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    foreach ($value_list as $listed_value) {
        if (is_int($listed_value)) { echo 'i'; }
        elseif (is_numeric($listed_value)) { echo 'n'; }
        elseif (is_string($listed_value)) { echo 's'; }
        elseif (is_scalar($listed_value)) { echo 'c'; }
        elseif (is_countable($listed_value)) { echo 'a'; }
        elseif (!is_object($listed_value)) { echo '0'; }
        else { echo 'o'; }
        $is_fraction = is_float($listed_value);
        echo $is_fraction ? 'y' : '-', is_iterable($listed_value) && !is_null($listed_value) ? 'y' : '-', is_bool($listed_value) || is_resource($listed_value) ? 'y' : '-';
    }
    echo "\n";
}
// Variables with no value, elements, references and constants.
echo show_value(is_int($missing_value)), show_value(is_null($missing_value)), gettype($missing_value), get_debug_type($missing_value), intval($missing_value), strval($missing_value), show_value(is_countable($missing_value)), "\n";
$whole_number = 5;
$shared_number = &$whole_number;
echo gettype($shared_number), show_value(is_int($whole_number)), get_debug_type($shared_number), "\n";
$element_list = ['kept' => 1.5, 'inner' => ['7']];
echo gettype($element_list['kept']), gettype($element_list['gone']), show_value(is_string($element_list['inner'][0])), show_value(is_null($element_list['none'] ?? null)), "\n";
const WRITTEN_VALUE = 'text';
echo gettype(WRITTEN_VALUE), gettype(M_PI), gettype(5), gettype(gettype(1)), show_value(is_numeric('5')), intval('7up'), strval(1.0), show_value(boolval('0')), "\n";
echo GetType(1), Is_Int(5), IntVal('0b11', base: 0), is_string(value: 'a'), strval(...[2.5]), "\n";
$type_name = gettype($whole_number);
$type_name .= '!';
echo $type_name, gettype(1), gettype(1) === 'integer' ? 'same' : 'other', "\n";
echo call_user_func('is_int', 5), call_user_func('intval', '0x1f', 16), call_user_func_array('gettype', [null]), "\n";
$is_whole = is_int(...);
$find_name = gettype(...);
echo $is_whole(5), $find_name($find_name), '12' |> intval(...), "\n";
echo eval('return is_int(5) . gettype("a") . get_debug_type(1.5) . intval("ff", 16) . strval(1.5) . is_countable([]);'), "\n";
