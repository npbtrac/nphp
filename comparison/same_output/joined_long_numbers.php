<?php
// Epic 20, story 4: numbers of any length joined into short strings, written
// over the one before, and read again: with a sign or not, five digits to
// eight at once, and texts of 8, 9, 16 and 17 bytes, where a block's room
// ends. Then the whole number a string starts with.
$number_items = [0, 7, -7, 42, 999, -999, 9999, 10000, -10000, 12345, -54321, 99999, 100000, -654321, 9999999, 10000000, -99999999, 99999999, 100000000, -100000000, 123456789012, PHP_INT_MAX, PHP_INT_MIN];
$short_text = 'a';
$joined_total = 0;
for ($round_index = 0; $round_index < 4; $round_index++) {
    foreach ($number_items as $number_index => $number_value) {
        $plain_text = "$number_value";
        $named_text = 'n' . $number_value;
        $long_text = 'number: ' . $number_value;
        $both_text = "$short_text$number_value,$number_index";
        $end_text = "<$number_value>\n";
        echo $plain_text, ' ', $named_text, ' ', $long_text, ' ', $both_text, ' ', $end_text;
        echo strlen($plain_text), strlen($named_text), strlen($long_text), strlen($both_text), strlen($end_text), "\n";
        var_dump((int) $plain_text === $number_value, intval($plain_text), "$number_value$number_value" === $plain_text . $plain_text);
        $kept_list[] = $named_text;
        $joined_total += (int) $plain_text % 1000;
    }
    $short_text .= 'bcd';
}
echo implode(',', $kept_list), ' ', $joined_total, "\n";
for ($text_length = 0; $text_length <= 34; $text_length++) {
    $filled_text = str_repeat('x', $text_length);
    $first_text = "$filled_text";
    $second_text = "-$filled_text";
    $third_text = "$filled_text-$text_length";
    $fourth_text = "$third_text|$second_text";
    echo $first_text, '|', $second_text, '|', $third_text, '|', $fourth_text, '|', strlen($fourth_text), "\n";
}
foreach (['-', '--5', '- 5', '-5', '-0', '-007', '-12 pieces', '-1.5', '-1.', '-1.e3', '-1e3', '-.5', '-0x1A', '-12_3', "-5\n", "\n-5", '+5', '-999999999999999999', '-9223372036854775808', '-9223372036854775809', '-99999999999999999999', ''] as $read_text) {
    var_dump((int) $read_text, intval($read_text), (float) $read_text, (int) substr("$read_text", 0), $read_text == '-5');
}
