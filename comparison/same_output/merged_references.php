<?php
// Elements that are references where arrays are joined (epic 21, story 2):
// the new array gets the later value in the reference's place, and the
// variable keeps its own. And arrays joined with one they hold, which is
// no recursion. comparison/same_output runs it with PHP and in both modes.

function show_items($shown_items)
{
    foreach ($shown_items as $item_key => $item_value) {
        echo $item_key, '=';
        if ((array) $item_value === $item_value) {
            echo '[';
            show_items($item_value);
            echo '] ';
        } else {
            echo $item_value, ' ';
        }
    }
}

function show_line($line_name, $shown_items, $kept_value)
{
    echo $line_name, ': ', $kept_value, ' | ';
    show_items($shown_items);
    echo "\n";
}

$number_list = [1, 2];
$other_items = ['k1' => 9];
$shared_value = 1;
$shared_items = ['k1' => &$shared_value, 'z' => 1];
$shared_list = [&$shared_value, 2];
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $joined_items = array_merge($shared_items, $other_items);
    show_line('merged', $joined_items, $shared_value);
    $joined_items['k1'] = 77;
    show_line('written', $joined_items, $shared_value);
    $joined_items = array_merge($shared_items, ['k1' => $turn_index]);
    show_line('merged written', $joined_items, $shared_value);
    $joined_items = array_merge($shared_items, ['a' => 1, 'k1' => $turn_index, ...$number_list]);
    show_line('merged spread', $joined_items, $shared_value);
    $joined_items = array_merge($shared_items, ['k1' => 5], ['k1' => $turn_index]);
    show_line('merged two', $joined_items, $shared_value);
    $joined_items = array_merge($other_items, $shared_items, $other_items);
    show_line('merged between', $joined_items, $shared_value);
    $joined_items = array_merge($shared_list, $shared_list, $other_items);
    show_line('merged lists', $joined_items, $shared_value);
    $joined_items = [...$shared_items, ...$other_items];
    show_line('spread', $joined_items, $shared_value);
    $joined_items = array_replace($shared_items, $other_items);
    show_line('replaced', $joined_items, $shared_value);
    $joined_items = array_replace($shared_list, [$turn_index]);
    show_line('replaced list', $joined_items, $shared_value);
    $joined_items = array_replace_recursive(['a' => $shared_items], ['a' => ['k1' => $turn_index]]);
    show_line('replaced inside', $joined_items, $shared_value);
    $joined_items = array_merge_recursive($shared_items, ['k1' => [$turn_index]]);
    show_line('merged inside', $joined_items, $shared_value);
    // The later one's reference stays one.
    $joined_items = array_merge($other_items, $shared_items);
    $joined_items['k1'] = $turn_index + 20;
    show_line('taken', $joined_items, $shared_value);
}

// Each result holds the one before it.
$grown_items = ['a' => [1]];
$joined_items = ['a' => [1]];
for ($turn_index = 0; $turn_index < 5; $turn_index++) {
    $grown_items = array_replace_recursive($grown_items, [$turn_index, $grown_items]);
    show_line('grown', $grown_items, $turn_index);
    $later_items = [$turn_index, $joined_items];
    $joined_items = array_replace_recursive($joined_items, $later_items);
    show_line('grown later', $joined_items, $turn_index);
}
$inner_items = ['k' => [1]];
show_line('same inside', array_replace_recursive(['k' => $inner_items], ['k' => ['k' => $inner_items]]), 0);
show_line('same deeper', array_replace_recursive(['x' => $inner_items], ['x' => ['k' => $inner_items]]), 0);
show_line('same merged', array_merge_recursive(['k' => ['k' => $inner_items]], ['k' => $inner_items]), 0);
