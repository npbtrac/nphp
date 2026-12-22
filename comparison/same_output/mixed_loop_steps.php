<?php
// Loops of numbers whose values are not all whole numbers: each step
// gives what it gives outside the loop, on floats, booleans, null,
// strings of digits and words.
function show_value($label_text, $given_value)
{
    echo $label_text, ' ', (string) $given_value, "\n";
}

for ($turn_index = 0; $turn_index < 24; $turn_index++) {
    $kind_number = $turn_index % 8;
    $mixed_value = match ($kind_number) {
        0 => $turn_index,
        1 => $turn_index / 4,
        2 => $turn_index > 5,
        3 => (string) $turn_index,
        4 => '0' . $turn_index,
        5 => -$turn_index,
        6 => $turn_index * 0.5,
        default => '7',
    };
    $other_value = $turn_index % 3 == 0 ? '6' : ($turn_index % 3 == 1 ? 6 : true);
    $sum_value = $mixed_value + $other_value;
    $difference_value = $mixed_value - 3;
    $product_value = 2 * $mixed_value;
    $turned_value = 5 - $mixed_value;
    $power_value = 2 ** ($turn_index % 5);
    $cube_value = ($turn_index - 12) ** 3;
    $order_value = $mixed_value <=> $other_value;
    $xor_value = ($mixed_value xor $other_value);
    show_value('sum', $sum_value);
    show_value('difference', $difference_value);
    show_value('product', $product_value);
    show_value('turned', $turned_value);
    show_value('powers', $power_value . '/' . $cube_value);
    show_value('order', $order_value);
    show_value('xor', $xor_value);
    if (is_mixed($mixed_value)) {
        show_value('both', $mixed_value & '14');
        show_value('either', $mixed_value | '14');
    }
}

// Two strings of digits: `&`, `|` and `^` work on their bytes.
function is_mixed($given_value)
{
    return $given_value === (string) $given_value;
}

// Comparisons that jump, on values of every type, past an equal one and
// an `<=` of a number written in the script.
$found_count = 0;
$found_text = '';
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $half_value = $turn_index / 2;
    $digit_text = (string) ($turn_index % 7);
    $truth_value = $turn_index % 2 == 0;
    if ($half_value <= 5) { $found_count++; }
    if ($half_value < 5) { $found_count++; }
    if ($half_value > 5) { $found_count += 2; }
    if ($half_value >= 5) { $found_count += 2; }
    if ($half_value == 5) { $found_count += 100; }
    if ($half_value === 5) { $found_count += 1000; }
    if ($half_value !== 5) { $found_count++; }
    if ($half_value == $digit_text) { $found_count += 10000; }
    if ($digit_text > 3) { $found_count++; }
    if ($digit_text === '4') { $found_text .= $turn_index; }
    if ($digit_text >= '5') { $found_text .= '+'; }
    if ($truth_value) { $found_count += 3; }
    if (!$truth_value) { $found_count += 5; }
    $is_less = $half_value < $digit_text;
    $is_other = !$is_less;
    $found_count += $is_less + $is_other;
}
echo $found_count, ' ', $found_text, "\n";
$not_number = 9.0e307 * 100 - 9.0e307 * 100;
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $found_count = 0;
    if ($not_number < 1) { $found_count += 1; }
    if ($not_number >= 1) { $found_count += 2; }
    if ($not_number == $not_number) { $found_count += 4; }
    if ($not_number != $not_number) { $found_count += 8; }
    if ($not_number <= $turn_index) { $found_count += 16; }
    if ($not_number > $turn_index) { $found_count += 32; }
    $found_count++;
    echo $found_count, "\n";
}

// Strings put together, of every length around the sizes nphp keeps
// strings in, on their own and added to themselves.
$grown_text = '';
for ($turn_index = 0; $turn_index < 60; $turn_index++) {
    $grown_text .= $turn_index % 10;
    $around_text = '<' . $grown_text . '>';
    $copied_text = $grown_text;
    $copied_text .= $copied_text;
    $number_text = $turn_index * -37 . ':' . $turn_index * 1234567 . ':';
    $started_text = 'start ';
    $started_text .= $turn_index;
    $started_text .= ' end';
    $first_character = $around_text[1];
    $last_character = $around_text[-1];
    $changed_text = $around_text;
    $changed_text[0] = '[';
    $is_opened = $changed_text[0] === '[';
    $is_same = $around_text === '<' . $grown_text . '>';
    echo $around_text, $copied_text, $number_text, $started_text, $first_character, $last_character, $changed_text, $is_opened, $is_same, "\n";
}

// Casts of every type, `unset`, `??` and `?:`.
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $cast_value = match ($turn_index) {
        0 => '12 pieces', 1 => '1.5e3x', 2 => '-7', 3 => ' 8', 4 => '', 5 => '0',
        6 => null, 7 => true, 8 => 2.75, 9 => -3.99, 10 => '123456789012345678901', default => 'word',
    };
    $whole_cast = (int) $cast_value;
    $float_cast = (float) $cast_value;
    $text_cast = (string) $cast_value;
    $truth_cast = (bool) $cast_value;
    unset($maybe_value);
    if ($turn_index % 3 == 0) { $maybe_value = $turn_index; }
    $chosen_value = $maybe_value ?? 'none';
    $short_value = $whole_cast ?: 'zero';
    if (isset($maybe_value)) { $whole_cast++; }
    if (empty($maybe_value)) { $whole_cast += 10; }
    echo $whole_cast, ' ', $float_cast, ' ', $text_cast, ' ', (int) $truth_cast, ' ', $chosen_value, ' ', $short_value, "\n";
}
