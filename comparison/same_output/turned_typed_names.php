<?php
declare(strict_types=1);
// call_user_func_array with its values given by name, in another order than
// PHP's (epic 18, #128, story 6), of functions with types (epic 19, #129):
// PHP makes that call itself, so the values are converted in a strict file.
function add_number(int $first_number, ?float $second_number = null): string { return $first_number . '|' . var_type($second_number); }
function var_type($some_value) { return $some_value === null ? 'null' : (string) $some_value; }
echo call_user_func_array(args: ['5', 2], callback: 'add_number'), "\n";
echo call_user_func_array(args: [7], callback: 'add_number'), "\n";
$value_list = ['8', '1.5']; $function_name = 'add_number';
echo call_user_func_array(args: $value_list, callback: $function_name), "\n";
echo call_user_func_array(callback: $function_name, args: $value_list), "\n";
echo call_user_func_array($function_name, args: $value_list), "\n";
$array_call = 'call_user_func_array';
echo $array_call(args: $value_list, callback: $function_name), "\n";
eval('echo call_user_func_array(args: ["9"], callback: "add_number"), "\n";');
eval('function take_whole(int $whole_number) { return $whole_number + 1; }');
echo call_user_func_array(args: ['41'], callback: 'take_whole'), "\n";
echo call_user_func_array(args: ['x'], callback: 'add_number'), "\n";
