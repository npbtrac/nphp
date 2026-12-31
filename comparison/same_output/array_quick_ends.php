<?php
// `$row[] = <value>` at the end of arrays that have keys of their own, keys
// a small array does not have, and sums with `null` and booleans: each has
// a short way, which must give what the long one does.

function show_row(string $row_name, array $row_items): void
{
    echo $row_name, ': ', count($row_items), ' ';
    foreach ($row_items as $row_key => $row_item) {
        echo is_string($row_key) ? '"' . $row_key . '"' : $row_key, '=', var_export($row_item, true), ' ';
    }
    echo "\n";
}

// Every kind of value, with room and without it.
$value_items = [null, false, true, 7, -1.5, 'text', str_repeat('long text ', 4), [1, 2], ['a' => 'b']];
foreach ([0, 1, 2, 3, 6, 7, 8, 15, 16, 17] as $start_count) {
    $keyed_items = ['name' => 'first'];
    for ($item_index = 0; $item_index < $start_count; $item_index++) {
        $keyed_items['key' . $item_index] = $item_index;
    }
    foreach ($value_items as $value_item) {
        $keyed_items[] = $value_item;
        $keyed_items[] = 3;
    }
    show_row("start $start_count", $keyed_items);
    echo isset($keyed_items[1]) ? 'has 1' : 'no 1', ' ', isset($keyed_items['key0']) ? 'has key0' : 'no key0', "\n";
}

// The next key: after keys below 0, taken out, and the largest there is.
$next_items = [-5 => 'a', 'k' => 'b'];
$next_items[] = 1;
$next_items[] = 2;
show_row('below 0', $next_items);
$next_items = ['k' => 'b', 9 => 'c'];
unset($next_items[9]);
$next_items[] = 1;
show_row('taken out', $next_items);
array_pop($next_items);
$next_items[] = true;
show_row('popped', $next_items);
$next_items = ['k' => 1, PHP_INT_MAX - 1 => 2];
$next_items[] = 3;
show_row('largest', $next_items);
$next_items = ['k' => 1, PHP_INT_MIN => 2];
$next_items[] = 3;
show_row('least', $next_items);

// Shared, referred to, walked and constant arrays.
$first_items = ['a' => 1, 'b' => 2];
$second_items = $first_items;
$second_items[] = 3;
show_row('first', $first_items);
show_row('second', $second_items);
$linked_items = &$first_items;
$linked_items[] = null;
$linked_items[] = 'x';
show_row('linked', $first_items);
unset($linked_items);
foreach ($first_items as $walked_key => $walked_item) {
    $first_items[] = $walked_item;
}
show_row('walked', $first_items);
foreach ($second_items as $walked_key => &$linked_item) {
    if (count($second_items) < 12) {
        $second_items[] = 5;
    }
    $linked_item = $walked_key;
}
unset($linked_item);
show_row('by reference', $second_items);
$self_items = ['k' => 1];
$self_items[] = $self_items;
$self_items[] = $self_items['k'];
$self_items[] = $unset_value ?? null;
show_row('itself', $self_items);
$given_value = ($self_items[] = 12) + 1;
echo $given_value, "\n";

// A reference is not the value of what is appended.
$source_value = 5;
$source_link = &$source_value;
$copied_items = ['k' => 1];
$copied_items[] = $source_link;
$source_value = 6;
show_row('copied', $copied_items);

// Emptied and filled again, as a list and with keys, after a key was
// looked for and not found.
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $filled_items = [1, 2, 3];
    $filled_items['none' . $turn_index] = $turn_index;
    echo isset($filled_items[4]) ? 'yes' : 'no', isset($filled_items[3]) ? 'yes' : 'no', ' ';
    $filled_items[] = 'new';
    $filled_items[] = $turn_index;
    echo isset($filled_items[4]) ? 'yes' : 'no', isset($filled_items[3]) ? 'yes' : 'no', ' ';
    echo $filled_items[3], ' ', $filled_items[4], "\n";
}

// Keys looked for in tables of 1 to 6 places: short, long, empty, and like
// a whole number; some taken out.
$looked_keys = ['', 'a', 'ab', 'abc', 'abcd', 'abcdefg', 'abcdefgh', str_repeat('k', 30), '0', '1', '01', '-1', "a\0", "\0"];
$held_items = [];
foreach (['a', 'abcdefg', 1, '', "a\0", str_repeat('k', 30)] as $held_index => $held_key) {
    $held_items[$held_key] = $held_index;
    echo count($held_items), ':';
    foreach ($looked_keys as $looked_key) {
        echo ' ', $held_items[$looked_key] ?? 'none', isset($held_items[$looked_key]) ? '+' : '-',
            array_key_exists($looked_key, $held_items) ? '+' : '-';
    }
    echo "\n";
}
foreach (['', 'a', 'abcdefg'] as $taken_key) {
    unset($held_items[$taken_key]);
    foreach ($looked_keys as $looked_key) {
        echo ' ', $held_items[$looked_key] ?? 'none';
    }
    echo "\n";
}
// A whole number whose bytes are those of a short string's word.
$short_word = ord('a') << 8 | 3;
$word_items = ['x' => 1, $short_word => 'number'];
var_dump(isset($word_items['a']), $word_items[$short_word]);
unset($word_items[$short_word]);
$word_items['a'] = 'string';
var_dump(isset($word_items[$short_word]), $word_items['a']);

// `null` and booleans in sums, with every other kind of number.
$left_items = [null, false, true, 3, -2, 0, 2.5, -0.0, '4', '1.5', PHP_INT_MAX, PHP_INT_MIN];
foreach ($left_items as $left_item) {
    foreach ($left_items as $right_item) {
        echo var_export($left_item + $right_item, true), ' ', var_export($left_item - $right_item, true), ' ',
            var_export($left_item * $right_item, true), ' ';
        if ((float) $right_item != 0.0) {
            echo var_export($left_item / $right_item, true), ' ';
        }
        if ((int) $right_item !== 0) {
            echo var_export($left_item % $right_item, true), ' ';
        }
        echo var_export($left_item | $right_item, true), "\n";
    }
}
$sum_total = 1;
$sum_total += null;
$sum_total += true;
$sum_total -= false;
$sum_total *= true;
var_dump($sum_total, -true, -null, +false, null + null, true + true);
foreach ([null, true, false] as $power_item) {
    var_dump($power_item ** 2, 2 ** $power_item);
}

// No key is left after the largest: PHP stops, and nphp must too.
$next_items = ['k' => 1, PHP_INT_MAX - 1 => 2];
$next_items[] = 3;
$next_items[] = 4;
echo "not reached\n";
