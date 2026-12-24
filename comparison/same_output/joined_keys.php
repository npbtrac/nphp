<?php
// Elements read by a key joined where it is used (`$items['k' . $n]`):
// keys that are there and not, keys that are whole numbers once joined,
// long keys, parts of every type, and each kind of read.
$label_items = [];
for ($label_number = 0; $label_number < 60; $label_number += 2) {
    $label_items['k' . $label_number] = $label_number;
    $label_items['long key of a label ' . $label_number] = -$label_number;
    $label_items[$label_number . 'x'] = 'text ' . $label_number;
}
$label_items['knull'] = null;
$label_items['klist'] = [1, 2];
$label_items['kempty'] = [];
$label_items[12] = 'twelve';
$label_items[-3] = 'below';
$label_items['05'] = 'text key';
$label_items['k1.5'] = 'half';
$label_items['k'] = 'bare';
$label_items['k1'] = 'one';
$key_total = 0;
$text_total = '';
for ($turn_index = 0; $turn_index < 300; $turn_index++) {
    $label_number = $turn_index * 7 % 64;
    $key_total += isset($label_items['k' . $label_number]) ? 1 : 0;
    $key_total += empty($label_items['k' . $label_number]) ? 0 : 2;
    $key_total += (int) ($label_items['k' . $label_number] ?? 1000);
    $key_total += isset($label_items['long key of a label ' . $label_number]) ? 5 : 0;
    $key_total += $label_items['long key of a label ' . $label_number] ?? 3;
    $text_total .= $label_items[$label_number . 'x'] ?? '-';
    // Keys that are whole numbers once joined, and some that only look it.
    $text_total .= $label_items['1' . $label_number % 3] ?? '.';
    $text_total .= $label_items['-' . $label_number % 5] ?? '.';
    $text_total .= $label_items['0' . $label_number % 7] ?? '.';
    // Three parts, and parts that are no whole numbers.
    $key_total += isset($label_items['k' . $label_number . '']) ? 1 : 0;
    $key_total += isset($label_items['k' . ($label_number + 0.5)]) ? 7 : 0;
    $key_total += isset($label_items['k' . ($label_number > 70)]) ? 11 : 0;
    $key_total += isset($label_items['k' . null]) ? 13 : 0;
    $key_total += isset($label_items['k' . ($label_number * 1000)]) ? 17 : 0;
    $key_total += isset($label_items['k' . -$label_number]) ? 19 : 0;
    if ($turn_index % 50 == 0) {
        // Values of other types: `null` is not set, a list is.
        $key_total += isset($label_items['k' . 'null']) ? 100 : 0;
        $key_total += isset($label_items['kl' . 'ist']) ? 100 : 0;
        $key_total += empty($label_items['kemp' . 'ty']) ? 100 : 0;
        $key_total += count($label_items['kli' . 'st']);
        // A plain read of a key that is there.
        $text_total .= $label_items['k' . 1];
    }
}
echo $key_total, ' ', count($label_items), "\n";
echo $text_total, "\n";
// A plain read of a key that is not there gives PHP's warning.
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $found_label = $label_items['missing' . $turn_index];
    echo $found_label === null ? 'null' : 'other', "\n";
}
// A list and a variable that is no array.
$plain_list = [10, 20, 30];
$plain_text = 'abc';
$list_total = 0;
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $list_total += $plain_list['' . $turn_index] ?? 1;
    $list_total += isset($plain_text['' . $turn_index]) ? 100 : 0;
    $list_total += isset($missing_items['k' . $turn_index]) ? 1000 : 0;
}
echo $list_total, "\n";
