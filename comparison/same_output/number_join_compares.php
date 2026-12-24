<?php
// A string compared with a string written in the script joined with a
// whole number (`$label === 'label ' . $n`), which is compared with no
// joined string: every length of number, each operator, and values that
// are compared the long way.
$same_total = 0;
$text_total = '';
$label_numbers = [0, 5, 9, 10, 42, 99, 100, 999, 1000, 9999, 10000, 12345, 99999999, -1, -10, -9999, -10000];
for ($turn_index = 0; $turn_index < count($label_numbers); $turn_index++) {
    $label_number = $label_numbers[$turn_index];
    $label_text = 'label ' . $label_number;
    $same_total += $label_text === 'label ' . $label_number;
    $same_total += ($label_text == 'label ' . $label_number) ? 2 : 0;
    $same_total += ($label_text !== 'label ' . $label_number) ? 1000 : 0;
    $same_total += ($label_text != 'label ' . $label_number) ? 1000 : 0;
    // One digit more or less, another digit, another start.
    $same_total += ($label_text === 'label ' . ($label_number + 1)) ? 1000 : 0;
    $same_total += ($label_text === 'label ' . ($label_number * 10)) ? ($label_number == 0 ? 5 : 1000) : 0;
    $same_total += ($label_text === 'labex ' . $label_number) ? 1000 : 0;
    $same_total += ($label_text === 'label' . $label_number) ? 1000 : 0;
    $same_total += ($label_text !== 'l' . $label_number) ? 3 : 0;
    $same_total += ('l' . $label_number === 'l' . $label_number) ? 4 : 0;
    if ($label_text === 'label ' . $label_number) {
        $text_total .= 'y';
    } else {
        $text_total .= 'n';
    }
    if ($label_text != 'label ' . $label_number) {
        $text_total .= 'd';
    }
    // The longest string compared so, and a longer one.
    $long_text = 'a label of 24 bytes here' . $label_number;
    $same_total += ($long_text === 'a label of 24 bytes here' . $label_number) ? 7 : 0;
    $long_text = 'a label of more than 24 bytes ' . $label_number;
    $same_total += ($long_text === 'a label of more than 24 bytes ' . $label_number) ? 7 : 0;
}
echo $same_total, ' ', $text_total, "\n";
// Values that are no string, numbers that are no whole numbers, and
// strings that are numbers: PHP's own rules.
$plain_number = 15;
$plain_float = 1.5;
$plain_list = [1];
$digit_text = '15';
$exponent_text = '1e1';
echo ($plain_number == 'k' . 15) ? 'y' : 'n';
echo ($plain_number === 'k' . $plain_number) ? 'y' : 'n';
echo ('k1.5' === 'k' . $plain_float) ? 'y' : 'n';
echo ('k1.5' == 'k' . $plain_float) ? 'y' : 'n';
echo ('k15' === 'k' . $digit_text) ? 'y' : 'n';
echo ($plain_list == 'k' . $plain_number) ? 'y' : 'n';
echo (null == 'k' . $plain_number) ? 'y' : 'n';
echo ('k' === 'k' . null) ? 'y' : 'n';
echo ('k1' === 'k' . true) ? 'y' : 'n';
echo ('k' === 'k' . false) ? 'y' : 'n';
echo ($digit_text == '1' . 5) ? 'y' : 'n';
echo ($exponent_text == '1' . 0) ? 'y' : 'n';
echo ('10' == '1e' . 1) ? 'y' : 'n';
echo ('abc' == 'ab' . 'c') ? 'y' : 'n';
echo ('k15' == 'K' . $plain_number) ? 'y' : 'n';
echo ('' === 'k' . $plain_number) ? 'y' : 'n';
echo ('k' === 'k' . $plain_number) ? 'y' : 'n', "\n";
