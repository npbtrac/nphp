<?php
// A function that gives a reference may return an element it adds
// (`return $list[];`), in a list, further in, or in parentheses.
function &add_element(&$found_list) { return $found_list[]; }
function &add_static() { static $kept_list = []; echo isset($kept_list[0]) ? $kept_list[0] : 'none', ' '; return $kept_list[]; }
function &add_global() { global $global_list; return $global_list[]; }
function &add_deeper(&$found_list, $key_name) { return ($found_list[$key_name ?? 'other'][]); }
function &add_before(&$found_list) { return $found_list[]['name']; }
function &add_typed(&$found_list): ?int { return $found_list[]
; }
function &find_element(&$found_list) { return $found_list[count([])]; }
$number_list = [rand(5, 5)];
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $added_element = &add_element($number_list);
    $added_element = $turn_index * 2;
}
$added_element = &add_static();
$added_element = 7;
$added_element = &add_static();
$added_element = &add_global();
$added_element = 'global';
$added_element = &add_deeper($number_list, 'deep');
$added_element = 'first';
$added_element = &add_deeper($number_list, 'deep');
$added_element = 'second';
$added_element = &add_deeper($number_list, null);
$added_element = &add_before($number_list);
$added_element = 'named';
$added_element = &add_typed($number_list);
echo $added_element === null ? 'null' : 'value';
$added_element = 3;
$added_element = &find_element($number_list);
unset($added_element);
echo "\n", $global_list[0], ' ', count($number_list), "\n";
foreach ($number_list as $list_key => $list_value) {
    if ($list_key === 'deep' || $list_key === 'other' || $list_key === 4) { echo $list_key, '=', count($list_value), ' '; continue; }
    echo $list_key, '=', $list_value, ' ';
}
// Read as a value, it adds an element too.
$read_value = add_element($number_list);
$read_value = 1;
echo count($number_list), $number_list['deep'][1], $number_list['other'][0] === null ? 'null' : 'value', "\n";
$missing_list = null;
$added_element = &add_element($missing_list);
$added_element = 4;
echo $missing_list[0], "\n";
$full_list = [PHP_INT_MAX => 1];
$added_element = &add_element($full_list);
