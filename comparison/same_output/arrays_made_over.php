<?php
// The arrays of array_merge and array_replace whose later arrays are
// written in the call, and arrays written inside others in a loop (epic
// 21, story 2): each is made in the blocks of an earlier turn's array
// where it can be, so every turn's array is looked at, its order, next key
// and pointer too. comparison/same_output runs it with PHP and in both
// modes.

function show_items($shown_items)
{
    foreach ($shown_items as $item_key => $item_value) {
        echo (int) $item_key === $item_key ? '#' : '', $item_key, '=';
        if ((array) $item_value === $item_value) {
            echo '[';
            show_items($item_value);
            echo '] ';
        } else {
            echo $item_value === null ? 'null' : $item_value, ' ';
        }
    }
}

function show_line($line_name, $shown_items)
{
    echo $line_name, ': ', count($shown_items), ' ', key($shown_items) ?? 'none', ' ';
    show_items($shown_items);
    $shown_items[] = 'next';
    echo array_key_last($shown_items), "\n";
}

set_error_handler(function ($error_level, $error_message) {
    echo 'says: ', $error_message, "\n";

    return true;
});

$number_list = [5, 6, 7, 8];
$name_items = ['k0' => 1, 'k1' => 2, 'k2' => 3];
$mixed_items = ['k0' => 1, 7 => 2, 'k2' => 3];
$holed_list = [1, 2, 3, 4];
unset($holed_list[1]);
$cut_list = [1, 2, 3];
array_pop($cut_list);
$long_names = ['a longer name' => 1, 'k1' => 2];
$no_items = [];
$moved_list = [1, 2, 3];
next($moved_list);
$moved_items = ['k0' => 1, 'k1' => 2];
next($moved_items);

for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    foreach ([$number_list, $name_items, $mixed_items, $holed_list, $cut_list, $long_names, $no_items, $moved_list, $moved_items] as $first_items) {
        $new_text = 'new' . $turn_index;
        $merged_items = array_merge($first_items, [$turn_index, $new_text]);
        show_line('listed', $merged_items);
        $merged_items = array_merge($first_items, [$turn_index], [$new_text, 3]);
        show_line('two lists', $merged_items);
        $merged_items = array_merge($first_items, ['k1' => $turn_index, 'new' => $new_text]);
        show_line('named', $merged_items);
        $merged_items = array_merge($first_items, ['k' . $turn_index => $new_text, 'k1' => $turn_index], ['k1' => 'last']);
        show_line('joined name', $merged_items);
        $merged_items = array_merge($first_items, [$new_text => $turn_index]);
        show_line('variable name', $merged_items);
        $merged_items = array_merge($first_items, [$turn_index => $new_text]);
        show_line('variable number', $merged_items);
        $merged_items = array_merge($first_items, ['a much longer name' => $turn_index, '12' => $new_text]);
        show_line('long name', $merged_items);
        $replaced_items = array_replace($first_items, [$turn_index => $new_text]);
        show_line('replaced number', $replaced_items);
        $replaced_items = array_replace($first_items, [$turn_index, $new_text]);
        show_line('replaced list', $replaced_items);
        $replaced_items = array_replace($first_items, [1 => $turn_index], ['k1' => $new_text]);
        show_line('replaced mixed', $replaced_items);
        $replaced_items = array_replace($first_items, ['k' . $turn_index => $new_text], ['k0' => 9]);
        show_line('replaced names', $replaced_items);
        $replaced_items = array_replace($first_items, [30 => $turn_index]);
        show_line('replaced far', $replaced_items);
    }
}

// The result takes the place of what the call reads.
$own_items = $name_items;
$own_list = $number_list;
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $own_items = array_merge($own_items, ['k1' => $own_items['k0'] + $turn_index, 'own' => $own_items]);
    $own_items['own'] = count($own_items['own']);
    $own_list = array_merge($own_list, [count($own_list), $own_list[1]]);
    $own_list = array_replace($own_list, [$turn_index => $own_list[$turn_index] + 1]);
    $kept_list = $own_list;
}
show_line('own items', $own_items);
show_line('own list', $own_list);
show_line('kept list', $kept_list);

// Keys PHP converts, warns of or refuses.
$key_values = [true, 2.0, null, '5', '05', 1.5, 'k1', -1, ''];
foreach ($key_values as $key_value) {
    $merged_items = array_merge($name_items, [$key_value => $turn_index]);
    show_line('converted', $merged_items);
    $replaced_items = array_replace($number_list, [$key_value => $turn_index]);
    show_line('converted too', $replaced_items);
}

// Keys of a text and what comes after it: a number of any size, a string
// and what PHP makes one of.
$end_values = [0, 7, 42, 999, 9999, 10000, 123456, 1234567, 99999999, 100000000, -1, -42, PHP_INT_MIN, 1.5, 2.0, '', '5', 'k', 'abcde', 'abcdef', 'abcdefg', "\0", null, true, false];
foreach ($end_values as $end_index => $end_value) {
    $merged_items = array_merge($name_items, ['k' . $end_value => $end_index, 'k1' => 'other', 'name' . $end_value => 'last']);
    show_line('ended', $merged_items);
    $replaced_items = array_replace($name_items, ['k' . $end_value => $end_value], ['kk' . $end_value => $end_index, 'k0' => 1]);
    show_line('ended too', $replaced_items);
    $replaced_items = array_replace($number_list, ['k' . $end_value => $end_index]);
    show_line('ended list', $replaced_items);
    $merged_items = array_merge($name_items, ['longer' . $end_value => $end_index, 'much longer ' . $end_value => 1]);
    show_line('ended long', $merged_items);
    $merged_items = array_merge($name_items, ['5' . $end_value => $end_index, 'k' . $end_index => $end_value, 'k' . $end_index => 'twice']);
    show_line('ended digit', $merged_items);
}

// Values that are arrays, references and variables with no value.
$shared_number = 5;
$shared_items = ['k0' => &$shared_number, 'k1' => 2];
for ($turn_index = 0; $turn_index < 2; $turn_index++) {
    $merged_items = array_merge($shared_items, ['k1' => $turn_index]);
    $shared_number++;
    show_line('shared', $merged_items);
    $merged_items = array_merge($name_items, ['k1' => $shared_number, 'all' => $number_list]);
    show_line('inner', $merged_items);
    $merged_items = array_merge($name_items, ['k1' => $missing_value, 'k2' => $turn_index]);
    show_line('missing', $merged_items);
    $merged_items = array_merge($name_items, ['k' . $number_list => $turn_index]);
    show_line('array name', $merged_items);
}
unset($shared_items, $shared_number);

// Arrays written inside others.
$old_items = [];
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $new_text = 't' . $turn_index;
    $setting_items = [
        'size' => ['height' => $turn_index, 'width' => 7],
        'names' => ['n' . $turn_index, $new_text],
        'deep' => ['one' => ['two' => [$turn_index, 'x' . $turn_index]], 'same' => [1, 2]],
        'level' => $turn_index,
    ];
    show_line('nested', $setting_items);
    if ($turn_index === 1) {
        // Another one uses the whole array, then only one inside.
        $old_items[] = $setting_items;
    }
    if ($turn_index === 2) {
        $old_items[] = $setting_items['deep'];
        $setting_items['size']['height'] = 'changed';
        $setting_items['names'][] = 'added';
        unset($setting_items['deep']['one']);
    }
}
show_line('old', $old_items);

// The array's own values, and a handler that looks at it meanwhile.
$own_items = ['inner' => ['count' => 1, 'text' => 'a'], 'other' => [1]];
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $own_items = [
        'inner' => ['count' => $own_items['inner']['count'] + 1, 'text' => $own_items['inner']['text'] . 'b'],
        'other' => [$own_items['other'][0] * 2],
    ];
    show_line('own', $own_items);
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $own_items = ['inner' => ['whole' => $own_items, 'turn' => $turn_index], 'other' => [$turn_index]];
}
show_line('grown', $own_items);

$seen_items = ['inner' => ['first' => 0], 'last' => [0]];
set_error_handler(function ($error_level, $error_message) {
    global $seen_items;
    echo 'says: ', $error_message, ' ';
    show_line('seen', $seen_items);

    return true;
});
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $seen_items = ['inner' => ['first' => $turn_index], 'last' => ['n' . $number_list]];
    $seen_items = ['inner' => ['first' => $turn_index], 'last' => [$never_set]];
    $seen_items = ['inner' => [$turn_index, $never_set], 'last' => [$turn_index]];
}
show_line('seen', $seen_items);
restore_error_handler();

// References to an element, an inner array and the array itself.
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $held_items = ['inner' => ['first' => $turn_index], 'last' => [$turn_index, 2]];
    if ($turn_index === 0) {
        $held_inner = &$held_items['inner'];
    }
    if ($turn_index === 1) {
        $held_inner['first'] = 'through';
        $held_value = &$held_items['last'][1];
    }
    if ($turn_index === 2) {
        $held_value = 'far';
    }
    show_line('held', $held_items);
}
unset($held_items, $held_inner, $held_value);
$walked_items = ['inner' => ['a' => 1, 'b' => 2]];
for ($turn_index = 0; $turn_index < 2; $turn_index++) {
    $walked_items = ['inner' => ['a' => $turn_index, 'b' => 2]];
    foreach ($walked_items['inner'] as $walked_key => &$walked_value) {
        $walked_value .= '!';
        $walked_items = ['inner' => ['a' => $walked_key, 'b' => $turn_index]];
    }
    unset($walked_value);
    show_line('walked', $walked_items);
}

// array_push and array_pop of every kind.
$stack_items = [];
$other_stack = $stack_items;
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $pushed_count = array_push($stack_items, $turn_index);
    $pushed_count += array_push($stack_items, 'p' . $turn_index, $turn_index + 0.5, [$turn_index]);
    array_push($other_stack, $stack_items, $turn_index);
    $popped_value = array_pop($stack_items);
    $popped_number = array_pop($other_stack);
    echo $pushed_count, ' ', $popped_value[0], ' ', $popped_number, ' ', count($other_stack), ' ';
    $popped_value = array_pop($stack_items);
    $turn_index === 5 ? $copied_stack = $stack_items : null;
    echo $popped_value, ' ', array_pop($stack_items), "\n";
}
show_line('stack', $stack_items);
show_line('copied stack', $copied_stack);
$stack_items = ['a' => 1, 5 => 2];
for ($turn_index = 0; $turn_index < 5; $turn_index++) {
    array_push($stack_items, $turn_index);
    echo array_pop($stack_items) ?? 'none', ' ', $turn_index % 2 ? array_pop($stack_items) ?? 'none' : '-', ' ', count($stack_items), "\n";
}
show_line('table stack', $stack_items);

// Keys that rise, that don't, and that are there twice.
$key_lists = [
    ['n1', 'n2', 'n10', 'n20', 'n100'], ['n1', 'n10', 'n2', 'n20'], ['b', 'a', 'c', 'd', 'b'],
    [1, 5, 9, 20, 21, 30], [1, 5, 9, 7, 20, 21], [-5, -4, 0, 9], [3, 3], [PHP_INT_MIN, 1, 2, 3, 4], ['a', 'b', 'b', 'c'],
    ['zz', 'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'zz'], [9, 1, 2, 3, 4, 5, 6, 7, 8, 9], ['x', 'y', 'xy', 'yx', 'xyz'],
];
foreach ($key_lists as $key_list) {
    show_line('combined', array_combine($key_list, array_keys($key_list)));
    show_line('filled', array_fill_keys($key_list, 'v'));
    show_line('flipped', array_flip($key_list));
}
