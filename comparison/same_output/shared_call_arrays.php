<?php
// Arrays that two places hold, given to functions with default values, by
// name, by a found name, and declared only in some runs (epic 19), whose
// small bodies are copied where they are called: no change of one shows
// in the other (epic 18, story 3).
const START_ITEMS = [1, 2];
$which = rand(2, 2);
if ($which == 1) {
    function change_first($given_items, $new_value = 9) { return [$new_value]; }
    function add_last($given_items, $more_items = [0]) { return $more_items; }
} else {
    function change_first($given_items, $new_value = 9) { $given_items[0] = $new_value; return $given_items; }
    function add_last($given_items, $more_items = [7, START_ITEMS[1] + 6]) {
        $given_items[] = count($more_items);
        $more_items[] = $given_items;
        return $more_items;
    }
}
if (!function_exists('keep_label')) {
    function keep_label($label_items = ['k' => 'none', 'n' => [1]], $label_text = 'new') {
        $label_items['k'] = $label_text;
        $label_items['n'][] = $label_text;
        return $label_items;
    }
}
function fill_default($some_number, $kept_items = START_ITEMS, $other_items = [START_ITEMS, 'x' => START_ITEMS[0] + 2]) {
    $kept_items[$some_number] = $some_number;
    $other_items[0][] = $some_number;
    $other_items['x']++;
    $both_items = $kept_items;
    $both_items[] = 'both';
    return [$kept_items, $both_items, $other_items];
}
function give_back($given_items) { return $given_items; }
function show($some_value) {
    if ($some_value !== (array) $some_value) { echo $some_value ?? 'null', ' '; return; }
    echo count($some_value), '(';
    for ($key_number = 0; $key_number < 8; $key_number++) {
        if (isset($some_value[$key_number])) { echo $key_number, '='; show($some_value[$key_number]); }
    }
    foreach_key($some_value, 'k'); foreach_key($some_value, 'n'); foreach_key($some_value, 'x');
    echo ') ';
}
function foreach_key($some_items, $key_text) {
    if (isset($some_items[$key_text])) { echo $key_text, '='; show($some_items[$key_text]); }
}

$first_items = [1, 2, 3];
$second_items = $first_items;
$label_items = ['k' => 'old', 'n' => [5]];
$outer_items = [$first_items, 'k' => $label_items];
for ($turn_index = 0; $turn_index < 5; $turn_index++) {
    // Into a third variable, over the one it came from, and over one
    // that shares its array.
    $third_items = change_first($first_items);
    show($first_items); show($second_items); show($third_items);
    $second_items = change_first($second_items, $turn_index);
    show($first_items); show($second_items);
    $second_items = change_first(new_value: 'by name', given_items: $first_items);
    $third_items = $second_items;
    $third_items = change_first($third_items, [$third_items]);
    show($first_items); show($second_items); show($third_items);
    // An array is changed that another array and a variable hold.
    $outer_items[0] = change_first($outer_items[0], $turn_index);
    $first_items = $outer_items[0];
    $first_items[] = $turn_index;
    show($outer_items); show($first_items);
    // Default arrays: each call starts with its own.
    show(add_last($first_items)); show(add_last($first_items, $first_items));
    show(add_last(more_items: $outer_items, given_items: $second_items));
    show(keep_label()); show(keep_label(label_text: $turn_index)); show(keep_label($label_items));
    $label_items = keep_label($label_items, label_text: 'kept');
    $other_labels = $label_items;
    $label_items['n'] = [];
    show($label_items); show($other_labels); show($outer_items);
    show(fill_default($turn_index)); show(fill_default(1, other_items: $outer_items)); show(fill_default(some_number: 0));
    // Found by its name, and through call_user_func.
    $function_name = $turn_index % 2 ? 'Change_First' : 'add_last';
    $found_items = $function_name($second_items);
    $second_items[1] = 'after';
    show($found_items); show($second_items);
    $found_items = $function_name(given_items: $second_items);
    $second_items[1] = 'after a name';
    show($found_items);
    $found_items = call_user_func('keep_label', label_items: $other_labels);
    $other_labels['k'] = 'after call_user_func';
    show($found_items); show($other_labels); show($label_items);
    $same_items = give_back($first_items);
    $same_items[0] = 'changed';
    show($same_items); show($first_items);
    $first_items = $second_items;
    if (count($first_items) > 6) { $first_items = []; }
}
show(START_ITEMS);
// Code from eval that declares one, and changes an array of this scope.
eval('function change_later($given_items, $more_items = START_ITEMS) { $given_items[] = $more_items; $more_items[0] = 5; return [$given_items, $more_items]; } $eval_items = $first_items; $first_items[] = "eval";');
show(change_later($first_items)); show(change_later(given_items: $eval_items)); show($first_items); show($eval_items); show(START_ITEMS);
echo "\n";
