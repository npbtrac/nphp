<?php
// foreach, in every form, and the array's own pointer.
foreach ([3, 'x', null, 2.5] as $list_value) { echo $list_value, ','; }
echo $list_value, "\n";
foreach (['a' => 1, 5 => 'five', 'b' => [1, 2]] as $item_key => $item_value) {
    echo $item_key, '=', count((array) $item_value), ' ';
}
echo $item_key, "\n";

// Over the array as it was.
$number_list = [1, 2, 3];
foreach ($number_list as $item_key => $list_value) {
    $number_list[] = $list_value * 10;
    unset($number_list[$item_key]);
    echo $item_key, ':', $list_value, ' ';
}
echo count($number_list), "\n";
foreach ($number_list as $number_list) { echo $number_list, ' '; }
echo $number_list, "\n";
$number_list = [7, 8];
foreach ($number_list as $list_value) { $list_value++; }
echo $number_list[0], $number_list[1], "\n";
foreach ($number_list as $list_value) { $number_list = 'gone'; echo $list_value; }
echo $number_list, "\n";

// Places left empty by unset, and keys out of order.
$gap_list = [9 => 'nine', 1 => 'one', 'k' => 'kay'];
unset($gap_list[1]);
$gap_list[0] = 'zero';
foreach ($gap_list as $item_key => $list_value) { echo $item_key, $list_value, ' '; }
echo "\n";

// break, continue, in each other, with levels, and with an end word.
foreach ([1, 2, 3, 4] as $first_value) {
    if ($first_value == 2) { continue; }
    foreach (['a', 'b', 'c'] as $second_value) {
        if ($second_value == 'b' && $first_value == 1) { continue 2; }
        if ($first_value == 4) { break 2; }
        echo $first_value, $second_value, ' ';
    }
    echo '|';
}
echo $first_value, $second_value, "\n";
foreach ([1, 2] as $first_value):
    foreach ([3] as $second_value): echo $first_value + $second_value, ' '; endforeach;
endforeach;
echo "\n";
foreach ([1, 2, 3] as $first_value) switch ($first_value) { case 2: continue 2; default: echo $first_value; }
foreach ([] as $empty_key => $empty_value) { echo 'never'; }
echo isset($empty_key) ? 'set' : 'unset', "\n";
foreach ([1, 2] as $first_value);
echo $first_value, "\n";

// Not an array.
foreach (5 as $first_value) { echo 'never'; }
foreach (null as $first_value) { echo 'never'; }
foreach ('text' as $first_value) { echo 'never'; }
foreach ($no_list as $first_value) { echo 'never'; }
foreach (1.5 as $k => $first_value) { echo 'never'; }
foreach (true as $first_value): endforeach;
echo $first_value, "\n";

// Into an element, by name, over a call's value.
function make_pair($first_value, $second_value) { return ['x' => $first_value, 'y' => $second_value]; }
$kept_items = [];
foreach (make_pair(3, 4) as $kept_items['key'] => $kept_items['value']) { echo $kept_items['key'], $kept_items['value'], ' '; }
echo count($kept_items), "\n";
foreach ([1, 2] as $added_items[]) { }
echo count($added_items), $added_items[1], "\n";
$value_name = 'by_name';
foreach ([5, 6] as $$value_name) { echo $by_name; }
echo "\n";
function find_first($given_list, $wanted_value) {
    foreach ($given_list as $item_key => $list_value) {
        if ($list_value === $wanted_value) { return $item_key; }
    }
    return 'none';
}
echo find_first(['a' => 1, 'b' => 2], 2), find_first([1], 2), "\n";
foreach ([1, 2, 3] as $first_value) { if ($first_value == 2) { goto after_loop; } echo $first_value; }
after_loop:
echo " out\n";
eval('foreach ($kept_items as $k => $v) { echo $k, $v; }');
echo $k, "\n";
