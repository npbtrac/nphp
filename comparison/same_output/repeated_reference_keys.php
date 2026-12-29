<?php
// `[...]` with a key it has already as a reference: the element is
// replaced and the variable stays as it is, where `$array[key] = value`
// writes through.

function show_items($shown_items)
{
    foreach ($shown_items as $item_key => $item_value) {
        echo $item_key, '=', $item_value === (array) $item_value ? 'Array' : $item_value, ' ';
    }
    echo "\n";
}

function pick_key($key_number)
{
    return $key_number === 0 ? 'k' : 'n' . $key_number;
}

// A string key.
$held_value = 1;
$made_items = ['k' => &$held_value, 'k' => 8];
echo $held_value, ': ';
show_items($made_items);
$made_items['k'] = 9;
echo $held_value, ': ';
show_items($made_items);

// A whole number, in a list, in a table and as PHP reads other keys.
$made_items = [&$held_value, 0 => 'new'];
echo $held_value, ': ';
show_items($made_items);
$made_items = [&$held_value, 'b', 1 => 'second', 0 => 'first', 'next'];
echo $held_value, ': ';
show_items($made_items);
$made_items = [7 => &$held_value, 'k' => 'text', 7 => 'seven', 'after'];
echo $held_value, ': ';
show_items($made_items);
$made_items = [-3 => &$held_value, -3 => 'below', 'after'];
echo $held_value, ': ';
show_items($made_items);
$made_items = [1 => &$held_value, '1' => 'text', true => 'yes', 'last'];
echo $held_value, ': ';
show_items($made_items);
$made_items = ['' => &$held_value, '' => 'empty'];
echo $held_value, ': ';
show_items($made_items);

// Keys and values that are worked out.
$text_key = 'k';
$number_key = 4;
$other_value = 'other';
$made_items = [$text_key => &$held_value, $number_key => &$held_value, $text_key => $other_value, $number_key => $other_value . '!'];
echo $held_value, ': ';
show_items($made_items);
$made_items = [pick_key(0) => &$held_value, pick_key(1) => 'one', pick_key(0) => $held_value + 1];
echo $held_value, ': ';
show_items($made_items);
$made_items = ['a long key that no word holds' => &$held_value, 'a long key that no word holds' => [1, 2]];
echo $held_value, ': ';
show_items($made_items);

// After a spread.
$source_items = ['k' => &$held_value, 'm' => 'kept'];
$made_items = [...$source_items, 'k' => 5];
echo $held_value, ': ';
show_items($made_items);
show_items($source_items);
$made_items = [...$source_items, 'k' => 5, 'm' => 6, 'n' => 7];
echo $held_value, ': ';
show_items($made_items);
$source_list = [&$held_value, 'kept'];
$made_items = [...$source_list, 0 => 'first', 1 => 'second'];
echo $held_value, ': ';
show_items($made_items);
show_items($source_list);
$made_items = ['k' => 'before', ...$source_items, ...$source_list, 'k' => 'after', 0 => 'zero', $number_key => 'four'];
echo $held_value, ': ';
show_items($made_items);
show_items($source_items);
show_items($source_list);

// What the element had before is a reference still for the others.
$source_items['k'] = 2;
echo $held_value, ': ';
show_items($made_items);

// A reference in the place of a reference, and of a value.
$second_value = 20;
$made_items = ['k' => &$held_value, 'k' => &$second_value];
$made_items['k'] = 21;
echo $held_value, ' ', $second_value, "\n";
$made_items = ['k' => &$held_value, 'k' => 'plain', 'k' => &$second_value];
$made_items['k'] = 22;
echo $held_value, ' ', $second_value, "\n";
$made_items = [...$source_items, 'k' => &$second_value, 'm' => 'new'];
$made_items['k'] = 23;
echo $held_value, ' ', $second_value, "\n";

// The value may be the variable's own, and the array the variable's.
$made_items = ['k' => &$held_value, 'k' => $held_value];
$made_items['k'] = 'mine';
echo $held_value, "\n";
$own_items = ['k' => 1, 'm' => 2];
$own_items = ['k' => &$own_items, 'k' => 3, 'm' => 4];
show_items($own_items);

// Others stay references, and so does an element of an element.
$made_items = ['a' => &$held_value, 'b' => &$second_value, 'a' => 'replaced'];
$made_items['a'] = 'changed';
$made_items['b'] = 24;
echo $held_value, ' ', $second_value, "\n";
$inner_items = ['in' => &$held_value];
$made_items = ['k' => &$inner_items, 'k' => ['in' => 'other']];
$made_items['k']['in'] = 'changed';
echo $held_value, ' ', $inner_items['in'], "\n";

// More elements than a small table has.
$made_items = [
    'a' => &$held_value, 'b' => 2, 'c' => 3, 'd' => 4, 'e' => 5, 'f' => 6, 'g' => 7,
    'h' => 8, 'i' => 9, 'j' => &$second_value, 'k' => 11, $text_key => 12, 'a' => 13, 'j' => 14,
];
echo $held_value, ' ', $second_value, ': ';
show_items($made_items);

// Again and again, into the variable that has the array of before.
function make_often($turn_count)
{
    $own_value = 'own';
    $value_total = 0;
    for ($turn_number = 0; $turn_number < $turn_count; $turn_number++) {
        $turn_items = ['k' => &$own_value, 'm' => $turn_number, 'k' => $turn_number];
        $value_total += $turn_items['k'] + $turn_items['m'];
        $turn_items = [...$turn_items, 'x' => &$own_value, 'x' => $turn_number];
        $value_total += $turn_items['x'];
        $turn_list = [&$own_value, $turn_number, 0 => $turn_number, 1 => &$own_value];
        $value_total += $turn_list[0];
    }
    $turn_list[1] = $own_value . ' changed';
    return $own_value . ' ' . $value_total;
}
echo make_often(300), "\n";

// A parameter that is a reference, and code from `eval`.
function add_defaults(&$given_value, $given_items)
{
    return [...$given_items, 'size' => &$given_value, 'size' => 'large'];
}
$given_size = 'small';
show_items(add_defaults($given_size, ['size' => 'none', 'color' => 'red']));
echo $given_size, "\n";
echo eval('$held_value = 1; $made_items = ["k" => &$held_value, 5 => &$held_value, "k" => 8, 5 => 9];
    return $held_value . $made_items["k"] . $made_items[5];'), "\n";
echo eval('$made_items = [...$source_items, "k" => 7, ...$source_list, 0 => 6];
    return $held_value . $made_items["k"] . $made_items[0];'), "\n";

// `$array[key] = value` writes through as before, in every kind of array.
$written_items = ['k' => &$held_value, 3 => &$second_value];
$written_items['k'] = 'through';
$written_items[3] = 'too';
echo $held_value, ' ', $second_value, "\n";
$written_items[$text_key] = 'by a variable';
$written_list = [&$second_value];
$written_list[0] = 'by a number';
echo $held_value, ' ', $second_value, "\n";
$copied_items = [...$source_items];
$copied_items['k'] = 'by a copy';
echo $held_value, "\n";
