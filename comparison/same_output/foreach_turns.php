<?php
// Short turns of a foreach over a list, in a loop that runs often enough
// for nphp to run them at once: each has to leave every variable as PHP
// does, with values that are not whole numbers among the list's too.
$sum_total = 0;
$key_total = 0;
$turn_count = 0;
$down_count = 0;
$left_total = 0;
$mixed_total = 0;
$text_join = '';
for ($pass_index = 0; $pass_index < 40; $pass_index++) {
    $number_list = [];
    for ($item_index = 0; $item_index < 12; $item_index++) {
        $number_list[] = $pass_index * 3 + $item_index * 7;
    }
    // The sum alone, then with a count up and a count down.
    foreach ($number_list as $number_value) {
        $sum_total += $number_value;
    }
    foreach ($number_list as $number_value) {
        $turn_count++;
        $sum_total += $number_value;
    }
    foreach ($number_list as $number_place => $number_value) {
        $down_count--;
        $key_total += $number_place;
    }
    // What the loop leaves in its variables.
    $text_join .= $number_value . ':' . $number_place . ' ';
    // A `break` on a value below a limit: at the first, in the middle,
    // never.
    $number_list[5] = $pass_index % 3 === 0 ? -1 : $number_list[5];
    $number_limit = $pass_index % 5 === 0 ? 10000 : 0;
    foreach ($number_list as $number_place => $number_value) {
        if ($number_value < $number_limit) { break; }
        $left_total += $number_place;
    }
    $text_join .= $number_value . ':' . $number_place . ' ';
    foreach ($number_list as $number_place => $number_value) {
        if ($number_value < $number_limit) { break; }
        $left_total += $number_value;
    }
    // Other values among the whole numbers: a float, a string of digits,
    // `true`, `null`.
    $mixed_list = $number_list;
    $mixed_list[3] = 1.5;
    $mixed_list[7] = '12';
    $mixed_list[9] = true;
    $mixed_list[10] = null;
    foreach ($mixed_list as $mixed_value) {
        $turn_count++;
        $mixed_total += $mixed_value;
    }
    foreach ($mixed_list as $mixed_place => $mixed_value) {
        if ($mixed_value < $number_limit) { break; }
        $left_total += $mixed_place;
    }
    $text_join .= ($mixed_value === null ? 'null' : $mixed_value) . ':' . $mixed_place . ' ';
    // No element, and one.
    $empty_list = [];
    foreach ($empty_list as $empty_value) {
        $sum_total += $empty_value;
    }
    $single_list = [$pass_index];
    foreach ($single_list as $single_place => $single_value) {
        $key_total += $single_place;
    }
    $key_total += $single_value;
}
echo $sum_total, ' ', $key_total, ' ', $turn_count, ' ', $down_count, "\n";
echo $left_total, ' ', $mixed_total, "\n";
echo $text_join, "\n";

// A total past the largest whole number becomes a float in the turn that
// passes it, and the turns after go on with it.
$large_total = PHP_INT_MAX - 100;
$large_count = 0;
for ($pass_index = 0; $pass_index < 30; $pass_index++) {
    $step_list = [];
    for ($item_index = 0; $item_index < 9; $item_index++) {
        $step_list[] = $item_index + $pass_index;
    }
    foreach ($step_list as $step_value) {
        $large_count++;
        $large_total += $step_value;
    }
}
echo $large_total, ' ', $large_count, "\n";

// A count at the edge of the whole numbers.
$edge_count = PHP_INT_MAX - 20;
$edge_total = 0;
for ($pass_index = 0; $pass_index < 30; $pass_index++) {
    $step_list = [];
    for ($item_index = 0; $item_index < 9; $item_index++) {
        $step_list[] = $item_index + $pass_index;
    }
    foreach ($step_list as $step_value) {
        $edge_count++;
        $edge_total += $step_value;
    }
}
echo $edge_count, ' ', $edge_total, "\n";

// The list changed in its own loop: the loop walks the list as it was.
$grown_total = 0;
for ($pass_index = 0; $pass_index < 30; $pass_index++) {
    $grown_list = [];
    for ($item_index = 0; $item_index < 9; $item_index++) {
        $grown_list[] = $item_index + $pass_index;
    }
    foreach ($grown_list as $grown_value) {
        $grown_total += $grown_value;
    }
    foreach ($grown_list as $grown_place => $grown_value) {
        $grown_total += $grown_place;
    }
    $grown_list[] = $grown_total;
    unset($grown_list[2]);
    // No list any more: a place taken out.
    foreach ($grown_list as $grown_place => $grown_value) {
        $grown_total += $grown_place;
    }
    foreach ($grown_list as $grown_value) {
        $grown_total += $grown_value;
    }
}
echo $grown_total, ' ', $grown_place, ' ', $grown_value, "\n";

// A limit that is no whole number, and a total that is a string of
// digits at first.
$text_total = '5';
$float_limit = 2.5;
$guard_total = 0;
for ($pass_index = 0; $pass_index < 30; $pass_index++) {
    $step_list = [];
    for ($item_index = 0; $item_index < 9; $item_index++) {
        $step_list[] = 9 - $item_index + $pass_index % 2;
    }
    foreach ($step_list as $step_value) {
        $text_total += $step_value;
    }
    foreach ($step_list as $step_place => $step_value) {
        if ($step_value < $float_limit) { break; }
        $guard_total += $step_place;
    }
}
echo $text_total, ' ', $guard_total, ' ', $step_place, ' ', $step_value, "\n";

// A key compared with a whole number at the start of a turn: a string
// is never that number, not even one of its digits.
$found_total = 0;
$other_total = 0;
$late_total = 0;
for ($pass_index = 0; $pass_index < 40; $pass_index++) {
    $first_number = rand(1, 9);
    $mixed_map = ['one' => $first_number, 7 => 2, 'x7' => 3, 9 => $pass_index];
    if ($pass_index % 3 == 0) {
        $mixed_map = ['one' => $first_number, '07' => 5, 3 => $pass_index, 7 => 4, 'more' => 6];
    }
    foreach ($mixed_map as $mixed_key => $mixed_value) {
        if ($mixed_key === 7) { break; }
        $found_total += $mixed_value - ($mixed_key === 'one' ? $first_number : 0);
    }
    foreach ($mixed_map as $mixed_key => $mixed_value) {
        if ($mixed_key === 3) { continue; }
        $other_total += $mixed_value - ($mixed_key === 'one' ? $mixed_value : 0);
    }
    // A number no element has, and one past what a small number holds.
    foreach ($mixed_map as $late_key => $late_value) {
        if ($late_key === 4294967303) { break; }
        if ($late_key === -7) { break; }
        $late_total += $late_key === 'one' ? 1 : $late_value;
    }
}
echo $found_total, ' ', $other_total, ' ', $late_total, ' ', $mixed_key, ' ', $late_key, "\n";

// The array's own pointer, moved and read in a loop, of an array written
// again each turn.
$pointer_total = 0;
$pointer_text = '';
for ($pass_index = 0; $pass_index < 30; $pass_index++) {
    $moved_list = [$pass_index, 5, 'last' => $pass_index * 2];
    $pointer_total += current($moved_list) + next($moved_list) + end($moved_list);
    $pointer_text = key($moved_list);
    $pointer_total += prev($moved_list) + reset($moved_list) + pos($moved_list);
    if ($pass_index % 7 == 3) {
        end($moved_list);
        next($moved_list);
        $pointer_total += next($moved_list) === false ? 100 : 1;
        $pointer_total += key($moved_list) === null ? 1000 : 1;
    }
    if ($pass_index % 5 == 2) {
        $moved_list = 'no array';
    }
}
echo $pointer_total, ' ', $pointer_text, "\n";

// Keys of a table that are strings made while the script runs, whole
// numbers and 0, with places taken out, each compared with a string of
// the script: one of the same length is another string.
$key_text = '';
$same_count = 0;
$other_count = 0;
for ($pass_index = 0; $pass_index < 25; $pass_index++) {
    $made_map = [];
    $made_map['k' . $pass_index % 4] = $pass_index;
    $made_map[0] = 'zero';
    $made_map['role'] = 'k1';
    $made_map['rule'] = 4;
    $made_map[-3] = 'role';
    $made_map['k' . ($pass_index + 1) % 4] = 2.5;
    unset($made_map['rule']);
    if ($pass_index % 6 == 5) {
        unset($made_map[0]);
    }
    foreach ($made_map as $made_key => $made_value) {
        if ($made_key === 'role') { $same_count += 100; }
        if ($made_key !== 'k1') { $other_count++; } else { $same_count++; }
        if ($made_key === 'rule') { $same_count += 10000; }
        if ($made_value === 'role') { $same_count += 1000000; }
        if ($made_value !== 'k1') { continue; }
        $key_text = $made_key . $key_text;
        if ($pass_index % 5 != 0) { $key_text = 'kept'; }
    }
}
echo $same_count, ' ', $other_count, ' ', $key_text, ' ', $made_key, "\n";

// Any other value compared with a string of the script.
$type_count = 0;
foreach ([null, false, true, 0, 4, 2.5, 'four', 'role', '', [], ['role'], 'rol' . 'e'] as $any_value) {
    if ($any_value === 'role') { $type_count += 100; }
    if ($any_value !== 'role') { $type_count++; }
    if ($any_value === '') { $type_count += 10000; }
}
echo $type_count, "\n";

// Any value compared with a whole number of the script: only that
// number is identical to it.
$number_count = 0;
foreach ([null, false, true, 0, 7, 7.0, '7', 'seven', [], [7], -7] as $any_value) {
    if ($any_value === 7) { $number_count += 100; }
    if ($any_value !== 7) { $number_count++; }
    if ($any_value === 0) { $number_count += 10000; }
}
echo $number_count, "\n";

// A whole loop that adds its values up to a key: a key that is there, one
// that is not, the first one, an empty array, a value that is a string or
// a float, a total too large for a whole number, the array itself as the
// loop's value, and the variables after the loop.
// (A number no other value here is, or two runs could print different things.)
$stop_number = rand(20, 1000);
$whole_lists = [
    ['first' => $stop_number, 'second' => 2, 7 => 1],
    ['first' => 1, 'second' => 2, 'third' => 3],
    [7 => $stop_number, 'second' => 2],
    [],
    ['first' => '5', 'second' => 2, 7 => 1],
    ['first' => 1.5, 'second' => 2, 7 => 1],
    ['first' => 9223372036854775807, 'second' => 2, 7 => 1],
    [3, 4, 5, 6, 7, 8, 9, 10, 11],
    ['7' => 1, 'x' => 2],
    ['first' => [1], 7 => 1],
];
$whole_text = '';
for ($pass_index = 0; $pass_index < 3; $pass_index++) {
    foreach ($whole_lists as $list_place => $whole_list) {
        $whole_total = $pass_index;
        $whole_key = 'none';
        $whole_value = 'none';
        if ($list_place === 9) {
            // An array can't be added to a number: left out of the sum.
            $whole_total = 'skipped';
        } else {
            foreach ($whole_list as $whole_key => $whole_value) {
                if ($whole_key === 7) { break; }
                $whole_total += $whole_value;
            }
        }
        if ($list_place === 0) {
            $whole_total -= $stop_number;
        }
        if ($whole_value === $stop_number) {
            $whole_value = 'stop';
        }
        $whole_text .= $whole_total . ':' . $whole_key . ':';
        $whole_text .= ($whole_value === [1] ? 'array' : $whole_value) . ' ';
        $same_list = $whole_list;
        $name_total = 0;
        foreach ($same_list as $same_key => $same_list) {
            if ($same_key === 'second') { break; }
            if ($list_place !== 9) { $name_total += $same_list; }
        }
        $whole_text .= ($list_place === 0 || $list_place === 2 ? $name_total - $stop_number : $name_total) . '|';
    }
    echo $whole_text, "\n";
    $whole_text = '';
}

// A list filled with random numbers by a loop: as many as asked for, each
// in its range, with the loop's variable after it; into a list another
// variable holds too, into an array with a name for a key, into a
// variable with no value, and with a limit already passed.
$filled_list = [];
for ($fill_index = 0; $fill_index < 300; $fill_index++) {
    $filled_list[] = rand(5, 9);
}
$range_count = 0;
foreach ($filled_list as $filled_value) {
    if ($filled_value >= 5 && $filled_value <= 9) { $range_count++; }
}
echo count($filled_list), ' ', $range_count, ' ', $fill_index, "\n";
for ($pass_index = 0; $pass_index < 3; $pass_index++) {
    $shared_list = [1, 2];
    $other_list = $shared_list;
    for ($fill_index = 0; $fill_index < 20; $fill_index++) {
        $shared_list[] = rand(3, 3);
    }
    $named_map = ['name' => 1];
    for ($fill_index = 0; $fill_index < 20; $fill_index++) {
        $named_map[] = rand(4, 4);
    }
    unset($fresh_list);
    for ($fill_index = 0; $fill_index < 40; $fill_index++) {
        $fresh_list[] = rand(2, 2);
    }
    $late_list = [];
    for ($fill_index = 50; $fill_index < 40; $fill_index++) {
        $late_list[] = rand(6, 6);
    }
    $fill_index = 39;
    do {
        $late_list[] = rand(6, 6);
        $fill_index++;
    } while ($fill_index < 40);
    echo count($shared_list), ' ', count($other_list), ' ', $shared_list[21], ' ';
    echo count($named_map), ' ', $named_map[19], ' ', count($fresh_list), ' ', $fresh_list[39], ' ';
    echo count($late_list), ' ', $fill_index, "\n";
}
