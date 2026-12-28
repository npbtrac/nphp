<?php
// What an error handler finds in the variable an expression that warns is
// assigned to: the value it had, as PHP assigns only once the expression
// is worked out, the warning and its handler included. Nothing here takes a
// reference of the variable or runs eval, which put it elsewhere:
// handler_linked_values.php does.
const FEW_NUMBERS = [1];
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
function change_held($level_value, $message_text) {
    global $held_value;
    echo $message_text, ': ', show_type($held_value), "\n";
    $held_value = 'from the handler';
    return true;
}
function show_after($held_value) {
    echo '  then ', show_type($held_value), "\n";
}
function read_missing() {
    global $few_items;
    return $few_items[7];
}
function convert_half($half_number): int {
    return $half_number;
}
$few_items = [1];
$deep_items = [[1], 'known' => 2];
$text_value = 'word';
$whole_number = 1;
$half_number = 1.5;
$not_number = NAN;
$dash_text = 'a-b';
$missing_index = 7;
$undefined_name = 'gone';
foreach ([false, true] as $is_changing) {
    if ($is_changing) {
        set_error_handler('change_held');
    } else {
        set_error_handler('show_held');
    }
    foreach ([1, 'text ' . rand(5, 5)] as $first_value) {
        // Casts.
        $held_value = $first_value; $held_value = (string) $few_items; show_after($held_value);
        $held_value = $first_value; $held_value = (string) $not_number; show_after($held_value);
        $held_value = $first_value; $held_value = (int) $not_number; show_after($held_value);
        $held_value = $first_value; $held_value = (bool) $not_number; show_after($held_value);
        $held_value = $first_value; $held_value = !$not_number; show_after($held_value);
        // Joins.
        $held_value = $first_value; $held_value = $few_items . 'a'; show_after($held_value);
        $held_value = $first_value; $held_value = 'a' . $few_items; show_after($held_value);
        $held_value = $first_value; $held_value = "a$few_items"; show_after($held_value);
        $held_value = $first_value; $held_value = "a$few_items b$few_items c"; show_after($held_value);
        $held_value = $first_value; $held_value = "$text_value$not_number"; show_after($held_value);
        $held_value = $first_value; $held_value .= $few_items; show_after($held_value);
        // Elements and characters.
        $held_value = $first_value; $held_value = $few_items[7]; show_after($held_value);
        $held_value = $first_value; $held_value = $few_items[$missing_index]; show_after($held_value);
        $held_value = $first_value; $held_value = $few_items['key']; show_after($held_value);
        $held_value = $first_value; $held_value = $few_items[$undefined_key]; show_after($held_value);
        $held_value = $first_value; $held_value = $deep_items[0][7]; show_after($held_value);
        $held_value = $first_value; $held_value = $deep_items[7][8]; show_after($held_value);
        $held_value = $first_value; $held_value = $deep_items['known'][0]; show_after($held_value);
        $held_value = $first_value; $held_value = $text_value[9]; show_after($held_value);
        $held_value = $first_value; $held_value = $text_value['1x'] ?? 5; show_after($held_value);
        $held_value = $first_value; $held_value = $text_value[$half_number]; show_after($held_value);
        $held_value = $first_value; $held_value = $whole_number[0]; show_after($held_value);
        $held_value = $first_value; $held_value = $undefined_items[0]; show_after($held_value);
        $held_value = $first_value; $held_value = $deep_items[$half_number][0] ?? 5; show_after($held_value);
        $held_value = $first_value; $held_value = FEW_NUMBERS[7]; show_after($held_value);
        $held_value = $first_value; $held_value = $held_value[70]; show_after($held_value);
        $held_value = $first_value; [$held_value] = []; show_after($held_value);
        $held_value = $first_value; [$other_value, $held_value] = [5]; show_after($held_value);
        // Other ways to a value.
        $held_value = $first_value; $held_value = $undefined_value; show_after($held_value);
        $held_value = $first_value; $held_value = $$undefined_name; show_after($held_value);
        $held_value = $first_value; $held_value = '3a' + 5; show_after($held_value);
        $held_value = $first_value; $held_value = $dash_text++; show_after($held_value);
        $dash_text = 'a-b';
        $held_value = $first_value; $held_value = $written_items[] = $undefined_value; show_after($held_value);
        $held_value = $first_value; $held_value = read_missing(); show_after($held_value);
        $held_value = $first_value; $held_value = convert_half($half_number); show_after($held_value);
        $held_value = $first_value; $held_value = trigger_error('own', E_USER_WARNING); show_after($held_value);
        $held_value = $first_value; $held_value = $whole_number ? $few_items[7] : 2; show_after($held_value);
        $held_value = $first_value; $held_value = $other_value = $few_items[7]; show_after($held_value);
        $held_value = 'a-b'; $held_value--; show_after($held_value);
    }
    restore_error_handler();
}

