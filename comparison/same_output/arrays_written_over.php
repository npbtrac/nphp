<?php
// Arrays written over the one a variable had (epic 21, story 2): what the
// old one held is let go of as the new values are written, eight a step,
// whatever it is and wherever it is; what the new one is made of may be in
// the old one; and a handler that looks at the variable during the call
// sees the old one. comparison/same_output runs it with PHP and in both
// modes.

function show_items($shown_items)
{
    foreach ($shown_items as $item_key => $item_value) {
        echo $item_key, '=';
        if ((array) $item_value === $item_value) {
            echo '[';
            show_items($item_value);
            echo '] ';
        } else {
            echo $item_value ?? 'null', ' ';
        }
    }
}

function show_line($line_name, $shown_items)
{
    echo $line_name, ' ', count($shown_items), ': ';
    show_items($shown_items);
    $shown_items[] = 'x';
    echo array_key_last($shown_items), "\n";
}

$name_list = [];
$number_list = [];
for ($item_index = 0; $item_index < 21; $item_index++) {
    $name_list[] = 'n' . $item_index;
    $number_list[] = $item_index * 3;
}
$name_items = array_combine($name_list, $number_list);

foreach ([12, 13, 16, 17, 20, 21] as $item_count) {
    $few_numbers = array_slice($number_list, 0, $item_count);
    $few_names = array_slice($name_list, 0, $item_count);
    $few_items = array_slice($name_items, 0, $item_count);
    foreach ([0, 5, 8, $item_count - 2, $item_count - 1] as $block_place) {
        foreach (['text' . $item_count, [$item_count, 'in' . $block_place], null, 1.5] as $old_value) {
            // The old value is held elsewhere too, and nowhere else.
            $new_list = $few_numbers;
            $new_list[$block_place] = $old_value;
            $new_list = array_merge($few_numbers, []);
            $new_list = array_replace($few_numbers, [$block_place => $old_value]);
            $new_list = array_replace($few_numbers, [1 => 'one' . $block_place]);
            $new_list[$block_place] = [$block_place . 'only'];
            $new_list = array_fill(0, $item_count, $block_place);
            $new_list[$block_place] = 'only' . $block_place;
            $new_list = array_fill(0, $item_count, 'fill' . $block_place);
            $new_list = array_flip($few_numbers);
            $new_list = $few_numbers;
            $new_items = array_combine($few_names, $few_numbers);
            $new_items['n' . $block_place] = $old_value;
            $new_items = array_fill_keys($few_names, $block_place);
            $new_items['n' . $block_place] = $old_value;
            $new_items = array_flip($few_names);
            $new_items['n' . $block_place] = [$old_value, $new_items];
            $new_items = array_merge($few_items, ['n' . $block_place => 'new' . $block_place, 'last' => $old_value]);
            $new_items = array_replace($few_items, ['n1' => $block_place]);
            $new_items['n' . $block_place] = $old_value;
            $new_items = array_combine($few_names, $few_names);
        }
    }
    show_line('list', $new_list);
    show_line('table', $new_items);
    show_items([$old_value]);
}

// What the new one is made of is in the old one alone.
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $own_items = array_fill(0, 14, $turn_index);
    $own_items[3] = array_fill(0, 14, 'inner' . $turn_index);
    $own_items[13] = array_combine($name_list, $number_list);
    $own_items = array_replace($own_items[3], [2 => count($own_items[13])]);
    show_line('from inside', $own_items);
    $own_items = array_fill(0, 14, $turn_index);
    $own_items[12] = array_fill(0, 12, ['deep' . $turn_index]);
    $own_items[1] = [$turn_index, 'end' . $turn_index];
    $own_items = array_merge($own_items[12], $own_items[1]);
    show_line('from both', $own_items);
    $own_items[5] = array_fill_keys($name_list, 'v' . $turn_index);
    $own_items[6] = array_keys($own_items[5]);
    $own_items = array_combine($own_items[6], $own_items[5]);
    show_line('from keys', $own_items);
    $own_items['n4'] = ['a' => $name_items, 'b' => ['n3' => [$turn_index], 'n5' => 'b' . $turn_index]];
    $own_items = array_merge($own_items['n4']['a'], $own_items['n4']['b']);
    show_line('from tables', $own_items);
}

// The old array is there until the call is done.
set_error_handler(function ($error_level, $error_message) {
    global $seen_items;
    echo 'says ', $error_message, ', has ', count($seen_items), ' ', $seen_items[0] ?? 'none', "\n";

    return true;
});
$wrong_names = $name_list;
$wrong_names[20] = [1];
$wrong_numbers = $number_list;
$wrong_numbers[20] = 1.5;
$many_names = array_merge($name_list, $name_list, $name_list, $name_list);
$many_names[] = [2];
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $seen_items = array_fill(0, 21, $turn_index);
    $seen_items = array_flip($wrong_numbers);
    $seen_items = array_fill(0, 21, 'text' . $turn_index);
    $seen_items = array_combine($wrong_names, $number_list);
    $seen_items = array_combine($wrong_names, $number_list);
    $seen_items = array_fill_keys($wrong_names, $turn_index);
    $seen_items = array_fill_keys($many_names, [$turn_index]);
    $seen_items = array_fill_keys($many_names, $turn_index);
    show_line('seen', $seen_items);
}
