<?php
// Elements of arrays inside a string: each as PHP writes it, with what
// PHP says about one that is no string or number, in its turn.
$text_items = ['name' => 'n', 3 => 5, 'part' => 1.5, 'yes' => true, 'no' => false, 'none' => null];
$text_items['inner'] = [1, 2];
$text_total = '';
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $text_items['name'] = 'n' . $turn_index;
    $text_items[3] = $turn_index * 1000;
    $label_text = "[$text_items[name]] {$text_items['name']}: $text_items[3]";
    $text_total .= $label_text . ' ';
    $text_total .= "$text_items[part]|$text_items[yes]|$text_items[no]|$text_items[none]| ";
    // The same element twice, and the string it is, unchanged after.
    $twice_text = "$text_items[name]$text_items[name]";
    $text_items['name'] .= '!';
    $text_total .= $twice_text . $text_items['name'] . ' ';
}
echo $text_total, "\n";
// An array inside a string: PHP's warning, then "Array".
echo "<$text_items[inner]> <{$text_items['name']}>\n";
// An element that isn't there: PHP's warning, then nothing.
echo "<$text_items[missing]> <$text_items[3]>\n";
