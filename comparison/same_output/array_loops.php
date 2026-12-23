<?php
// Arrays in loops whose turns are long enough for the interpreter's loop
// of numbers, epic 18 (#128), story 2: its short ways for a list that
// grows, elements added up, constants read again and (array), and every
// value that makes them leave for the general way.
const SIZE_LISTS = [[], [7], [7, 'eight' => 8]];

function grow_lists($start_value, $added_value) {
    $number_list = [];
    $element_total = 0;
    $turn_count = 0;
    $other_count = 0;
    for ($turn_index = 0; $turn_index < 9; $turn_index++) {
        $turn_count++;
        $other_count = $other_count + $turn_index;
        $other_count = $other_count - 1;
        $number_list[] = $start_value + $turn_index;
        $number_list[] = $added_value;
        $number_list[] = 4;
        $number_list[] = '8';
        $element_total = $element_total + $number_list[$turn_index * 4];
        $element_total += $number_list[$turn_index];
        $turn_count = $turn_count + 2;
        $other_count = $other_count + $turn_count;
    }
    echo count($number_list), ' ', $element_total, ' ', $turn_count, ' ', $other_count, "\n";
    return $number_list;
}

// Whole numbers, floats, a number that becomes a float, null and texts.
$first_list = grow_lists(5, 6);
echo $first_list[0], $first_list[35], "\n";
grow_lists(1.5, null);
grow_lists(9223372036854775800, 2);
grow_lists('12', true);

function read_lists($number_list, $last_index) {
    $element_total = 0;
    $found_count = 0;
    $size_total = 0;
    for ($turn_index = 0; $turn_index < $last_index; $turn_index++) {
        $element_value = $number_list[$turn_index];
        $element_total = $element_total + $element_value;
        $element_total += $number_list[$turn_index];
        $found_count += isset($number_list[$turn_index]) ? 1 : 0;
        $found_count += empty($number_list[$turn_index]) ? 0 : 1;
        $found_count += $number_list['none'] ?? $turn_index;
        $size_list = SIZE_LISTS[$turn_index % 3];
        $size_total += count($size_list) + count(SIZE_LISTS);
        if ($size_list) { $size_total++; }
        $cast_list = (array) $number_list[$turn_index];
        $size_total += count($cast_list);
    }
    echo $element_total, ' ', $found_count, ' ', $size_total, "\n";
}

read_lists([1, 2, 3, 4], 4);
read_lists([1, 2.5, '3', null, true, false], 6);
// A place with no value, one past the end, and a table.
$hole_list = [1, 2, 3, 4, 5, 6];
unset($hole_list[2]);
read_lists($hole_list, 7);
read_lists([3 => 1, 1 => 5, 'none' => 8], 4);
read_lists([9223372036854775807, 1], 2);
read_lists('1234', 4);

// A list another variable has too: only the one written to changes.
$shared_list = [1, 2, 3];
$kept_list = $shared_list;
$change_total = 0;
$step_count = 0;
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $shared_list[] = $turn_index;
    $shared_list[$turn_index] = $change_total;
    $change_total = $change_total + $shared_list[$turn_index + 2];
    $change_total = $change_total + 3;
    $step_count++;
    $step_count = $step_count + $turn_index;
    if ($turn_index == 5) { $kept_list = $shared_list; }
    unset($shared_list['none']);
    $change_total += count($kept_list);
}
echo count($shared_list), ' ', count($kept_list), ' ', $change_total, ' ', $kept_list[3], ' ', $step_count, "\n";

// Arrays in arrays, made on the way, with keys of both kinds.
$group_total = 0;
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $group_number = $turn_index % 7;
    $group_items[$group_number]['total'] ??= 0;
    $group_items[$group_number]['total'] += $turn_index;
    $group_items[$group_number]['last'][] = $turn_index;
    $group_items['by']["key $group_number"][$turn_index] = $group_items[$group_number]['total'];
    $group_total += $group_items[$group_number]['last'][0];
    $group_total += $group_items['by']["key $group_number"][$turn_index];
    $group_total += count($group_items[$group_number]['last']);
    $new_group['a']['b'][] = $turn_index;
    $group_total += $new_group['a']['b'][0];
    unset($new_group);
    unset($group_items['by']["key $group_number"][$turn_index - 7]);
}
echo $group_total, ' ', count($group_items), ' ', count($group_items['by']['key 3']), "\n";

// A table that grows, loses its keys and gets them again.
$key_total = 0;
for ($turn_index = 0; $turn_index < 600; $turn_index++) {
    $key_items['k' . $turn_index % 150] = $turn_index;
    $key_items[$turn_index * 3] = 'v' . $turn_index;
    if ($turn_index % 4 == 1) { unset($key_items['k' . $turn_index % 90]); }
    if ($turn_index > 20) { unset($key_items[($turn_index - 20) * 3]); }
    $key_total += count($key_items);
    $key_total += $key_items['k7'] ?? 1;
    $key_total += isset($key_items[$turn_index * 3]) ? 2 : 0;
}
echo $key_total, ' ', count($key_items), "\n";
