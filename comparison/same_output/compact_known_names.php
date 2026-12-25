<?php
// `compact` whose names are known where it is written: in the call, or in
// an array a variable holds since a statement before.
function show_packed($packed_items)
{
    foreach ($packed_items as $item_name => $item_value) {
        echo $item_name, '=';
        if ($item_value === null) {
            echo 'null';
        } else {
            echo $item_value;
        }
        echo ' ';
    }
    echo '(', count($packed_items), ")\n";
}

function pack_values($first_number, $second_number)
{
    $label_text = 'n' . $first_number;
    $name_list = ['second_number', 'label_text'];
    return compact('first_number', $name_list);
}

function pack_same($first_number)
{
    $first_number = compact('first_number');
    return $first_number;
}

function pack_twice($first_number, $second_number)
{
    $name_list = ['second_number', ['first_number', 'second_number']];
    return compact('first_number', $name_list);
}

function pack_missing($first_number)
{
    if ($first_number > 5) {
        $other_number = 1;
    }
    $name_list = ['other_number', 'no_such'];
    return compact($name_list, 'first_number');
}

function pack_changed($first_number, $second_number)
{
    $name_list = ['first_number'];
    $name_list[] = 'second_number';
    return compact($name_list);
}

function pack_chosen($first_number, $second_number)
{
    $name_list = ['first_number'];
    if ($first_number > 5) {
        $name_list = ['second_number'];
    }
    return compact($name_list);
}

function pack_keyed($first_number, $second_number)
{
    $name_list = ['one' => 'first_number', 7 => 'second_number'];
    return compact($name_list);
}

function pack_odd($first_number)
{
    $GLOBALS_text = 'kept';
    $name_list = ['GLOBALS', 'this', '12', 'first_number', 'GLOBALS_text'];
    return compact($name_list);
}

function pack_null($first_number)
{
    $empty_value = null;
    $name_list = ['empty_value', 'first_number'];
    $packed_items = compact($name_list);
    unset($first_number);
    $later_items = compact($name_list);
    return [$packed_items, $later_items];
}

show_packed(pack_values(3, 4));
show_packed(pack_same(3));
show_packed(pack_twice(3, 4));
show_packed(pack_missing(3));
show_packed(pack_missing(9));
show_packed(pack_changed(3, 4));
show_packed(pack_chosen(3, 4));
show_packed(pack_chosen(9, 4));
show_packed(pack_keyed(3, 4));
show_packed(pack_odd(3));
$both_items = pack_null(5);
show_packed($both_items[0]);
show_packed($both_items[1]);

// In a loop: a variable of an earlier turn is not one of a later call.
$total_number = 0;
for ($turn_number = 0; $turn_number < 5; $turn_number++) {
    $packed_items = pack_values($turn_number, $turn_number * 2);
    $total_number += $packed_items['first_number'] + $packed_items['second_number'];
    $missing_items = pack_missing($turn_number + 3);
    $total_number += count($missing_items);
}
echo $total_number, "\n";

// The script's own variables.
$first_number = 1;
$second_number = 2;
$name_list = ['second_number', 'name_list'];
$given_items = compact('first_number', $name_list);
echo count($given_items), ' ', $given_items['second_number'], ' ', count($given_items['name_list']), "\n";
$name_list = ['unknown_name'];
$given_items = compact($name_list);
echo count($given_items), "\n";
