<?php
// '<text>' . <whole number> into a variable that holds nothing, a number,
// an array, a string of its own or one something else uses too; and the
// same join compared, with no string made, by ===, !==, == and !=.
$kept_items = [];
$text_total = '';
$number_total = 0;
$number_items = [0, 7, 9, 10, 99, 100, 9999, 10000, 123456, -1, -9999, -10000, PHP_INT_MAX, PHP_INT_MIN];
for ($turn_index = 0; $turn_index < 14; $turn_index++) {
    $joined_number = $number_items[$turn_index];
    // Nothing yet, then its own string, of another length each turn.
    $own_text = 'n' . $joined_number;
    $text_total .= $own_text;
    // A string an array uses too: the array keeps the old one.
    $kept_items[$turn_index] = $own_text;
    $own_text = 'other' . $joined_number;
    $text_total .= $own_text . $kept_items[$turn_index];
    // A number, an array, a float, a boolean, null.
    $held_value = $turn_index;
    $held_value = 'a' . $joined_number;
    $text_total .= $held_value;
    $held_value = [1, 2, [3]];
    $held_value = 'b' . $joined_number;
    $text_total .= $held_value;
    $held_value = 1.5;
    $held_value = 'c' . $joined_number;
    $held_value = true;
    $held_value = '' . $joined_number;
    $text_total .= $held_value;
    // The number's own variable.
    $self_value = $joined_number;
    $self_value = 'self' . $self_value;
    $text_total .= $self_value . ' ';
    // Moved into an array, and into one made on the way.
    $moved_items['k' . $turn_index] = 'moved' . $joined_number;
    $moved_items['deep'][$turn_index] = 'd' . $joined_number;
    $text_total .= $moved_items['k' . $turn_index] . $moved_items['deep'][$turn_index];
    // Compared with the join, which is read by nothing else.
    $number_total += $kept_items[$turn_index] === 'n' . $joined_number;
    $number_total += 2 * ($kept_items[$turn_index] !== 'n' . $joined_number);
    $number_total += 4 * ($kept_items[$turn_index] === 'm' . $joined_number);
    $number_total += 8 * ($kept_items[$turn_index] == 'n' . $joined_number);
    $number_total += 16 * ($kept_items[$turn_index] != 'n' . $turn_index);
    // == compares two strings that are numbers as numbers.
    $digit_text = '1' . $turn_index;
    $number_total += 32 * ($digit_text == '1' . $turn_index);
    $number_total += 64 * ('1' . $turn_index . '.0' == '1' . $turn_index);
    $number_total += 128 * ('1' . $turn_index . '.0' === '1' . $turn_index);
    // With what is no string.
    $number_total += 256 * ($turn_index === 'n' . $joined_number);
    $number_total += 512 * ($joined_number == '' . $joined_number);
    $number_total += 1024 * ([1] === 'n' . $joined_number);
    $number_total += 2048 * (null == 'n' . $joined_number);
    $same_value = 'same' . $turn_index;
    $same_value = $same_value === 'same' . $turn_index;
    $number_total += 4096 * $same_value;
    // Several parts, and parts that are no whole numbers.
    $label_text = "[$kept_items[$turn_index]] {$moved_items['deep'][$turn_index]}: $joined_number";
    $number_total += 8192 * ($label_text === '[n' . $joined_number . '] d' . $joined_number . ': ' . $joined_number);
    $number_total += 16384 * ($label_text !== '[n' . $joined_number . '] d' . $turn_index . ': ' . $joined_number);
    $number_total += 32768 * ('x1.5' === 'x' . 1.5) + 65536 * ('x1' === 'x' . true) + 131072 * ('x' === 'x' . null);
}
echo $number_total, "\n", $text_total, "\n";
echo count($kept_items), count($moved_items), count($moved_items['deep']), "\n";
