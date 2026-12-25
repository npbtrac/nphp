<?php
// Taking an array apart: `[$a, $b] = $pair`, `list(...)`, with keys, in one
// another, in a loop, and what PHP says of values that are no arrays.

function show_values(...$shown_items)
{
    foreach ($shown_items as $shown_position => $shown_item) {
        echo $shown_position === 0 ? '' : ', ';
        echo is_shown_array($shown_item) ? '[' . join_values($shown_item) . ']' : describe_value($shown_item);
    }
    echo "\n";
}

function is_shown_array($shown_item)
{
    return ((array) $shown_item) === $shown_item;
}

function describe_value($shown_item)
{
    if ($shown_item === null) {
        return 'null';
    }
    if ($shown_item === true) {
        return 'true';
    }
    return $shown_item === false ? 'false' : "$shown_item";
}

function join_values($shown_list)
{
    $joined_text = '';
    foreach ($shown_list as $item_key => $item_value) {
        $joined_text .= ($joined_text === '' ? '' : ', ') . $item_key . ' => '
            . (is_shown_array($item_value) ? '[' . join_values($item_value) . ']' : describe_value($item_value));
    }
    return $joined_text;
}

function give_pair($first_value, $second_value)
{
    echo "(pair)";
    return [$first_value, $second_value];
}

function find_key($key_value)
{
    echo "(key $key_value)";
    return $key_value;
}

// The usual forms.
$number_pair = [1, 'two'];
[$first_item, $second_item] = $number_pair;
show_values($first_item, $second_item);
list($first_item, , $third_item) = [10, 20, 30];
show_values($first_item, $third_item);
[, $second_item] = give_pair(5, 6);
show_values($second_item);
[$first_item, $second_item,] = [7, 8, 9];
show_values($first_item, $second_item);
$whole_value = [$first_item, $second_item] = give_pair('a', 'b');
show_values($whole_value, $first_item, $second_item);
[$first_item, $second_item] = [$third_item, $fourth_item] = [1, 2];
show_values($first_item, $second_item, $third_item, $fourth_item);
echo count([$first_item, $second_item] = $number_pair), "\n";

// With keys, and in one another.
$map_point = ['x' => 3, 'y' => 4, 'at' => ['deep' => [5, 6]], 7 => 'seven'];
['x' => $point_x, 'y' => $point_y] = $map_point;
show_values($point_x, $point_y);
['at' => ['deep' => [, $deep_item]], 7 => $seven_item] = $map_point;
show_values($deep_item, $seven_item);
list('x' => $point_x, 'at' => list('deep' => list($deep_item))) = $map_point;
show_values($point_x, $deep_item);
[[$first_item, [$second_item]], $third_item] = [[1, [2]], 3];
show_values($first_item, $second_item, $third_item);
$key_name = 'y';
[$key_name => $point_y, find_key('x') => $point_x] = $map_point;
show_values($point_x, $point_y);
['7' => $seven_item, 7.0 => $other_seven] = $map_point;
show_values($seven_item, $other_seven);
[true => $true_item, false => $false_item] = ['no', 'yes'];
show_values($true_item, $false_item);

// Swapped, and what is read from what is written.
[$first_item, $second_item] = [1, 2];
[$first_item, $second_item] = [$second_item, $first_item];
show_values($first_item, $second_item);
[$first_item, $second_item, $third_item] = [$second_item, $first_item + 10, $first_item++];
show_values($first_item, $second_item, $third_item);
$swap_list = [1, 2, 3];
[$swap_list[2], $swap_list[0]] = [$swap_list[0], $swap_list[2]];
show_values($swap_list);
[$swap_list[1], $swap_list[0]] = $swap_list;
show_values($swap_list);
$own_source = [4, 5];
[$own_source, $other_item] = $own_source;
show_values($own_source, $other_item);
$own_source = [4, 5];
[$other_item, $own_source] = $own_source;
show_values($own_source, $other_item);
$own_source = [[1, 2], 3];
[[$own_source, $other_item], $third_item] = $own_source;
show_values($own_source, $other_item, $third_item);
[$first_item, $first_item] = [1, 2];
show_values($first_item);
$item_index = 0;
$index_list = [];
[$index_list[$item_index++], $index_list[$item_index++]] = [$item_index, 'b'];
show_values($index_list, $item_index);
[$first_item, $second_item] = [1, 2, print("three\n")];
show_values($first_item, $second_item);

// Into elements, new ones and ones by a name.
$made_list = [];
[$made_list[], $made_list['k'], $made_list['deep']['er'][]] = ['p', 'q', 'r'];
show_values($made_list);
$made_name = 'named_item';
[$$made_name, ${'other_' . 'named'}] = [11, 12];
show_values($named_item, $other_named);
[$made_name, $$made_name] = ['late_item', 'late'];
show_values($made_name, $late_item);
$target_list = [];
[find_key(1) => $target_list[find_key(2)], find_key(0) => $target_list[find_key(4)]] = give_pair('u', 'v');
show_values($target_list);

// In a loop.
foreach ([[1, 2], [3, 4], [5]] as [$first_item, $second_item]) {
    show_values($first_item, $second_item);
}
foreach (['a' => ['id' => 1, 'tag' => ['t']], 'b' => ['id' => 2, 'tag' => ['u']]] as $row_key => ['id' => $row_id, 'tag' => [$row_tag]]) {
    show_values($row_key, $row_id, $row_tag);
}
foreach ([[1, [2, 3]]] as list($first_item, list(, $second_item))) {
    show_values($first_item, $second_item);
}
foreach ([4, null, 'text'] as [$first_item]) {
    show_values($first_item);
}

// What isn't there, and what is no array.
[$first_item, $second_item] = [1];
show_values($first_item, $second_item);
['none' => $first_item, 5 => $second_item] = $map_point;
show_values($first_item, $second_item);
foreach ([null, true, false, 12, 1.5, 'text', ''] as $wrong_source) {
    [$first_item, $second_item] = $wrong_source;
    show_values($first_item, $second_item);
    [[$first_item]] = [$wrong_source];
    show_values($first_item);
    $kept_source = ['a' => $first_item] = $wrong_source;
    show_values($kept_source, $first_item);
}
[$first_item, $second_item] = $never_set;
show_values($first_item, $second_item);
[$first_item, $second_item] = [$never_set, 2];
show_values($first_item, $second_item);
[$never_set => $first_item, null => $second_item] = ['' => 'empty'];
show_values($first_item, $second_item);
[1.7 => $first_item] = [1, 2];
show_values($first_item);

// The array stays as it was, and what is taken is its own.
$kept_rows = [[1, 2], [3, 4]];
[$first_row, $second_row] = $kept_rows;
$first_row[] = 'more';
show_values($kept_rows, $first_row);
if ([$first_item, $second_item] = give_pair(0, 0)) {
    echo "an array is true\n";
}
$is_first = !([$first_item] = []);
show_values($is_first, $first_item);

function take_locally($given_pair)
{
    [$left_item, $right_item] = $given_pair;
    [$left_item, $right_item] = [$right_item, $left_item];
    [$given_pair, $given_pair] = $given_pair;
    return [$left_item, $right_item, $given_pair];
}

show_values(take_locally([1, 2]), take_locally(['a', 'b']));
eval('[$first_item, [$second_item]] = [1, [2]]; show_values($first_item, $second_item);');
