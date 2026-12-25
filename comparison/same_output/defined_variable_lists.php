<?php
// `get_defined_vars()` in a function: every variable with a value, in the
// order the function names them, then those made by name.
function show_list($listed_items)
{
    foreach ($listed_items as $item_name => $item_value) {
        echo $item_name, '=';
        if ($item_value === null) {
            echo 'null';
        } elseif ($item_value === true) {
            echo 'true';
        } elseif ($item_name === 'third_list' || $item_name === 'rest_items') {
            echo 'array(', count($item_value), ')';
        } else {
            echo $item_value;
        }
        echo ' ';
    }
    echo '(', count($listed_items), ")\n";
}
function list_all($first_number, $second_text)
{
    $third_list = [$first_number, $second_text];
    $fourth_value = null;
    return get_defined_vars();
}
function list_some($first_number)
{
    if ($first_number > 5) {
        $late_value = 'late';
    }
    $listed_items = get_defined_vars();
    return $listed_items;
}
function list_named($first_number)
{
    $made_name = 'made_' . $first_number;
    $$made_name = 7;
    return get_defined_vars();
}
function list_taken($packed_items)
{
    extract($packed_items);
    return get_defined_vars();
}
function list_removed($first_number, $second_number)
{
    unset($first_number);
    return get_defined_vars();
}
function list_changed($first_number)
{
    $listed_items = get_defined_vars();
    $listed_items['first_number'] = 99;
    $again_items = get_defined_vars();
    return [$first_number, $listed_items['first_number'], count($again_items), $again_items['first_number']];
}
function list_default($first_number, $second_number = 4, ...$rest_items)
{
    return get_defined_vars();
}
show_list(list_all(3, 'text'));
show_list(list_some(3));
show_list(list_some(9));
show_list(list_named(2));
show_list(list_taken(['one' => 1, 'packed_items' => 2, 'two words' => 3]));
show_list(list_removed(1, 2));
show_list(list_changed(5));
show_list(list_default(1));
show_list(list_default(1, 2, 3, 4));
for ($turn_number = 0; $turn_number < 3; $turn_number++) {
    show_list(list_some($turn_number * 4));
}
