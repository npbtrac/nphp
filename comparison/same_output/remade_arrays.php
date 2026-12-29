<?php
// The same variables made again and again of each other, of arrays written
// in the call and of what a function gives (epic 21, story 2), where a
// block is used again only when nothing else holds the array.
// comparison/same_output runs it with PHP and in both modes.

function show_items($shown_items)
{
    foreach ($shown_items as $item_key => $item_value) {
        echo (int) $item_key === $item_key ? '#' : '', $item_key, '=';
        if ((array) $item_value === $item_value) {
            echo '[';
            show_items($item_value);
            echo '] ';
        } else {
            echo $item_value ?? 'null', ' ';
        }
    }
}

function show_line($shown_items)
{
    echo count($shown_items), ' ', key($shown_items) ?? 'none', ' ';
    show_items($shown_items);
    $shown_items[] = 'x';
    echo array_key_last($shown_items), "\n";
}

function make_items($turn_index, $given_items)
{
    $own_items = ['a' => [1]];
    for ($step_index = 0; $step_index < 4; $step_index++) {
        $own_items = array_merge($given_items, [$step_index => $turn_index, 'a' => [$step_index, 'n' . $turn_index]]);
        $own_items = array_replace($own_items, ['a' => $own_items['a'], 'b' . $step_index => $own_items]);
        array_push($own_items, $step_index, [$turn_index]);
        $popped_items = array_pop($own_items);
    }
    $own_items['popped'] = $popped_items;

    return $own_items;
}

$name_items = ['k0' => 1, 'k1' => 2, 'name' => 3];
$holed_list = [1, 2, 3, 4];
unset($holed_list[1]);
$first_items = ['a' => [1]];
$second_items = [];
$kept_items = [];
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $name_text = 't' . $turn_index;
    $first_items = array_merge($name_items, [$turn_index + 0.0 => $turn_index]);
    show_line($first_items);
    $second_items = array_merge($first_items, ['0' => $name_text, 'a long key name' => $holed_list, 'k' . $turn_index => $name_items]);
    show_line($second_items);
    $first_items = array_replace_recursive($second_items, ['a long key name' => [$turn_index], 'k1' => [2.5, null]]);
    show_line($first_items);
    if ($turn_index % 2 === 0) {
        $kept_items[] = $first_items;
        next($first_items);
    }
    $second_items = [$first_items, 'inner' => ['k' => $name_text, 'list' => [$turn_index, $turn_index > 2]]];
    show_line($second_items);
    $first_items = array_merge_recursive($second_items, ['inner' => ['k' => $turn_index]]);
    show_line($first_items);
    show_line(make_items($turn_index, $turn_index < 3 ? $name_items : $holed_list));
}
show_line($kept_items);
