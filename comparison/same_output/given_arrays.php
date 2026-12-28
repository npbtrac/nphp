<?php
// The arrays the functions of epic 21, story 1 make, each given to a function
// of the script, so that it is really made: rows of different shapes, keys that
// come again, many and few values, results in the place of the last ones.
function name_type($v) {
    if ($v === null) { return 'null'; }
    if ($v === (array) $v) { return 'array'; }
    if ($v === true || $v === false) { return 'bool'; }
    if ($v === (int) $v) { return 'int'; }
    if ($v === (float) $v) { return 1 / ($v ?: 1) < 0 || (string) $v === '-0' ? 'minus' : 'float'; }
    return 'string';
}

function write_value($given_value) {
    $type_name = name_type($given_value);
    if ($type_name !== 'array') {
        return $type_name . ':' . $given_value;
    }
    $value_text = '[';
    foreach ($given_value as $inner_key => $inner_value) {
        $value_text .= name_type($inner_key) . ':' . $inner_key . '=>' . write_value($inner_value) . ', ';
    }
    return $value_text . ']';
}

function show_array($given_name, $given_array) {
    echo $given_name, ' ', count($given_array), ' ', write_value($given_array), ' ';
    $given_array[] = 'next';
    echo array_key_last($given_array), "\n";
}

function make_rows($row_count, $key_count, $id_prefix) {
    $made_rows = [];
    for ($row_index = 0; $row_index < $row_count; $row_index++) {
        $made_row = [];
        for ($key_index = 1; $key_index < $key_count; $key_index++) {
            $made_row['key' . $key_index] = $row_index * $key_index;
        }
        $made_row['id'] = $id_prefix . $row_index;
        $made_rows[] = $made_row;
    }
    return $made_rows;
}

function count_slowly($given_list) {
    $value_counts = [];
    foreach ($given_list as $given_value) {
        $value_counts[$given_value] = ($value_counts[$given_value] ?? 0) + 1;
    }
    return $value_counts;
}

// Rows of 1 to 9 keys, and 1 to 300 rows; the same variable takes each result.
$column_items = [];
foreach ([1, 2, 3, 4, 7, 8, 9, 20, 42, 43, 70, 255, 256, 300] as $row_count) {
    foreach ([2, 3, 5, 9] as $key_count) {
        foreach (['r', '', 'a long name for a row ', '0'] as $id_prefix) {
            $made_rows = make_rows($row_count, $key_count, $id_prefix);
            $column_list = array_column($made_rows, 'key1');
            $column_items = array_column($made_rows, 'key1', 'id');
            $text_list = array_column($made_rows, 'id');
            $key_list = array_keys($column_items);
            $wanted_list = $wanted_items = $wanted_texts = $wanted_keys = [];
            foreach ($made_rows as $made_row) {
                $wanted_list[] = $made_row['key1'];
                $wanted_items[$made_row['id']] = $made_row['key1'];
                $wanted_texts[] = $made_row['id'];
            }
            foreach ($wanted_items as $wanted_key => $wanted_value) {
                $wanted_keys[] = $wanted_key;
            }
            echo $row_count, ' ', $key_count, ' ', count($column_items), ' ', $column_list === $wanted_list ? 'same ' : 'other ';
            echo $column_items === $wanted_items ? 'same ' : 'other ', $text_list === $wanted_texts ? 'same ' : 'other ', $key_list === $wanted_keys ? 'same ' : 'other ';
            foreach ($made_rows as $made_row) {
                if ($column_items[$made_row['id']] !== $made_row['key1']) { echo 'missed ', $made_row['id'], ' '; }
            }
            $column_items[] = 1;
            echo array_key_last($column_items), "\n";
        }
    }
}

// Rows that differ in their keys, their order, their kinds and their room.
$mixed_rows = [
    ['id' => 'a', 'size' => 1],
    ['size' => 2, 'id' => 'b'],
    ['id' => 'c'],
    ['size' => 4],
    [],
    [1, 2],
    ['id' => 5, 'size' => 'five'],
    ['id' => 'a', 'size' => [1, 2]],
    ['id' => '7', 'size' => 1.5],
    ['id' => null, 'size' => null],
    ['id' => true, 'size' => false],
    ['id' => -3, 'size' => 'minus'],
    ['id' => '08', 'size' => 'text'],
    'no row',
    12,
    ['x' => 0, 'y' => 0, 'z' => 0, 'id' => 'wide', 'size' => 9, 'w' => 1],
];
show_array('mixed list', array_column($mixed_rows, 'size'));
show_array('mixed keys', array_column($mixed_rows, 'size', 'id'));
show_array('mixed number', array_column($mixed_rows, 1));
show_array('whole rows', array_column($mixed_rows, null, 'id'));
$linked_number = 10;
$linked_rows = [['id' => 'k', 'size' => &$linked_number], ['id' => &$linked_number, 'size' => 3]];
$linked_column = array_column($linked_rows, 'size', 'id');
$linked_number = 11;
show_array('references', $linked_column);
show_array('no rows', array_column([], 'size', 'id'));

// The same key again and again, and values that are counted.
$same_rows = [];
$shared_list = [1, 2, 3];
for ($row_index = 0; $row_index < 30; $row_index++) {
    $same_rows[] = ['id' => 'k' . $row_index % 4, 'size' => $row_index % 3 ? $shared_list : 'a long text ' . $row_index];
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $same_items = array_column($same_rows, 'size', 'id');
    $same_list = array_column($same_rows, 'size');
    $same_items['k1'][] = 4;
}
show_array('same keys', $same_items);
show_array('same list', $same_list);
show_array('shared', $shared_list);

// Counts: few and many values, equal positions, numbers and strings.
foreach ([1, 7, 8, 41, 42, 43, 50, 254, 255, 256, 600] as $value_count) {
    foreach ([1, 3, 20, 42, 43, 256, 1000] as $different_count) {
        $number_list = $name_list = $apart_list = $long_list = [];
        for ($value_index = 0; $value_index < $value_count; $value_index++) {
            $value_number = $value_index * 7 % $different_count;
            $number_list[] = $value_number;
            $name_list[] = 'n' . $value_number;
            $apart_list[] = 256 * $value_number - 512;
            $long_list[] = 'a long name ' . $value_number;
        }
        $number_counts = array_count_values($number_list);
        $name_counts = array_count_values($name_list);
        $apart_counts = array_count_values($apart_list);
        $long_counts = array_count_values($long_list);
        echo $value_count, ' ', $different_count, ' ', count($number_counts), ' ';
        echo $number_counts === count_slowly($number_list) ? 'same ' : 'other ', $name_counts === count_slowly($name_list) ? 'same ' : 'other ';
        echo $apart_counts === count_slowly($apart_list) ? 'same ' : 'other ', $long_counts === count_slowly($long_list) ? 'same ' : 'other ';
        echo $name_counts['n0'] + $apart_counts[-512] + $number_counts[0], ' ';
        echo array_sum($number_counts) + array_sum($name_counts) + array_sum($apart_counts) + array_sum($long_counts), "\n";
    }
}
show_array('mixed counts', array_count_values(['1', 1, 'a', '01', '', 'a', '-5', -5, PHP_INT_MIN, '', '9223372036854775808']));
echo write_value(array_count_values([PHP_INT_MAX, 3, PHP_INT_MAX])), "\n";
show_array('no counts', array_count_values([]));

// Keys in the place of keys: the same ones, others, and a list others hold.
$first_items = ['one' => 1, 'two' => 2, 'three' => 3];
$other_items = ['one' => 1, 'two' => 2, 'four' => 3];
$mixed_items = ['one' => 1, 2 => 2, 'four' => 3];
$held_lists = [];
$name_keys = [];
foreach ([$first_items, $first_items, $other_items, $mixed_items, $mixed_items, [4 => 1, 2 => 2, 9 => 3], $first_items, []] as $given_items) {
    $name_keys = array_keys($given_items);
    show_array('keys', $name_keys);
    $held_lists[] = $name_keys;
    $name_keys = array_keys($given_items);
    if ($name_keys) {
        $name_keys[0] = 'changed';
    }
    $name_keys = array_keys($given_items);
    show_array('keys again', $name_keys);
}
show_array('held', $held_lists);
foreach ([63, 64, 65, 200] as $key_count) {
    $many_items = [];
    for ($key_index = 0; $key_index < $key_count; $key_index++) {
        $many_items['many keys ' . $key_index] = $key_index;
    }
    for ($turn_index = 0; $turn_index < 3; $turn_index++) {
        $many_keys = array_keys($many_items);
        $many_values = array_values($many_items);
        unset($many_items['many keys ' . $turn_index]);
    }
    show_array('many keys', $many_keys);
    show_array('many values', $many_values);
}
$looked_list = [1, '1', 1.0, true, null, 'a', [], 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1];
$linked_one = 1;
$looked_list[] = &$linked_one;
foreach ([1, '1', 1.0, true, null, 'a', []] as $looked_value) {
    echo count(array_keys($looked_list, $looked_value)), ' ', count(array_keys($looked_list, $looked_value, true)), ' ';
}
echo "\n";

// Ranges: up and down, short and long, floats that end before the last one.
foreach ([[1, 1], [1, 2], [5, 1], [-3, 3], [0, 100], [100, 0], [0, 10, 3], [10, 0, 3], [PHP_INT_MAX - 2, PHP_INT_MAX], [PHP_INT_MIN, PHP_INT_MIN + 3], [3, 1, -1],
    [0.0, 1.0, 0.25], [1, 0, 0.3], [-0.0, 0.5, 0.5], [-0.0, -0.0], [0, 1, 0.1], [1.5, 4], [4, 1.5], [0.1, 0.35, 0.1], [1, 2, 0.75],
    ['a', 'e'], ['e', 'a'], ['a', 'z', 5], ['z', 'a', 5], ['A', 'z', 7], ['a', 'a'], ['1', '3'], ['1.5', '3'], ['x', 'y', 3 - 2], [' ', '~', 13]] as $range_words) {
    $made_range = range(...$range_words);
    show_array('range', $made_range);
}

// Keys that come again in an array that is written out.
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $key_name = 'key' . $turn_index % 2;
    $long_name = 'a longer name for a key ' . $turn_index % 2;
    show_array('written', [$key_name => $shared_list, $key_name => $turn_index, 'last' => $long_name, $long_name => 1, $long_name => $shared_list, $turn_index => 'n', '1' => 'one', true => 2.5]);
}
