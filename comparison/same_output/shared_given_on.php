<?php
// A function that gives its own parameter by reference on to a function
// found by its name (epic 19).
function put_three(&$given_value) { $given_value = 3; }
function take_value($given_value) {}
function give_on($is_put, &$given_value) {
    $function_name = $is_put ? 'put_three' : 'take_value';
    $function_name($given_value);
}
function give_twice($is_put, &$given_value) {
    give_on($is_put, $given_value);
    $given_value++;
}
function give_back($is_put, &$given_value) {
    $function_name = $is_put ? 'put_three' : 'take_value';
    $function_name($given_value);
    return $given_value;
}
$is_put = rand(1, 1) == 1;
give_on($is_put, $first_value);
echo $first_value, "\n";
give_on(!$is_put, $first_list['new']);
echo $first_list['new'] ?? 'null', "\n";
give_twice($is_put, $second_value);
echo $second_value, "\n";
$value_total = 0;
for ($turn_index = 0; $turn_index < 5; $turn_index++) {
    $value_total += give_back($turn_index % 2 == 0, $third_value);
    $third_value++;
}
echo $value_total, ' ', $third_value, "\n";
