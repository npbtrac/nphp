<?php
// Stack traces and func_get_args() show a parameter's value when they are
// made, not the value passed: a change through a reference, a new value
// and unset() all show.
function append_item(&$item_list, $extra_value = 'default')
{
    $item_list[] = 'appended';
    var_dump(func_get_args());
    $extra_value = 'changed';
    var_dump(func_get_args());
    echo (new Exception())->getTraceAsString(), "\n";
    unset($extra_value);
    var_dump(func_get_args());
    echo (new Exception())->getTraceAsString(), "\n";
}
$item_list = [1, 2];
append_item($item_list, 'given');
var_dump($item_list);
append_item($item_list);

// An exception keeps the values from when it was made.
function make_exception(&$item_list)
{
    $made_exception = new Exception();
    $item_list = 'replaced';
    return $made_exception;
}
$item_list = [1];
$made_exception = make_exception($item_list);
echo $made_exception->getTraceAsString(), "\n";
var_dump($made_exception->getTrace()[0]['args']);
var_dump($item_list);

// Extra arguments keep the value passed.
function collect_rest(&$first_value, ...$rest_items)
{
    $first_value = 'changed';
    $rest_items[0] = 'changed rest';
    var_dump(func_get_args());
    echo (new Exception())->getTraceAsString(), "\n";
}
$first_value = 'first';
collect_rest($first_value, 'second', 'third');
function count_extra_items($only_value)
{
    $only_value = 'changed';
    var_dump(func_get_args());
}
count_extra_items('only', 'extra');

// Named arguments.
function name_pair($left_value, &$right_value = null)
{
    $left_value = 'left changed';
    $right_value = 'right changed';
    var_dump(func_get_args());
    echo (new Exception())->getTraceAsString(), "\n";
}
$right_value = 'right';
name_pair(right_value: $right_value, left_value: 'left');
var_dump($right_value);

// A sensitive parameter hides its current value.
function hide_secret(#[\SensitiveParameter] &$secret_value, $plain_value)
{
    $secret_value = 'new secret';
    $plain_value = 'new plain';
    $trace_items = (new Exception())->getTrace();
    var_dump($trace_items[0]['args'][0] instanceof SensitiveParameterValue);
    var_dump($trace_items[0]['args'][0]->getValue(), $trace_items[0]['args'][1]);
}
$secret_value = 'secret';
hide_secret($secret_value, 'plain');

// A closure, and a method.
$push_item = function (array &$item_list) {
    $item_list[] = count($item_list);
    return func_get_args();
};
$item_list = [];
for ($loop_index = 0; $loop_index < 3; $loop_index++) {
    var_dump($push_item($item_list));
}
class ItemHolder
{
    public function fill_items(&$item_list)
    {
        $item_list = ['filled'];
        throw new RuntimeException('stop');
    }
}
try {
    (new ItemHolder())->fill_items($item_list);
} catch (RuntimeException $caught_exception) {
    echo $caught_exception->getTraceAsString(), "\n";
}

// Built-in functions that change an array passed by reference.
$number_list = range(1, 5);
var_dump(end($number_list), reset($number_list), next($number_list));
var_dump(array_push($number_list, 6), array_pop($number_list), $number_list);
