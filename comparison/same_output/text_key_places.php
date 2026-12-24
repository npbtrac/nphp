<?php
// Elements looked for by a string made again each time (`'k' . $n`): the
// place a key was last found at is used again only for the same bytes, in
// the same table, while the element is there.
$label_items = [];
$other_items = [];
$key_total = 0;
$text_total = '';
for ($turn_index = 0; $turn_index < 400; $turn_index++) {
    $label_number = $turn_index * 7 % 53;
    $label_key = 'k' . $label_number;
    $label_items[$label_key] = $turn_index;
    $key_total += $label_items[$label_key];
    $key_total += $label_items['k' . $label_number];
    // The same bytes in another table, and keys that differ by one byte.
    $key_total += $other_items[$label_key] ?? 1;
    $key_total += $label_items['j' . $label_number] ?? 2;
    $key_total += $label_items['k' . ($label_number + 60)] ?? 3;
    if ($turn_index % 3 == 0) {
        $other_items[$label_key] = -$turn_index;
    }
    if ($turn_index % 5 == 0) {
        unset($label_items[$label_key]);
        $key_total += isset($label_items[$label_key]) ? 1000 : 4;
        $key_total += $label_items[$label_key] ?? 5;
    }
    if ($turn_index % 97 == 0) {
        // A table that is emptied and filled again has its keys at
        // other places.
        $label_items = [];
        $label_items['k' . ($label_number + 1)] = 9;
    }
}
echo $key_total, ' ', count($label_items), ' ', count($other_items), "\n";
// Keys of every length: one byte, two, three, four to seven, eight and
// more, and keys that are the same but for the first, the middle or the
// last byte.
$length_items = [];
$key_texts = ['', 'a', 'b', 'ab', 'ac', 'bb', 'abc', 'abd', 'adc', 'bbc', 'abcd', 'abce', 'bbcd',
    'abcde', 'abcdx', 'abxde', 'abcdefg', 'abcdefgh', 'abcdefgx', 'xbcdefgh', 'abcdxfgh',
    'abcdefghi', 'abcdefghijklmnop', 'abcdefghijklmnox', 'abcdefghijklmnopqrstuvwxyz0123456789',
    'abcdefghijklmnopqrstuvwxyz012345678x'];
for ($turn_index = 0; $turn_index < count($key_texts); $turn_index++) {
    $length_items[$key_texts[$turn_index]] = $turn_index;
}
for ($round_index = 0; $round_index < 3; $round_index++) {
    for ($turn_index = 0; $turn_index < count($key_texts); $turn_index++) {
        $key_text = $key_texts[$turn_index] . '';
        $text_total .= $length_items[$key_text] . ',';
        $text_total .= isset($length_items[$key_text . 'z']) ? 'y' : 'n';
        $length_items[$key_text] += 100;
    }
    $text_total .= "\n";
}
echo $text_total;
echo count($length_items), ' ', $length_items[''], ' ', $length_items['abc'], ' ', $length_items['abcdefghi'], "\n";
// A key changed where it is: the string a variable holds, joined in
// place, is another key afterwards.
$name_items = ['n1' => 'one', 'n2' => 'two', 'n12' => 'twelve'];
$name_key = 'n';
$name_key .= 1;
echo $name_items[$name_key], ' ';
$name_key .= 2;
echo $name_items[$name_key], ' ';
$name_key = 'n' . 2;
echo $name_items[$name_key], ' ', $name_items[$name_key . 'x'] ?? 'none', "\n";
