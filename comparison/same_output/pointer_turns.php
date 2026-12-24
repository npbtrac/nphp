<?php
// The functions of an array's own pointer in a loop, where both modes
// have a quick way for them: every kind of value at the pointer, arrays
// with places taken out, shared arrays, arrays written in the script,
// the pointer before the first element and past the last.
function show_value($shown_value) {
    if ($shown_value === false) { return 'false'; }
    if ($shown_value === null) { return 'null'; }
    if ($shown_value === true) { return 'true'; }
    return $shown_value === [1, 2] ? 'array' . count($shown_value) : $shown_value;
}

$number_total = 0;
$shown_text = '';
for ($pass_index = 0; $pass_index < 12; $pass_index++) {
    // Plain values, strings and arrays at the pointer.
    $mixed_list = [$pass_index, 'text' . $pass_index, 2.5, true, null, [1, 2], 'last'];
    $shown_text = show_value(current($mixed_list));
    for ($move_index = 0; $move_index < 8; $move_index++) {
        $shown_text .= ' ' . show_value(next($mixed_list)) . ':' . show_value(key($mixed_list));
    }
    echo $shown_text, "\n";
    $shown_text = show_value(end($mixed_list));
    for ($move_index = 0; $move_index < 8; $move_index++) {
        $shown_text .= ' ' . show_value(prev($mixed_list)) . ':' . show_value(pos($mixed_list));
    }
    echo $shown_text, ' ', show_value(reset($mixed_list)), ' ', show_value(key($mixed_list)), "\n";

    // Keys that are strings, and a place taken out.
    $named_map = ['one' => $pass_index, 5 => 'five', 'three' => 3, 'four' => $pass_index * 2];
    $number_total += current($named_map) + end($named_map);
    echo key($named_map), ' ', prev($named_map), ' ', key($named_map), ' ';
    unset($named_map['three']);
    echo show_value(current($named_map)), ' ', show_value(next($named_map)), ' ';
    echo show_value(next($named_map)), ' ', show_value(key($named_map)), ' ';
    echo show_value(reset($named_map)), ' ', show_value(end($named_map)), "\n";

    // A shared array: the copy moves, the other stays.
    $first_list = [$pass_index, $pass_index + 1, $pass_index + 2];
    next($first_list);
    $second_list = $first_list;
    $number_total += next($second_list) + current($first_list) + end($first_list);
    $number_total += current($second_list) + key($second_list) + key($first_list);
    $number_total += reset($second_list) + prev($first_list);

    // An array written in the script, which is never changed.
    $written_list = [10, 20, 30];
    $number_total += current($written_list) + next($written_list) + end($written_list);
    $number_total += key($written_list) + prev($written_list) + reset($written_list);

    // The value put where the array was, and an empty array.
    $own_list = [$pass_index, 7];
    $own_list = next($own_list);
    $empty_list = [];
    echo $own_list, ' ', show_value(current($empty_list)), ' ', show_value(next($empty_list)), ' ';
    echo show_value(end($empty_list)), ' ', show_value(key($empty_list)), ' ', $number_total, "\n";
}
