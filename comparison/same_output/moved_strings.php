<?php
// A string made for an element takes the place of the one the element
// held, turn after turn: what other variables, other arrays and copies
// hold of the old strings must stay as it was, whatever nphp does with
// the memory of the old one.
$name_map = ['name' => 'start', 'other' => 'same'];
$label_map = [];
$kept_text = '';
$kept_names = [];
$seen_text = '';
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $name_map['name'] = 'n' . $turn_index;
    $label_key = 'k' . $turn_index % 3;
    $label_map[$label_key] = 'label ' . $turn_index;
    $label_map[$turn_index % 2] = 'number ' . $turn_index;
    if ($turn_index % 4 == 1) {
        // Another variable holds the string the next turn writes over.
        $kept_text = $name_map['name'];
        $kept_names[] = $label_map[$label_key];
    }
    if ($turn_index == 5) {
        // A copy of the whole array: the old strings are the copy's too.
        $copied_map = $name_map;
        $copied_labels = $label_map;
    }
    if ($turn_index == 8) {
        // A long string in the element, then short ones again.
        $name_map['name'] = 'a long string that is no short one at all, ' . $turn_index;
        $seen_text .= $name_map['name'] . '|';
    }
    $seen_text .= $name_map['name'] . $label_map[$label_key] . $label_map[$turn_index % 2] . $kept_text . ' ';
}
echo $seen_text, "\n";
echo $name_map['name'], ' ', $name_map['other'], ' ', $kept_text, ' ', $copied_map['name'], ' ', $copied_labels['k2'], ' ', $copied_labels[1], "\n";
echo $kept_names[0], ' ', $kept_names[1], ' ', $kept_names[2], ' ', count($label_map), "\n";
// The same string put in two elements, then one written again.
$pair_map = ['first' => 'x', 'second' => 'y'];
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $made_text = 'made ' . $turn_index;
    $pair_map['first'] = $made_text;
    $pair_map['second'] = $made_text;
    $pair_map['first'] = 'again ' . $turn_index;
    echo $pair_map['first'], '/', $pair_map['second'], '/', $made_text, ' ';
}
echo "\n";
// Elements taken out by a whole-number key, there or not, of a list and
// of an array with other keys, and of a copy.
$number_list = [10, 20, 30, 40];
$mixed_map = [5 => 'five', 'five' => 5, 6 => 'six'];
$copied_list = $number_list;
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    unset($number_list[$turn_index + 1]);
    unset($mixed_map[5 + $turn_index]);
    unset($mixed_map[100]);
    unset($copied_list[3]);
    echo count($number_list), count($mixed_map), count($copied_list), ' ';
}
$number_list[] = 50;
$copied_list[] = 60;
echo isset($number_list[4]) ? 'at 4' : 'not at 4', ' ', isset($copied_list[3]) ? 'at 3' : 'not at 3', ' ', $mixed_map['five'], "\n";
function fill_names($name_count) {
    $name_map = ['name' => ''];
    $name_total = '';
    for ($name_index = 0; $name_index < $name_count; $name_index++) {
        $name_map['name'] = 'f' . $name_index;
        $name_total .= $name_map['name'];
    }
    return $name_total;
}
echo fill_names(5), ' ', fill_names(3), "\n";
