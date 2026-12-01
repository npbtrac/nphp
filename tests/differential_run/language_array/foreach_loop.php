<?php
$fruit_map = ['a' => 'apple', 'b' => 'banana', 'c' => 'cherry'];
foreach ($fruit_map as $fruit_key => $fruit_name) {
    echo $fruit_key, '=', $fruit_name, "\n";
}
foreach ($fruit_map as $fruit_name) {
    if ($fruit_name == 'banana') {
        continue;
    }
    echo $fruit_name, "\n";
}
$growing_items = [1, 2, 3];
foreach ($growing_items as $item_value) {
    if ($item_value == 1) {
        $growing_items[] = 4;
    }
    echo $item_value;
}
echo "\n", count($growing_items), "\n";
$doubled_items = [1, 2, 3];
foreach ($doubled_items as &$item_value) {
    if ($item_value == 1) {
        $doubled_items[] = 4;
    }
    $item_value *= 10;
}
unset($item_value);
var_dump($doubled_items);
$classic_items = [1, 2];
foreach ($classic_items as &$classic_value) {
}
foreach ($classic_items as $classic_value) {
}
var_dump($classic_items);
$pair_items = [[1, 2], [3, 4]];
foreach ($pair_items as [$left_value, $right_value]) {
    echo $left_value + $right_value, ' ';
}
foreach ($pair_items as $pair_index => list(, $second_value)) {
    echo $pair_index, ':', $second_value, ' ';
}
echo "\n";
foreach (5 as $never_value) {
}
foreach ($fruit_map as $outer_key => $unused_value) {
    foreach ([1, 2, 3] as $inner_value) {
        if ($inner_value == 2) {
            continue 2;
        }
        echo $outer_key, $inner_value, ' ';
    }
}
echo "\n";
$removal_map = ['a' => 1, 'b' => 2, 'c' => 3];
foreach ($removal_map as $removal_key => &$removal_value) {
    if ($removal_key == 'a') {
        unset($removal_map['b']);
    }
    echo $removal_key;
}
echo "\n";
