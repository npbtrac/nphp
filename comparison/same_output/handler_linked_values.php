<?php
// handler_assigned_values.php where the variable is shared: what an error
// handler finds in it while the expression assigned to it warns, in
// functions, through references and beside eval.
function show_type($shown_value) {
    if ($shown_value === null) {
        return 'null';
    }
    if ($shown_value === true || $shown_value === false) {
        return 'boolean';
    }
    if ($shown_value === (array) $shown_value) {
        return 'array of ' . count($shown_value);
    }
    return ($shown_value === (string) $shown_value ? 'string ' : 'number ') . $shown_value;
}
function show_held($level_value, $message_text) {
    global $held_value;
    echo $message_text, ': ', show_type($held_value), "\n";
    return true;
}
function show_after($held_value) {
    echo '  then ', show_type($held_value), "\n";
}
$few_items = [1];

// The same in functions: a global variable, and a parameter with `&`.
function assign_global() {
    global $held_value;
    $few_items = [1];
    $held_value = 1; $held_value = (string) $few_items; show_after($held_value);
    $held_value = 1; $held_value = $few_items . 'a'; show_after($held_value);
    $held_value = 1; $held_value = "a$few_items"; show_after($held_value);
    $held_value = 1; $held_value = $few_items[7]; show_after($held_value);
}
function assign_parameter(&$linked_value) {
    $few_items = [1];
    $linked_value = 1; $linked_value = (string) $few_items; show_after($linked_value);
    $linked_value = 1; $linked_value = $few_items . 'a'; show_after($linked_value);
    $linked_value = 1; $linked_value = "a$few_items"; show_after($linked_value);
    $linked_value = 1; $linked_value = $few_items[7]; show_after($linked_value);
}
function assign_captured() {
    $captured_value = 1;
    set_error_handler(function ($level_value, $message_text) use (&$captured_value) {
        echo $message_text, ' in a closure: ', show_type($captured_value), "\n";
        return true;
    });
    $few_items = [1];
    $captured_value = 1; $captured_value = (string) $few_items; show_after($captured_value);
    $captured_value = 1; $captured_value = $few_items . 'a'; show_after($captured_value);
    $captured_value = 1; $captured_value = "a$few_items"; show_after($captured_value);
    $captured_value = 1; $captured_value = $few_items[7]; show_after($captured_value);
    restore_error_handler();
}
set_error_handler('show_held');
assign_global();
assign_parameter($held_value);
assign_captured();

// And through references.
$linked_name = &$held_value;
$held_value = 1; $linked_name = (string) $few_items; show_after($held_value);
$held_value = 1; $linked_name = $few_items . 'a'; show_after($held_value);
$held_value = 1; $linked_name = "a$few_items"; show_after($held_value);
$held_value = 1; $linked_name = $few_items[7]; show_after($held_value);
$linked_items = [&$held_value];
$held_value = 1; $linked_items[0] = (string) $few_items; show_after($held_value);
$held_value = 1; $linked_items[0] = $few_items[7]; show_after($held_value);

// Code from eval.
$held_value = 1; $held_value = eval('return (string) $few_items;'); show_after($held_value);
$held_value = 1; eval('$held_value = $few_items[7];'); show_after($held_value);
$held_value = 1; eval('$held_value = "a$few_items";'); show_after($held_value);
