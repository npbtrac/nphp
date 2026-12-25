<?php
// Arrays given to the functions on numbers (epics 18 and 20): `min` and
// `max` of a list, of arrays with a key each, and of arrays among other
// values; what they give is an element or an array, used later.
echo min([3, 1, 2]), max([3, 1, 2]), min(['first' => 5, 'second' => 4.5]), "\n";
echo max(['7', 7]), min([7, '7']), max('abc', 0), min('abc', 0), max(['a', 'b', 'c']), "\n";
echo min([-0.0, 0]), max([0, false]) === 0 ? 'zero' : 'false', max([false, 0]) === false ? 'false' : 'zero', "\n";
echo count(min([1, 2], [1, 3])), min([1, 2], [1, 3])[1], max([1, 2], [1, 3])[1], max([1, 2, 3], [9])[2], "\n";
echo max([5], 7)[0], min([5], 7), max('a', []) === [] ? 'array' : 'text', max([[1, 2], [1, 3]])[1], "\n";
echo call_user_func('min', [4, 2]), call_user_func('max', [1], [2])[0], "\n";
$min_name = 'min';
echo $min_name([8, 6, 7]), $min_name([1, 2], [3])[0], "\n";
$mixed_list = [NAN, 1];
echo min([1, 2.5, '3', null, true]) === null ? 'null' : 'other', is_nan(max([1, NAN])) ? 'nan' : 'number', "\n";
// What is given is used after the array is gone.
$name_list = ['pear' . rand(1, 1), 'apple' . rand(2, 2), 'plum' . rand(3, 3)];
$first_name = min($name_list);
$last_name = max($name_list);
$name_list = [];
echo $first_name, ' ', $last_name, "\n";
$inner_list = max([[1], [2, 'text' . rand(1, 1)]]);
$inner_list[] = 3;
echo count($inner_list), $inner_list[1], "\n";
// In loops, with values that are now an array, now a number.
$least_total = 0;
$kept_value = 0;
for ($turn_index = 0; $turn_index < 300; $turn_index++) {
    $number_list = [$turn_index, 300 - $turn_index, rand(5, 5)];
    $least_total += min($number_list) + max($number_list);
    $number_list[] = -$turn_index;
    $least_total += min($number_list) * 2;
    $kept_value = $turn_index % 3 == 0 ? $number_list : max($kept_value, $turn_index);
    $text_list = ['b' . $turn_index, 'a' . $turn_index];
    $kept_text = min($text_list);
    $held_value = abs($turn_index - 100);
    if ($turn_index % 50 == 0) {
        $held_value = [$held_value];
        echo $kept_text, count(max($held_value, 5)), ' ';
    }
    $held_value = sqrt($turn_index);
    $least_total += $held_value;
}
echo $least_total, ' ', $kept_text, ' ', max($kept_value), "\n";
$array_target = [1, 2];
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $array_target = floor($turn_index / 3);
    $array_target = $array_target > 5 ? dechex($turn_index) : $array_target;
}
echo $array_target, "\n";
// The last call stops with an error.
$wrong_value = [];
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    echo round(max($turn_index, 1.5), 1), "\n";
    if ($turn_index == 2) {
        $turn_index = [$turn_index];
        echo round(2.5, $turn_index);
    }
}
