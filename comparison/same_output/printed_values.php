<?php
// var_dump, print_r and var_export (epic 20, story 2) of every type of
// value, in every way they can be called.
$linked_number = 7;
$inner_list = ['x' => null, 'y' => [true, false], 5 => 'five'];
$value_list = [
    null, true, false, 0, -5, PHP_INT_MAX, PHP_INT_MIN, 1.0, 2.5, -0.0, 0.1 + 0.2, 1e15, 1e16, 1e17, 1e22, 1e100, 0.00001, 1.5e-7, NAN, INF, -INF,
    '', 'abc', "it's", "back\\slash", "a\nb\tc", "nul\0byte\0", "\xff\x80", 'é', '0', '12',
    [], [1], [1, 2.5, 'x'], ['a' => 1, 'b' => ['c' => [], 'd' => [[1]]]], [3 => 'x', -7 => 'y', '08' => 'z', '8' => 'w'], $inner_list,
    ["quo'te" => 1, "nu\0l" => 2, '' => 3],
];
foreach ($value_list as $value_index => $listed_value) {
    echo "--- $value_index\n";
    var_dump($listed_value);
    print_r($listed_value);
    echo "\n";
    var_export($listed_value);
    echo "\n", print_r($listed_value, true), '|', var_export($listed_value, true), "|\n";
    var_dump(print_r($listed_value, true), var_export($listed_value, true));
}
var_dump(1, 'two', [3]);
var_dump(value: 5);
var_dump(print_r('x'), var_export('x'), print_r(value: 'x', return: 1), var_export(return: 'yes', value: 'x'));
// Elements that are references: one `&` for those with another use.
$list_items = [1, 'k' => [1, 2]];
$list_items[] = &$linked_number;
$list_items[] = &$list_items[0];
var_dump($list_items);
print_r($list_items);
var_export($list_items);
$copied_items = $list_items;
$copied_items[2] = 8;
var_dump($copied_items, $linked_number);
// An array in itself.
$own_list = [1];
$own_list['me'] = &$own_list;
var_dump($own_list);
print_r($own_list);
echo "\n";
@var_export($own_list);
echo "\n";
var_export([$own_list]);
// By name, and in a function.
$print_name = 'var_dump';
$print_name(1, [2]);
$print_name = 'print_r';
echo $print_name([1], true), call_user_func('var_export', 1.0, true), "\n";
call_user_func_array('var_dump', [1, 'x']);
var_dump(...[1, 2], ...[3]);
function dump_arguments($first_value, &$linked_value) {
    var_dump(func_get_args(), $first_value, $linked_value);
    $linked_value = print_r($first_value, true);
}
dump_arguments([1, 2], $linked_number);
var_dump($linked_number);
eval('var_dump([1, "a" => 2.5]); print_r([$linked_number]); var_export([null, 1.0]);');
// A variable with no value, and the order of what is printed.
var_dump($missing_value);
print_r([$missing_value]);
set_error_handler(function ($error_level, $error_message) { echo "<$error_message>"; return true; });
var_dump($missing_value, print_r($missing_value, true));
echo var_export([NAN, $missing_value], true), "\n";
var_export($own_list);
restore_error_handler();
// Longer than what waits before it is written.
$long_list = [];
for ($item_index = 0; $item_index < 300; $item_index++) { $long_list["key $item_index"] = str_text($item_index); }
function str_text($text_number) { return "text $text_number " . ($text_number % 7 ? 'short' : "long\n" . print_r([$text_number], true)); }
var_dump($long_list);
print_r($long_list);
var_export($long_list);
echo crc_text(print_r([$long_list, $long_list], true)), "\n";
function crc_text($long_text) { $text_total = 0; for ($byte_index = 0; isset($long_text[$byte_index]); $byte_index++) { if ($long_text[$byte_index] === ' ') { $text_total += $byte_index; } } return "$byte_index $text_total"; }
$deep_list = [];
for ($depth_index = 0; $depth_index < 60; $depth_index++) { $deep_list = [$depth_index => $deep_list]; }
var_dump($deep_list);
print_r($deep_list);
var_export($deep_list);
echo "\n";
