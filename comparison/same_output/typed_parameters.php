<?php
// The types of parameters (epic 19, story 2) with no strict_types: values
// that have the type, and those PHP converts to it, with its messages.

function show_value($label_text, $shown_value) {
    echo $label_text, ': ', describe_value($shown_value), "\n";
}
function describe_value($shown_value) {
    if ($shown_value === null) { return 'null'; }
    if ($shown_value === true) { return 'true'; }
    if ($shown_value === false) { return 'false'; }
    if ($shown_value === (array) $shown_value) { return 'array of ' . count($shown_value); }
    if ($shown_value === '' . $shown_value) { return "'" . $shown_value . "'"; }
    if ($shown_value === 0.0 + $shown_value) { return 'float ' . $shown_value; }
    return 'int ' . $shown_value;
}

function take_int(int $given_value) { return $given_value; }
function take_float(float $given_value) { return $given_value; }
function take_string(string $given_value) { return $given_value; }
function take_bool(bool $given_value) { return $given_value; }
function take_array(array $given_value) { return $given_value; }
function take_mixed(mixed $given_value) { return $given_value; }
function take_iterable(iterable $given_value) { return $given_value; }
function take_callable(callable $given_value) { return $given_value; }
function take_maybe_int(?int $given_value) { return $given_value; }
function take_maybe_string(?string $given_value) { return $given_value; }
function take_int_or_string(int|string $given_value) { return $given_value; }
function take_number(int|float $given_value) { return $given_value; }
function take_number_or_bool(int|float|bool $given_value) { return $given_value; }
function take_float_or_string(float|string $given_value) { return $given_value; }
function take_int_or_bool(int|bool $given_value) { return $given_value; }
function take_string_or_false(string|false $given_value) { return $given_value; }
function take_null_or_true(null|true $given_value) { return $given_value; }
function take_anything(array|string|int|float|bool|null $given_value) { return $given_value; }

foreach_type('take_int', 5, '5', ' 5 ', '-12', 5.0, 5.5, '5.5', '1e3', true, false);
foreach_type('take_float', 1.5, 1, '1.5', '1', 'x' === 'x', '  2e2', 9007199254740993, -0.0, false);
foreach_type('take_string', 'a', 1, 1.5, true, false, -0.0, 1e100, 1e15, 0.1);
foreach_type('take_bool', true, 0, 1, '0', '', 'a', 0.0, 1.5, '0.0');
foreach_type('take_mixed', null, 1, 'a', [], true, 1.5);
foreach_type('take_maybe_int', null, 5, '5', 5.0, true);
foreach_type('take_maybe_string', null, 5, 'a', 5.5, true);
foreach_type('take_int_or_string', 5, 'a', 5.0, 5.5, true, false, 1e30, '7');
foreach_type('take_number', 5, 5.5, '5', '5.5', '1e2', true, ' 6', '9999999999999999999');
foreach_type('take_number_or_bool', 5, 'a', '5', '', '7.5', true);
foreach_type('take_float_or_string', 1, 1.5, 'a', true, PHP_INT_MAX);
foreach_type('take_int_or_bool', 5, 5.0, 5.5, '5', 'a', '', '5.5', 1e30);
foreach_type('take_string_or_false', 'a', false, 1, 1.5, true);
foreach_type('take_null_or_true', null, true);
foreach_type('take_anything', null, true, 1, 'a', [1], 2.5);

// Each value given by the function's name, so nothing of its type is known.
function foreach_type(
    $function_name,
    $value_a = 'none', $value_b = 'none', $value_c = 'none', $value_d = 'none', $value_e = 'none',
    $value_f = 'none', $value_g = 'none', $value_h = 'none', $value_i = 'none', $value_j = 'none'
) {
    echo $function_name, "\n";
    if ($value_a !== 'none') { show_value('  a', $function_name($value_a)); }
    if ($value_b !== 'none') { show_value('  b', $function_name($value_b)); }
    if ($value_c !== 'none') { show_value('  c', $function_name($value_c)); }
    if ($value_d !== 'none') { show_value('  d', $function_name($value_d)); }
    if ($value_e !== 'none') { show_value('  e', $function_name($value_e)); }
    if ($value_f !== 'none') { show_value('  f', $function_name($value_f)); }
    if ($value_g !== 'none') { show_value('  g', call_user_func($function_name, $value_g)); }
    if ($value_h !== 'none') { show_value('  h', $function_name(given_value: $value_h)); }
    if ($value_i !== 'none') { show_value('  i', call_user_func($function_name, given_value: $value_i)); }
    if ($value_j !== 'none') { show_value('  j', $function_name($value_j)); }
}

// The same called by the functions' own names, where a call is copied.
$some_number = rand(5, 5);
$some_text = '' . $some_number;
$some_half = $some_number + 0.5;
show_value('int of a string', take_int($some_text));
show_value('int of a float', take_int($some_number + 0.0));
show_value('int of a half', take_int($some_half));
show_value('float of an int', take_float($some_number));
show_value('string of an int', take_string($some_number));
show_value('bool of an int', take_bool($some_number));
show_value('array', take_array([$some_number]));
show_value('iterable', take_iterable([$some_number, 2]));
show_value('callable', take_callable('take_int'));
show_value('callable of PHP', take_callable('rand'));
show_value('string of true', take_string($some_number === 5));
show_value('written values', take_int('12'));
show_value('written values', take_float(12));

// Default values: written, worked out and kept.
const STEP_SIZE = 4;
function add_defaults(int $first_value, float $step_size = STEP_SIZE, ?string $end_text = null, int|string $last_value = 'x') {
    return describe_value($step_size) . ' ' . describe_value($end_text) . ' ' . describe_value($last_value) . ' ' . $first_value;
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    show_value('defaults', add_defaults('1'));
    show_value('defaults', add_defaults(2.0, 3));
    show_value('defaults', add_defaults(last_value: 7.0, first_value: true));
    show_value('defaults', add_defaults(3, end_text: 5));
}

// The null of a default value written as null.
function take_implicit(int $given_value = null) { return $given_value; }
show_value('implicit null', take_implicit());
show_value('implicit null', take_implicit(null));
show_value('implicit null', take_implicit('3'));

// The parameter has the converted value, everywhere in its function.
function count_down(int $left_count, string $done_text): string {
    if ($left_count <= 0) { return $done_text; }
    return count_down($left_count - 1, $done_text . $left_count);
}
show_value('recursion', count_down('12', 0));
function show_arguments(int $first_value, string $second_value) {
    return describe_value(func_get_arg(0)) . ' ' . describe_value(func_get_arg(1)) . ' ' . func_num_args();
}
show_value('func_get_arg', show_arguments('7', 8));

// A function declared by an if, and one only some runs have.
if ($some_number === 5) {
    function add_late(int $first_value, float $second_value = 1): float { return $first_value + $second_value; }
} else {
    function add_late(string $first_value) { return $first_value; }
}
show_value('declared by an if', add_late('4'));
show_value('declared by an if', add_late(4, '2'));

// Names of types in any case.
function take_any_case(INT $first_value, ?String $second_value, Array $third_value): FLOAT { return $first_value; }
show_value('any case', take_any_case('3', 4, []));
echo "end\n";
