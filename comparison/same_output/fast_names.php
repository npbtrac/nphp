<?php
// The fast ways of improvement 15.1, each next to the cases it must not
// change: short code from eval, names found by their bytes, functions
// and constants that a script asks about by name, and calls of nphp's own
// functions that take their values with no list made.

// Code from eval that ends a few bytes after a word or a variable.
$short_value = 7;
echo eval('return $short_value;'), ' ';
echo eval('RETURN 1;'), ' ';
echo eval('return $short_value+1;'), ' ';
eval('$made_here = 3;');
echo $made_here, ' ';
eval('echo $made_here;');
echo ' ', eval('return 2*$made_here;'), "\n";

// The same variables read by many pieces of code, with a name of 16
// bytes and one of 17 at the very end of the code.
$sixteen_letters = 16;
$seventeen_letters = 17;
for ($code_index = 0; $code_index < 5; $code_index++) {
    echo eval('return $sixteen_letters;') + eval('return $seventeen_letters;'), ' ';
}
echo "\n";

// Variables found by name: new ones, ones written again, names of every
// length up to more than 40 bytes, a name that isn't UTF-8.
$short_name = 'a';
for ($name_length = 1; $name_length < 10; $name_length++) {
    $$short_name = $name_length;
    $short_name = $short_name . 'b';
}
echo $a, $ab, $abb, $abbb, $abbbbbb, $abbbbbbb, $abbbbbbbb, "\n";
for ($write_index = 0; $write_index < 4; $write_index++) {
    $made_name = 'made_' . ($write_index % 2);
    $$made_name = $write_index;
    echo $$made_name, ${'made_' . ($write_index % 2)}, ' ';
}
echo $made_0, $made_1, "\n";
$long_name = 'long_part_long_part_long_part_long_part_long_part_';
$$long_name = 'long';
echo $$long_name, ' ', ${'long_part_long_part_long_part_' . 'long_part_long_part_'}, "\n";
$odd_name = "odd\xff";
$$odd_name = 'odd';
echo $$odd_name, ' ', ${"odd\xff"}, "\n";
$missing_name = 'not_made';
echo $$missing_name;
echo "\n";

function read_named($parameter_value) {
    $name_text = 'parameter_value';
    $own_name = 'made_inside';
    $$own_name = $$name_text * 2;
    return $$name_text + $made_inside;
}
echo read_named(5), ' ', read_named(6), "\n";

// Functions asked about by name: the script's, nphp's own, PHP's that
// nphp doesn't have, and names close to them, in any case.
function show_function($function_name) {
    echo $function_name, ':', function_exists($function_name) + 0,
        is_callable($function_name) + 0, ' ';
}
show_function('add_one');
show_function('ADD_ONE');
show_function('Add_One');
show_function('add_on');
show_function('add_onee');
show_function('declared_below');
show_function('rand');
show_function('RAND');
show_function('randx');
show_function('rand_');
show_function('Function_Exists');
show_function('IS_CALLABLE');
show_function('defined');
show_function('strlenx');
show_function('die');
show_function('');
show_function('\\add_one');
show_function('made_in_eval');
echo "\n";
eval('function made_in_eval($eval_value) { return $eval_value * 10; }');
show_function('made_in_eval');
show_function('MADE_IN_EVAL');
$found_name = 'Made_In_Eval';
echo $found_name(4), ' ', call_user_func('made_in_eval', 5), "\n";
for ($call_index = 0; $call_index < 3; $call_index++) {
    $call_name = 'add_one';
    if ($call_index == 1) {
        $call_name = 'DECLARED_BELOW';
    }
    echo $call_name($call_index), ' ', call_user_func($call_name, $call_index), ' ',
        call_user_func('call_user_func', $call_name, $call_index), ' ';
}
echo "\n";

// nphp's own functions called by name, again and again: each call takes
// its values as they are then.
$own_name = 'defined';
$check_name = 'constant';
define('MADE_LIMIT', 40);
for ($own_index = 0; $own_index < 3; $own_index++) {
    echo $own_name('MADE_LIMIT') + 0, $own_name('MADE_' . $own_index) + 0, ' ',
        $check_name('MADE_LIMIT') + $own_index, ' ', call_user_func('rand', $own_index, $own_index),
        ' ', call_user_func('count_values', $own_index, 1, 2, 3, 4, 5), ' ';
}
echo "\n";

// Constants by name: the levels of errors, names that start like them,
// PHP's numbers, true, false and null in any case, a constant made twice.
define('E_MINE', 5);
define('ELSE_MINE', 6);
function show_constant($constant_name) {
    echo $constant_name, ':', defined($constant_name) + 0, ' ';
}
show_constant('E_ALL');
show_constant('E_USER_ERROR');
show_constant('E_WARNING');
show_constant('E_MINE');
show_constant('E_');
show_constant('ELSE_MINE');
show_constant('E_ALLX');
show_constant('PHP_INT_MAX');
show_constant('PHP_EOL');
show_constant('true');
show_constant('TRUE');
show_constant('False');
show_constant('null');
show_constant('MADE_LIMIT');
show_constant('made_limit');
show_constant('NOT_MADE');
show_constant('\\MADE_LIMIT');
show_constant('PHP_VERSION');
show_constant('M_PI');
echo "\n";
echo constant('E_ALL'), ' ', constant('E_MINE'), ' ', constant('ELSE_MINE'), ' ',
    constant('PHP_INT_MAX'), ' ', constant('\\MADE_LIMIT'), ' ', constant('TRUE'), "\n";
echo define('MADE_LIMIT', 41) + 0, ' ', MADE_LIMIT, "\n";
echo define('E_ALL', 1) + 0, "\n";

// A function that reads its call's values, called directly and by name
// with more values than it has parameters, and with a variable that has
// no value; true and false in arithmetic with whole numbers.
function read_values($first_value) {
    return func_num_args() . ':' . func_get_arg(func_num_args() - 1) . ':' . $first_value;
}
for ($value_index = 0; $value_index < 3; $value_index++) {
    $read_name = 'Read_Values';
    echo read_values($value_index), ' ', read_values($value_index, 7), ' ',
        read_values($value_index, 7, rand(8, 8), $value_index * 2), ' ',
        $read_name($value_index, 5), ' ', call_user_func('read_values', 1, 2, 3), ' ';
}
echo "\n", read_values(1, $no_value), "\n";
$true_value = 3 < 4;
$false_value = 4 < 3;
echo 2 * $true_value, ' ', 2 * $false_value, ' ', $true_value + $true_value, ' ',
    $false_value - $true_value, ' ', PHP_INT_MAX + $true_value, ' ', $true_value * PHP_INT_MIN, "\n";
echo (__DIR__ . '/fast_names.php' === __FILE__) + 0, ' ', __LINE__ - __LINE__, "\n";

// defined() and constant() of constants the script made, as written,
// with a \ first, in another case, PHP's own, and none.
define('MADE_' . rand(1, 1), 'made one');
$made_name = 'MADE_1';
for ($made_index = 0; $made_index < 2; $made_index++) {
    echo defined($made_name) + 0, defined('\\' . $made_name) + 0, defined('made_1') + 0,
        defined('PHP_INT_SIZE') + 0, defined('MADE_2') + 0, defined('true') + 0, ' ',
        constant($made_name), ' ', constant('\\MADE_1'), ' ', constant('PHP_INT_MAX'), "\n";
}

function add_one($added_value) {
    return $added_value + 1;
}

function declared_below($added_value) {
    return $added_value + 100;
}

function count_values($first_value) {
    return $first_value + func_num_args();
}

echo constant('NOT_MADE_EITHER');
