<?php
// Small functions that read and write $GLOBALS, called where their bodies
// are copied: in the script's own loops, where each step is one on the
// script's variable itself, and in another function. Variables with no
// value, values that are no whole number, a sum too large for one, an
// array changed where it is, a string, and a name worked out.
function show_value($shown_value)
{
    if ($shown_value === null) {
        echo 'null';
    } elseif ($shown_value === (array) $shown_value) {
        echo '[';
        foreach ($shown_value as $shown_key => $inner_value) {
            echo $shown_key, '=>';
            show_value($inner_value);
            echo ',';
        }
        echo ']';
    } elseif ($shown_value === (int) $shown_value) {
        echo 'int ', $shown_value;
    } elseif ($shown_value === (float) $shown_value) {
        echo 'float ', $shown_value;
    } else {
        echo '"', $shown_value, '"';
    }
}
function show_values(...$shown_items)
{
    foreach ($shown_items as $shown_value) {
        show_value($shown_value);
        echo ' ';
    }
    echo "\n";
}
function add_plain_total($added_value)
{
    $GLOBALS['plain_total'] += $added_value;
}
function join_plain_text($added_value)
{
    $GLOBALS['plain_text'] .= $added_value;
    return $GLOBALS['plain_text'];
}
function store_list_item($item_key, $item_value)
{
    $GLOBALS['item_list'][$item_key] = $item_value;
}
function append_list_item($item_value)
{
    $GLOBALS['item_list'][] = $item_value;
    return count($GLOBALS['item_list']);
}
function read_list_item($item_key)
{
    return $GLOBALS['item_list'][$item_key];
}
function add_named_total($added_number)
{
    $total_name = 'total_' . $added_number % 3;
    $GLOBALS[$total_name] += $added_number;
}
function add_chosen_total($total_name, $added_number)
{
    $GLOBALS[$total_name] += $added_number;
    return $GLOBALS[$total_name];
}
function double_plain_total()
{
    $GLOBALS['plain_total'] += $GLOBALS['plain_total'];
    return $GLOBALS['plain_total'] * 2;
}
function drop_plain_total()
{
    unset($GLOBALS['plain_total']);
}
function call_them_all($given_number)
{
    add_plain_total($given_number);
    store_list_item($given_number % 2, $given_number);
    add_named_total($given_number);
    return read_list_item($given_number % 2) + append_list_item($given_number);
}

$plain_total = 0;
$plain_text = '';
$item_list = [];
$total_0 = 0;
$total_1 = 0;
$total_2 = 0;
$given_total = 0;
for ($turn_index = 0; $turn_index < 7; $turn_index++) {
    add_plain_total($turn_index);
    store_list_item($turn_index % 4, $turn_index * 3);
    add_named_total($turn_index);
    $given_total += read_list_item($turn_index % 4);
    $kept_value = $turn_index;
    store_list_item('kept', $kept_value);
    $kept_value += 100;
}
echo $plain_total, ' ', $given_total, ' ', $total_0, ' ', $total_1, ' ', $total_2, "\n";
show_values($item_list);

// Other types, and a sum past the largest whole number.
add_plain_total(1.5);
show_values($plain_total);
add_plain_total('4');
show_values($plain_total);
$plain_total = PHP_INT_MAX;
add_plain_total(1);
show_values($plain_total);
$plain_total = [1, 2];
add_plain_total([5, 6, 7]);
show_values($plain_total);
$plain_total = 3;
show_values(double_plain_total(), $plain_total);
echo join_plain_text('a'), join_plain_text(5), join_plain_text(null), "\n";

// A named total that is no whole number, one past the largest, and names
// the script has no variable for.
$total_0 = 1.25;
$total_1 = PHP_INT_MAX;
$total_2 = '7';
for ($turn_index = 3; $turn_index < 9; $turn_index++) {
    add_named_total($turn_index);
}
show_values($total_0, $total_1, $total_2);
echo add_chosen_total('total_2', 5), ' ', add_chosen_total('made_total', 6), ' ', $made_total, "\n";
function add_far_total($added_number)
{
    $total_name = 'far_' . $added_number;
    $GLOBALS[$total_name] += $added_number;
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    add_far_total($turn_index % 2);
}
show_values($far_0, $far_1);

// A variable that lost its value, in a loop and by a call.
$plain_total = 10;
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    add_plain_total(2);
    echo $plain_total, "\n";
    if ($turn_index === 1) {
        drop_plain_total();
    }
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    add_plain_total(1);
    unset($plain_total);
}
echo isset($plain_total) ? 'set' : 'not set', "\n";
unset($item_list);
echo read_list_item(0), "|\n";
store_list_item(2, 'made');
append_list_item('more');
show_values($item_list);
$item_list = 'text';
store_list_item(1, 'E');
echo $item_list, ' ', read_list_item(0), read_list_item(9), "|\n";

// A variable passed to a function that changes it by $GLOBALS: the
// function has the value it was passed.
function change_then_give($given_value)
{
    $GLOBALS['plain_total'] = 100;
    return $given_value;
}
function grow_then_count($given_list)
{
    $GLOBALS['item_list'][] = 9;
    return count($given_list);
}
function name_then_give($given_value, $changed_name)
{
    $GLOBALS[$changed_name] = 'changed';
    return $given_value;
}
function add_to_itself($added_value)
{
    $GLOBALS['plain_total'] += $added_value;
    return $added_value;
}
$plain_total = 1;
$item_list = [1, 2];
$plain_text = 'kept';
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    echo change_then_give($plain_total), ' ', $plain_total, ' ';
    echo grow_then_count($item_list), ' ', count($item_list), ' ';
    echo name_then_give($plain_text, 'plain_text'), ' ', $plain_text, ' ';
    $plain_total = $turn_index + 1;
    echo add_to_itself($plain_total), ' ', $plain_total, "\n";
    $plain_text = 'kept' . $turn_index;
}

// From another function, where the variables are not the frame's own.
$plain_total = 0;
$item_list = [];
$total_0 = $total_1 = $total_2 = 0;
$deep_total = 0;
for ($turn_index = 1; $turn_index < 6; $turn_index++) {
    $deep_total += call_them_all($turn_index);
}
echo $deep_total, ' ', $plain_total, ' ', $total_0 + $total_1 + $total_2, ' ', count($item_list), "\n";
$item_list = 5;
store_list_item(0, 1);
echo "not reached\n";
