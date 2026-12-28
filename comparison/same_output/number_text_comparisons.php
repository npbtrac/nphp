<?php
// Whole numbers, floats and strings compared with each other in a loop, by
// every operator, in an `if`, in a loop's condition and as a value.
$count_items = [0, 0, 0, 0, 0, 0, 0, 0];
$text_items = ['5', '05', '10', '', ' 5', '5 ', '5.0', '1e1', 'a', '-5', '999999999999999999', '9999999999999999999', '0'];
$number_items = [5, 10, 0, -5, 5.0, 10.0, 0.0, -0.0, 4.5, 999999999999999999, 1e18, INF, -INF, NAN, 9007199254740993, 9007199254740992.0];
foreach ($number_items as $left_number) {
    $shown_text = '';
    foreach ($text_items as $right_text) {
        if ($left_number == $right_text) { $count_items[0]++; $shown_text .= '1'; } else { $shown_text .= '0'; }
        if ($left_number != $right_text) { $count_items[1]++; $shown_text .= '1'; }
        if ($left_number === $right_text) { $count_items[2]++; $shown_text .= '1'; }
        if ($left_number !== $right_text) { $count_items[3]++; }
        if ($right_text == $left_number) { $shown_text .= 'e'; }
        if ($left_number < $right_text) { $shown_text .= 'l'; }
        if ($left_number <= $right_text) { $shown_text .= 'm'; }
        if ($right_text > $left_number) { $shown_text .= 'g'; }
        if ($right_text >= $left_number) { $shown_text .= 'h'; }
        $shown_text .= ' ';
    }
    echo $left_number, ' text ', $shown_text, "\n";
    $shown_text = '';
    foreach ($number_items as $right_number) {
        if ($left_number == $right_number) { $count_items[4]++; $shown_text .= '1'; } else { $shown_text .= '0'; }
        if ($left_number != $right_number) { $count_items[5]++; $shown_text .= '1'; }
        if ($left_number === $right_number) { $count_items[6]++; $shown_text .= '1'; }
        if ($left_number !== $right_number) { $count_items[7]++; $shown_text .= 'n'; }
        if ($left_number < $right_number) { $shown_text .= 'l'; }
        if ($left_number <= $right_number) { $shown_text .= 'm'; }
        if ($left_number > $right_number) { $shown_text .= 'g'; }
        if ($left_number >= $right_number) { $shown_text .= 'h'; }
        $is_less = $left_number < $right_number;
        $is_equal = $left_number == $right_number;
        $shown_text .= ($is_less ? 'L' : '-') . ($is_equal ? 'E' : '-') . ' ';
    }
    echo $left_number, ' number ', $shown_text, "\n";
}
foreach ($count_items as $found_count) {
    echo $found_count, ' ';
}
$whole_number = 0;
$text_end = '7';
while ($whole_number != $text_end) {
    $whole_number++;
}
for ($float_number = 0.5; $float_number < $whole_number; $float_number += 1) {
    if (!($float_number === $whole_number) && $whole_number >= $float_number) {
        $whole_number += 0;
    }
}
echo "\n", $whole_number, ' ', $float_number, "\n";
