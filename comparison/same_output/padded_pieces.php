<?php
// Epic 20, story 4: `str_pad` and `str_replace` of short strings, whose result
// is put together at once when it is short: every length around 8
// and 16, each side, and what the result is used for.
$pad_total = 0;
for ($text_length = 0; $text_length <= 18; $text_length++) {
    $short_text = substr('abcdefghijklmnopqrstu', 0, $text_length);
    foreach ([-3, 0, 1, 2, 7, 8, 9, 15, 16, 17, 33] as $wanted_length) {
        $left_text = str_pad($short_text, $wanted_length, '0', STR_PAD_LEFT);
        $right_text = str_pad($short_text, $wanted_length, "~", STR_PAD_RIGHT);
        $plain_text = str_pad($short_text, $wanted_length);
        $usual_text = str_pad($short_text, $wanted_length, '-');
        echo $left_text, '|', $right_text, '|', $plain_text, '|', $usual_text, '|';
        echo str_pad($short_text, $wanted_length, '+', STR_PAD_BOTH), '|', str_pad($short_text, $wanted_length, 'xy', STR_PAD_LEFT), "\n";
        if (str_pad($short_text, $wanted_length, '0', STR_PAD_LEFT) === $left_text) { $pad_total++; }
        if (str_pad($short_text, $wanted_length) !== "$short_text ") { $pad_total++; }
        $digit_text = substr('1234567890123456', 0, $text_length);
        $pad_total += (int) str_pad($digit_text, $wanted_length, '0', STR_PAD_LEFT) % 1000;
        $pad_total += (int) str_pad($digit_text, $wanted_length, '7') % 1000;
    }
    for ($place_offset = 0; $place_offset < $text_length; $place_offset++) {
        foreach ([1, 2, 3, 9, 16] as $searched_length) {
            $searched_text = substr($short_text, $place_offset, $searched_length);
            foreach (['', '-', '<=>', '12345678', '123456789', '1234567890abcdef', '1234567890abcdefg'] as $replacing_text) {
                $made_text = str_replace($searched_text, $replacing_text, $short_text);
                echo $made_text, strlen($made_text), ' ';
                if (str_replace($searched_text, $replacing_text, $short_text) === $made_text) { $pad_total++; }
            }
        }
        echo "\n";
    }
}
echo $pad_total, "\n";
var_dump(str_pad(5, 9, 0, 0), str_pad('a', '6', '*', 1), str_pad(true, 3.0), str_pad('a', 5, '-', STR_PAD_RIGHT + STR_PAD_RIGHT));
