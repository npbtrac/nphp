<?php
// Checks of types of what an operation just gave, in loops and in copied
// bodies: values that fit, floats past 64 bits, floats that are whole
// numbers and that aren't, numbers that become strings, and comparisons
// with null, true, false and strings right after such a value was given.
function show_notice($error_level, $error_text) { echo '[', $error_text, '] '; return true; }
set_error_handler('show_notice');

function double_whole($given_number): int { return $given_number * 2; }
function add_whole($given_number): int { return $given_number + 7; }
function shift_whole($given_number): int { return $given_number << 1; }
function add_loosely($given_number): int|string { return $given_number + 7; }
function add_any($given_number): int|float { return $given_number + 7; }
function make_whole($given_value): int { return $given_value; }
function make_text($given_value): string { return $given_value; }
function make_float($given_value): float { return $given_value; }
function make_truth($given_value): bool { return $given_value; }
function make_whole_or_none($given_value): ?int { return $given_value; }
function make_whole_or_text($given_value): int|string { return $given_value; }
function take_text(string $given_text) { return $given_text; }
function take_whole(int $given_number) { return $given_number; }
function is_above($given_number, $least_number): bool { return $given_number > $least_number; }
function give_nothing($given_number): void { if ($given_number > 0) { return; } $given_number++; }
function find_label($given_number): ?string { if ($given_number < 0) { return null; } return 'n' . $given_number; }
function find_word($given_number): string { if ($given_number < 0) { return 'below'; } return 'above'; }
function find_sign($given_number): ?bool { if ($given_number < 0) { return false; } if ($given_number > 0) { return true; } return null; }

function show_value($shown_value) {
    if ($shown_value === (int) $shown_value) { return 'int ' . $shown_value; }
    if ($shown_value === (string) $shown_value) { return 'text "' . $shown_value . '"'; }
    if ($shown_value === true) { return 'true'; }
    if ($shown_value === false) { return 'false'; }
    if ($shown_value === null) { return 'null'; }
    return 'float ' . $shown_value;
}

// Whole numbers, added to a total or not, the last turns past 64 bits.
$whole_total = 0;
$other_total = 0.5;
$equal_count = 0;
for ($turn_index = -40; $turn_index < 40; $turn_index++) {
    $whole_total = $whole_total + double_whole($turn_index);
    $whole_total = add_whole($turn_index) + $whole_total;
    $whole_total = $whole_total + shift_whole($turn_index);
    $other_total = $other_total + double_whole($turn_index);
    $other_total = $other_total + add_any($turn_index * 0.5);
    $whole_total = $whole_total + add_loosely($turn_index);
    if (is_above($turn_index, 0) === $turn_index > 0) { $equal_count++; }
    if (is_above($turn_index, 5) === is_above($turn_index, 9)) { $equal_count++; }
    if (is_above($turn_index, 5) == $turn_index) { $equal_count++; }
    if (find_label($turn_index) === ($turn_index < 0 ? null : 'n' . $turn_index)) { $equal_count++; }
    if (find_label($turn_index) == null) { $equal_count++; }
    if (give_nothing($turn_index) === null) { $equal_count++; }
    if (give_nothing($turn_index) == false) { $equal_count++; }
    if (give_nothing($turn_index) === false) { $equal_count += 1000; }
    if (find_word($turn_index) === 'below') { $equal_count++; }
    if (find_word($turn_index) == 'above') { $equal_count++; }
    if (find_word($turn_index) !== 'above') { $equal_count++; }
    if (find_sign($turn_index) === false) { $equal_count++; }
    if (find_sign($turn_index) == null) { $equal_count++; }
    if (find_sign($turn_index) === find_sign(-$turn_index)) { $equal_count++; }
}
echo $whole_total, ' ', $other_total, ' ', $equal_count, "\n";

// Values of every kind, through each of the types that takes them.
$given_items = [0, -1, 9999, -9999, 10000, 9223372036854775807, -9223372036854775807 - 1, 0.0, -0.0, 2.0, -3.0,
    1e15, 1e18, -1e18, 4611686018427387904.0, -9223372036854775808.0, '12', '-7', '007', '1e3', '5.0', true, false];
for ($round_index = 0; $round_index < 3; $round_index++) {
    show_items($given_items, $round_index);
}
function show_items($item_list, $round_index) {
    $kept_text = 'text';
    for ($item_index = 0; $item_index < count($item_list); $item_index++) {
        $item_value = $item_list[$item_index];
        $kept_text = make_text($item_value);
        echo show_value(make_whole($item_value)), ', ', show_value($kept_text), ', ', show_value(make_float($item_value)), ', ',
            show_value(make_truth($item_value)), ', ', show_value(make_whole_or_none($item_value)), ', ',
            show_value(make_whole_or_text($item_value)), ', ', show_value(take_text($item_value)), ', ', show_value(take_whole($item_value));
        $kept_text = take_text($item_value);
        $kept_text .= '.';
        $item_value = make_text($item_value);
        echo ' ', $kept_text, $item_value, "\n";
    }
}

// Floats with a fraction: PHP says so, and goes on with an `int`.
$half_total = 0;
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $half_total = $half_total + make_whole($turn_index / 2);
    echo make_whole_or_text($turn_index / 2), ' ';
}
echo $half_total, "\n";

// The last value a type refuses, in a turn after many that fit.
$product_total = 0;
for ($turn_index = 1; $turn_index < 70; $turn_index++) {
    $product_total = 1 + double_whole(1 << ($turn_index % 63));
    if ($turn_index % 20 === 0) { echo $product_total, "\n"; }
}
