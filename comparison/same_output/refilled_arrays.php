<?php
// An array written in the script with values worked out, given again
// and again to a variable that holds the one made before: what is
// written must be what a new array has, whatever happened to the old one.
$kept_items = [];
$other_pair = [0, 0];
$text_total = '';
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $first_number = $turn_index * 3;
    $second_text = "t$turn_index";
    $number_pair = [$first_number, $second_text];
    $number_map = ['first' => $first_number, 'second' => $second_text, 7 => 1, 'fixed' => 'same', 'none' => null];
    $old_form = array($second_text, 'name' => 'n' . $first_number, 2.5, true);
    echo $number_pair[0], $number_pair[1], ' ', $number_map['first'], $number_map['second'], $number_map[7], $number_map['fixed'], ' ';
    echo $old_form[0], $old_form['name'], $old_form[1], count($number_map), "\n";
    // The old one changed where it is, in every way that keeps its size.
    if ($turn_index % 4 == 0) { $number_map[7] = 'changed'; $number_map['fixed'] = [1, 2]; $number_pair[1] = 99; }
    if ($turn_index % 4 == 1) { unset($number_map['second']); $number_map['other'] = 5; unset($number_pair[0]); $number_pair[] = 8; }
    if ($turn_index % 4 == 2) { $kept_items[] = $number_map; $other_pair = $number_pair; $number_map['none'] = $number_pair; }
    if ($turn_index % 4 == 3) { $number_map[] = 1; unset($number_map[8]); $number_pair[5] = 1; unset($number_pair[5]); $old_form = 'text'; }
    // Its own values in the new one.
    $number_pair = [$number_pair, $number_pair[1] ?? 'gone'];
    echo count($number_pair[0]), $number_pair[1], ' ';
    $number_pair = [$number_pair[1], $number_pair[0]];
    echo $number_pair[0], count($number_pair[1]), ' ';
    $nested_pair = [[$first_number, $second_text], ['a' => $turn_index]];
    $nested_pair = [$nested_pair[1], $nested_pair[0]];
    echo $nested_pair[0]['a'], $nested_pair[1][1], ' ';
    $text_total .= $other_pair[1];
    $moved_pair = [$first_number . 'x', $second_text . 'y', $missing_value ?? 'd'];
    echo $moved_pair[0], $moved_pair[1], $moved_pair[2], "\n";
}
echo count($kept_items), $kept_items[0]['second'], $kept_items[2]['first'], $kept_items[1][7], ' ', $text_total, "\n";
$unset_pair = [1, 2];
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $unset_pair = [$turn_index, $never_set];
    echo $unset_pair[0], $unset_pair[1] === null ? 'null' : 'set', "\n";
}
// Values worked out after a variable is read: PHP reads the variable
// first, and warns in the order of the values.
$step_number = 1;
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $step_pair = [$step_number, $step_number++, $step_number];
    echo $step_pair[0], $step_pair[1], $step_pair[2], ' ';
    $assigned_pair = [$step_number, $step_number = $step_number + 10, 'k' => $step_number . 'x'];
    echo $assigned_pair[0], $assigned_pair[1], $assigned_pair['k'], "\n";
    $warned_pair = [$never_given, 'n' . $never_made, $turn_index];
    echo count($warned_pair), $warned_pair[1], $warned_pair[2], "\n";
}
// The same in a loop that prints nothing, which the interpreter runs
// with its steps of numbers.
$check_total = 0;
$check_text = '';
$shared_pair = [0, 0];
for ($turn_index = 0; $turn_index < 60; $turn_index++) {
    $first_number = $turn_index * 7 % 13;
    $second_text = 't' . $turn_index % 5;
    $number_pair = [$first_number, $second_text];
    $number_map = ['first' => $first_number, 'second' => $second_text, 7 => 1, 'fixed' => 'same'];
    $mixed_map = [$second_text, 'name' => 'n' . $first_number, 'sum' => $first_number + $turn_index];
    $check_total += $number_pair[0] + $number_map['first'] + $number_map[7] + $mixed_map['sum'];
    $check_text .= $number_pair[1] . $number_map['second'] . $number_map['fixed'] . $mixed_map[0] . $mixed_map['name'];
    if ($turn_index % 5 == 0) {
        $number_map[7] = 100;
        $number_map['fixed'] = 'changed';
        $number_pair[0] = 'x';
    }
    if ($turn_index % 5 == 1) {
        unset($number_map['second']);
        $number_map['second'] = 1;
        unset($number_pair[0]);
    }
    if ($turn_index % 5 == 2) {
        $shared_pair = $number_pair;
        $number_map['fixed'] = $number_map;
    }
    if ($turn_index % 5 == 3) {
        $number_pair[] = 3;
        $mixed_map['other'] = 1;
    }
    $number_pair = [$number_pair[1] ?? 'gone', count($number_pair)];
    $check_total += $number_pair[1] + count($number_map) + count($mixed_map);
    $check_text .= $shared_pair[1] . $number_pair[0] . ' ';
}
echo $check_total, "\n", $check_text, "\n";
