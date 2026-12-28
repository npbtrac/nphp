<?php
// A list given `[]`, or values written in the script, again and again:
// nphp keeps its room. Here it held references, is walked by reference
// at that moment, is shared, or is longer than what is kept.
$list_total = 0;
for ($pass_index = 0; $pass_index < 6; $pass_index++) {
    $number_list = [];
    $wanted_count = [3, 60, 100, 128, 129, 300][$pass_index];
    for ($item_index = 0; $item_index < $wanted_count; $item_index++) {
        $number_list[] = $item_index * ($pass_index + 1);
    }
    foreach ($number_list as &$number_value) {
        $number_value += 1;
    }
    echo count($number_list), ' ', $number_list[0], ' ', $number_list[$wanted_count - 1], ' ';
    $number_value = 'last';
    echo $number_list[$wanted_count - 1], "\n";
    // Not unset in the odd passes: the variable keeps the last element.
    if ($pass_index % 2 === 0) {
        unset($number_value);
    }
}
$number_list = [];
$number_value = 'kept';
echo count($number_list), ' ', $number_value, "\n";

// Two names for elements, which outlive the list.
for ($pass_index = 0; $pass_index < 4; $pass_index++) {
    $name_list = [];
    $name_list[] = 'a' . $pass_index;
    $name_list[] = ['b' . $pass_index];
    $name_list[] = 'c' . $pass_index;
    $first_name = &$name_list[0];
    $second_name = &$name_list[1];
    $name_list = [];
    $name_list[] = 'new';
    $first_name .= '!';
    $second_name[] = $pass_index;
    echo $first_name, ' ', count($second_name), ' ', $name_list[0], ' ', count($name_list), "\n";
    $name_list = ['x', 'y'];
    $third_name = &$name_list[1];
    $name_list = ['z', 'w'];
    $third_name = 'other';
    echo $name_list[0], $name_list[1], $third_name, "\n";
}

// Emptied while a loop walks it, by itself or by the loop's variable.
for ($pass_index = 0; $pass_index < 3; $pass_index++) {
    $walked_list = [1, 2, 3, 4];
    $turn_count = 0;
    foreach ($walked_list as $walked_key => &$walked_value) {
        $turn_count++;
        echo $walked_key, '=', $walked_value, ' ';
        if ($turn_count === 2) {
            $walked_list = [];
            $walked_list[] = 7;
            $walked_list[] = 8;
            $walked_list[] = 9;
        }
        if ($turn_count > 6) {
            break;
        }
    }
    unset($walked_value);
    echo count($walked_list), "\n";
}

// Held by something else too: that one keeps its elements.
$row_list = [];
for ($pass_index = 0; $pass_index < 4; $pass_index++) {
    $cell_list = [];
    $cell_list[] = $pass_index;
    $cell_list[] = $pass_index * 2;
    $cell_value = &$cell_list[1];
    $row_list[] = $cell_list;
    $cell_list = [];
    $cell_value = 'shared';
}
foreach ($row_list as $row_items) {
    echo $row_items[0], ' ', $row_items[1], ' ';
}
echo count($cell_list), "\n";
