<?php
// Default values of parameters, and arguments given by name (epic 19,
// story 1): nphp must print exactly what PHP 8.5.13 prints, in both modes.

define('LATE_BASE', 7);
const BASE_SIZE = 5;

// Every kind of default value: written, worked out, an array, null.
function show_values(
    $text,
    $size = 5,
    $total = BASE_SIZE * 2 + LATE_BASE,
    $items = [1, 'two' => 2, [3]],
    $name = 'x' . 'y',
    $rate = 1.5,
    $flag = true,
    $none = null,
) {
    echo $text, '|', $size, '|', $total, '|', count($items), '|', $name, '|', $rate, '|',
        $flag ? 'yes' : 'no', '|', $none === null ? 'null' : $none, '|', func_num_args(), "\n";
    return $size;
}
show_values('all defaults');
show_values('some', 1, 2);
show_values('all', 1, 2, [], 'n', 2.5, false, 0);
show_values(text: 'by name');
show_values('last', none: 'given');
show_values('two', name: 'n', size: 9);
show_values(none: 1, flag: false, rate: 0.5, name: '', items: [1], total: 0, size: 0, text: 'turned');
show_values('one more', 1, 2, [], 'n', 2.5, false, 0, 'extra', 'more');
show_values('null is a value', null, null, [null], null, null, null, null);
show_values(
    'over lines',
    total: 3,
    size: 4,
);

// The values keep the order they are written in, whatever the names say.
function show_step($step_name)
{
    echo '[', $step_name, ']';
    return $step_name;
}
function join_three($first = 'a', $second = 'b', $third = 'c')
{
    return "$first-$second-$third";
}
echo join_three(third: show_step(1), first: show_step(2), second: show_step(3)), "\n";
echo join_three(show_step('p'), third: show_step('q')), "\n";
$function_name = 'join_three';
echo $function_name(third: show_step(1), first: show_step(2)), "\n";
echo call_user_func('join_three', show_step(4), third: show_step(5)), "\n";
echo call_user_func(callback: 'join_three', second: show_step(6)), "\n";
echo call_user_func(third: 7, callback: 'JOIN_THREE'), "\n";
echo call_user_func('call_user_func', 'join_three', third: 8), "\n";
echo join_three(third: join_three(second: 1), first: join_three(third: 2)), "\n";

// The names are compared as written; words of the language are names too.
function take_words($array = 1, $class = 2, $List = 3, $null = 4, $default = 5)
{
    return "$array $class $List $null $default";
}
echo take_words(class: 'c', default: 'd', null: 'n', array: 'a', List: 'l'), "\n";

// The values a call gives, and the default ones after them.
function count_given($first = 1, $second = [2], $third = 3)
{
    $shown_text = func_num_args() . ':';
    for ($position = 0; $position < func_num_args(); $position++) {
        $shown_value = func_get_arg($position);
        $shown_text .= ' ' . (is_callable($shown_value) ? 'f' : (string) ($shown_value === [2] ? 'array' : $shown_value));
    }
    $first = 'changed';
    return $shown_text . ' ' . (func_num_args() > 0 ? func_get_arg(0) : 'none');
}
echo count_given(), "\n", count_given(5), "\n", count_given(third: 6), "\n", count_given(second: 4), "\n",
    count_given(1, 2, 3, 4, 5), "\n", $function_name = count_given(1, third: 'z'), "\n";

// A default value is made again for each call: what one changes, the next
// doesn't see.
function grow_list($new_item, $item_list = ['start'], $label = 'a' . BASE_SIZE)
{
    $item_list[] = $new_item;
    $label .= $new_item;
    return count($item_list) . $item_list[0] . $label;
}
echo grow_list(1), grow_list(2), grow_list(3, ['x', 'y']), grow_list(label: 'z', new_item: 4), "\n";

// A constant is looked for when a call needs it, and only then.
function read_late($given_value = LATER_VALUE . '!')
{
    return $given_value;
}
echo read_late('before'), "\n";
define('LATER_VALUE', 'late');
echo read_late(), read_late(), read_late(given_value: 'n'), "\n";
function read_items($items = [LATER_VALUE => [BASE_SIZE, -BASE_SIZE], 'k' => LATE_BASE ?: 1], $chosen = BASE_SIZE > 3 ? 'big' : 'small')
{
    return $items['late'][1] . $items['k'] . $chosen;
}
echo read_items(), read_items(), read_items(chosen: 'c'), "\n";
function show_place($line = __LINE__, $function = __FUNCTION__, $text = <<<'TEXT'
    a text
    TEXT)
{
    return "$line $function $text";
}
echo show_place(), show_place(function: 'f'), "\n";

// Small functions, whose bodies the compiler copies into the call.
function add_two($left, $right = 10)
{
    return $left + $right;
}
function pick_greater($left, $right = 3)
{
    if ($left > $right) {
        return $left;
    }
    return $right;
}
$sum = 0;
for ($turn = 0; $turn < 2000; $turn++) {
    $sum += add_two($turn) + add_two($turn, 1) + add_two(right: $turn, left: 2);
    $sum += pick_greater($turn) + pick_greater(right: 5, left: $turn);
    $sum += call_user_func('add_two', right: 1, left: $turn);
    $sum += $turn % 2 ? add_two(right: 1, left: $turn) : add_two($turn, right: 7);
}
echo $sum, "\n";

// A function that calls itself with fewer values than it has parameters.
function count_down($number, $text = '', $step = 1)
{
    return $number <= 0 ? $text : count_down($number - $step, text: $text . $number);
}
echo count_down(9), ' ', count_down(9, step: 3), "\n";

// nphp's own functions, by the names PHP gives their parameters.
echo count(value: [1, 2, 3]), count(mode: 0, value: [1]), rand(max: 4, min: 4);
echo function_exists(function: 'add_two') ? 'yes' : 'no', is_callable(value: 'nope') ? 'yes' : 'no';
echo define(value: 'defined by name', constant_name: 'NAMED_CONSTANT') ? constant(name: 'NAMED_CONSTANT') : '', "\n";
$own_name = 'count';
echo $own_name(value: [1]), call_user_func('count', value: [1, 2]), $own_name(mode: 0, value: []), "\n";
echo ini_get(option: 'precision'), ini_parse_quantity(shorthand: '2K'), error_reporting(), "\n";
trigger_error(error_level: E_USER_WARNING, message: 'given by name');

// Handlers with default values, or fewer parameters than values.
function show_message($number, $message, $file = '', $line = 0, $more = 'more')
{
    echo "handled $number $message ", $line > 0 ? 'line' : 'no line', " $more ", func_num_args(), "\n";
    return true;
}
set_error_handler(callback: 'show_message');
echo $missing_variable, join_three(second: $missing_variable), "\n";
restore_error_handler();

// Variables with no value: PHP warns, and gives null.
echo join_three(third: $not_there, first: 1), "|\n";

// Code from eval declares them, and calls those of the script.
eval('
function show_eval($first, $second = BASE_SIZE, $third = [1, 2]) {
    return "$first $second " . count($third) . " " . func_num_args();
}
echo show_eval(1), show_eval(1, third: []), show_eval(second: 3, first: 2), "\n";
echo join_three(third: 9), join_three(second: 8, first: 7), call_user_func("join_three", third: 6), "\n";
$function_name = "show_eval";
echo $function_name(first: 5, third: [1]), "\n";
');
echo show_eval(3), show_eval(third: [], first: 4), call_user_func('show_eval', 1, third: [3]), "\n";
$function_name = 'show_eval';
echo $function_name(1), $function_name(third: [], first: 2), "\n";

// The functions of an included file.
include __DIR__ . '/default_values_function.inc';
echo take_included(), take_included(second: 2), take_included(1, 2), "\n";
$part_name = 'default_values';
include __DIR__ . "/$part_name.inc";

// A parameter with no default value after one with it: PHP says so, and
// the call must give both.
function take_late(
    $early = 1,
    $also = null,
    $needed,
    $last = 4
) {
    return "$early $needed $last";
}
echo take_late(1, 2, 3), "\n";

// The error PHP ends with: the frames show the values the call gave.
function end_script($first, $second = 2)
{
    return no_function();
}
function finish_last($text = 'the end', $count = 2)
{
    echo $text, $count, "\n";
}
register_shutdown_function('finish_last');
register_shutdown_function('finish_last', 'given');
call_user_func('end_script', second: 'by name', first: [1]);
