<?php
// Strings of every length up to 70 that differ in one byte, or in their
// length, compared each way, and used as the names of variables.
$letter_items = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ_\x7f\x80\xc3\xa9\xff";
$result_total = 0;
$prefix_text = '';
for ($text_length = 0; $text_length < 70; $text_length++) {
    $suffix_text = '';
    for ($suffix_length = 0; $suffix_length < 9; $suffix_length++) {
        $left_text = $prefix_text . 'k' . $suffix_text;
        $right_text = $prefix_text . "\xf0" . $suffix_text;
        $same_text = $prefix_text . 'k' . $suffix_text;
        $order_number = ($left_text <=> $right_text) * 4 + ($right_text <=> $left_text) * 2 + ($left_text <=> $same_text);
        $result_total = ($result_total * 31 + $order_number + 7) % 1000003;
        if ($left_text === $right_text || $left_text !== $same_text || $left_text >= $right_text || $left_text < $same_text) {
            echo "wrong at $text_length and $suffix_length\n";
        }
        if (($left_text . 'x' <=> $left_text) !== 1 || $left_text . 'x' === $left_text) {
            echo "wrong length at $text_length and $suffix_length\n";
        }
        $checked_number = eval('return ($left_text <=> $right_text) * 4 + ($right_text <=> $left_text) * 2 + ($left_text === $same_text ? 0 : 9);');
        if ($checked_number !== $order_number) {
            echo "eval is wrong at $text_length and $suffix_length\n";
        }
        $suffix_text .= $letter_items[($text_length + $suffix_length * 7) % 58];
    }
    $name_text = 'n' . $prefix_text;
    $$name_text = $text_length;
    $prefix_text .= $letter_items[$text_length * 11 % 58];
}
echo $result_total, "\n";
$prefix_text = '';
$name_total = 0;
for ($text_length = 0; $text_length < 70; $text_length++) {
    $name_text = 'n' . $prefix_text;
    $name_total += $$name_text * ($text_length + 1);
    $prefix_text .= $letter_items[$text_length * 11 % 58];
}
echo $name_total, "\n";
