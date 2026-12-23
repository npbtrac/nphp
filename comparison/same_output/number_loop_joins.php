<?php
// The steps the loop of numbers joins (a counter's step with its
// comparison, two additions with one, `+=` of a slot, casts, a string
// made of a constant and what is added to it) and powers in a loop of
// whole numbers, on whole numbers and on every other type, and where a
// whole number no longer fits.
for ($round_index = 0; $round_index < 9; $round_index++) {
    $start_value = 0;
    $limit_value = 40;
    $step_value = 3;
    if ($round_index == 1) { $limit_value = 40.5; }
    if ($round_index == 2) { $limit_value = '37'; }
    if ($round_index == 3) { $step_value = 1.25; }
    if ($round_index == 4) { $step_value = '7'; }
    if ($round_index == 5) { $step_value = true; }
    if ($round_index == 6) { $step_value = null; }
    if ($round_index == 7) { $start_value = 9223372036854775800; $limit_value = 9223372036854775807; }
    if ($round_index == 8) { $start_value = -3.5; $step_value = 4611686018427387904; }
    $slot_total = 0;
    $turn_count = 0;
    for ($loop_index = $start_value; $loop_index < $limit_value; $loop_index++) {
        $slot_total += $step_value;
        $turn_count++;
    }
    echo $round_index, ': ', $slot_total, ' ', $turn_count, ' ', $loop_index, "\n";
    $down_index = $limit_value;
    $pair_total = $start_value;
    do {
        $pair_total++;
        $down_index--;
    } while ($down_index > $start_value);
    echo $pair_total, ' ', $down_index, "\n";
    $equal_index = 0;
    $equal_total = $step_value;
    while ($equal_index != 25) {
        $equal_index++;
        $equal_total += $equal_index;
        $equal_total += $step_value;
    }
    echo $equal_index, ' ', $equal_total, "\n";
    $cast_total = 0;
    $truth_count = 0;
    $float_total = 0;
    $built_text = '';
    for ($cast_index = 0; $cast_index < 30; $cast_index++) {
        $cast_source = $cast_index * $step_value - 20;
        $cast_total += (int) $cast_source;
        $float_total += (float) $cast_source;
        if ((bool) $cast_source) { $truth_count++; }
        $choice_value = 0;
        if ($choice_value < 5) { $cast_total += 2; }
        if ($choice_value == 0) { $cast_total += 1; } else { $cast_total -= 100; }
        $built_text = 'c';
        $built_text .= $cast_index;
        $built_text .= ':';
        $built_text .= $step_value;
    }
    echo $cast_total, ' ', $float_total, ' ', $truth_count, ' ', $built_text, "\n";
    $power_total = 0;
    $power_check = 0;
    for ($power_index = 0; $power_index < 70; $power_index++) {
        $power_total = $power_total + 2 ** ($power_index % 9) + ($power_index - 30) ** 3 + ~$power_index;
        $power_check = $power_check + $power_index ** 2 - $power_index * $power_index;
    }
    echo $power_total, ' ', $power_check, "\n";
    $large_power = 1;
    $small_power = 0;
    for ($power_index = 0; $power_index < 70; $power_index++) {
        $large_power = 2 ** $power_index;
        $small_power = $small_power + 2 ** ($start_value - $power_index % 3) + $step_value ** 2;
    }
    echo $large_power, ' ', $small_power, ' ', 0 ** 0, ' ', (-2) ** 63, ' ', (-2) ** 64, "\n";
}
