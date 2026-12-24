<?php
// `+` of two arrays and `&`, `|`, `^`, `~` of strings, whose value a
// call gets or a variable takes (epic 19): each is an array or a string
// like any other. nphp must print exactly what PHP 8.5.13 prints, in both
// modes.
function read_first($some_list) {
    return $some_list[0] ?? 'none';
}
function keep_value($some_value) {
    $kept_value = $some_value;
    $kept_value .= '!';
    return $kept_value;
}
function count_down($some_list, $left_count) {
    if ($left_count == 0) {
        return count($some_list) . $some_list[0];
    }
    return count_down($some_list + [$left_count + 5 => $left_count], $left_count - 1);
}
$first_text = 'abc';
$kept_list = [];
for ($turn_index = 1; $turn_index < 40; $turn_index++) {
    $list_value = read_first((array) $turn_index + []);
    $list_value .= read_first([$turn_index] + [1, 2]);
    $list_value .= read_first([] + [$turn_index . 'x', 2]);
    echo $list_value, ' ', count_down([$turn_index], 3), ' ', count([$turn_index] + [1, 2, 3]), "\n";
    $kept_list[$turn_index % 4] = ((array) $turn_index + [5 => 'five']) + [6 => $turn_index];
    echo keep_value($first_text . $turn_index | '  '), ' ', keep_value($first_text . $turn_index & 'zzzz'), ' ';
    echo keep_value($first_text . $turn_index ^ '   '), ' ', keep_value(~~($first_text . $turn_index)), ' ';
    echo keep_value($turn_index + 1), ' ', keep_value($turn_index | 1), ' ', keep_value(~$turn_index), "\n";
    $other_text = ($first_text . $turn_index | ' ') . '';
    $kept_list[$turn_index % 4][] = $first_text . $turn_index | "\0";
}
foreach_list($kept_list);
function foreach_list($some_list) {
    for ($list_index = 0; $list_index < 4; $list_index++) {
        for ($item_index = 0; $item_index < 9; $item_index++) {
            echo $some_list[$list_index][$item_index] ?? '-', ' ';
        }
        echo "\n";
    }
}
echo $other_text, "\n";
