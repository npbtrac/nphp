<?php
// A string key looked for and not there, then added after the array's
// other elements changed: nphp remembers where the key's place would be,
// and must forget it when a place of the array is taken or free again.
// Where a key stands depends on a number drawn at each start, so each
// case is tried with many keys.
$item_values = [];
$name_text = 'none';
$three_number = 3;
$lost_count = 0;
$hidden_count = 0;
$wrong_count = 0;

// The array's only element is removed between the two.
for ($turn_index = 0; $turn_index < 400; $turn_index++) {
    $item_values = [];
    $item_values[$turn_index] = 1;
    $item_values['other'] = 2;
    unset($item_values['other']);
    $wrong_count += isset($item_values[$name_text . $three_number]) ? 1 : 0;
    unset($item_values[$turn_index]);
    $item_values['none3'] = 3;
    $lost_count += isset($item_values[$name_text . $three_number]) ? 0 : 1;
    $item_values['more'] = 4;
    $item_values['none3'] = 5;
    $wrong_count += count($item_values) === 2 ? 0 : 1;
}
echo $lost_count, ' ', $wrong_count, "\n";

// The same, and another element is added first.
for ($turn_index = 0; $turn_index < 400; $turn_index++) {
    $item_values = [];
    $item_values[$turn_index] = 1;
    $item_values['other'] = 2;
    unset($item_values['other']);
    $wrong_count += isset($item_values[$name_text . $three_number]) ? 1 : 0;
    unset($item_values[$turn_index]);
    $item_values[$turn_index + 7] = 5;
    $item_values['none3'] = 6;
    $hidden_count += isset($item_values[$turn_index + 7]) ? 0 : 1;
    $item_values['more'] = 7;
    unset($item_values[$turn_index + 7]);
    $wrong_count += count($item_values) === 2 ? 0 : 1;
    $wrong_count += isset($item_values[$name_text . $three_number]) ? 0 : 1;
}
echo $hidden_count, ' ', $wrong_count, "\n";

// The key looked for in the empty array, by a variable.
for ($turn_index = 0; $turn_index < 400; $turn_index++) {
    $key_text = $name_text . $turn_index;
    $item_values = [];
    $item_values[$turn_index] = 1;
    $item_values['other'] = 2;
    unset($item_values['other'], $item_values[$turn_index]);
    $wrong_count += isset($item_values[$key_text]) ? 1 : 0;
    $item_values[$turn_index + 7] = 5;
    $item_values[$key_text] = 6;
    $hidden_count += isset($item_values[$turn_index + 7]) ? 0 : 1;
    $item_values['more'] = 7;
    unset($item_values[$turn_index + 7]);
    $wrong_count += count($item_values) === 2 ? 0 : 1;
}
echo $hidden_count, ' ', $wrong_count, "\n";

// One array that keeps few elements, turn by turn.
$item_values = [];
for ($turn_index = 0; $turn_index < 400; $turn_index++) {
    $item_values[$turn_index % 90 + 5] = $turn_index;
    $wrong_count += isset($item_values[$name_text . $turn_index % 9]) ? 1 : 0;
    if ($turn_index % 9 === 4) {
        $item_values['none3'] = $turn_index;
        $wrong_count += isset($item_values[$turn_index % 90 + 5]) ? 0 : 1;
        unset($item_values['none3']);
    }
    unset($item_values[$turn_index % 90 + 5]);
    $wrong_count += count($item_values);
}
echo $wrong_count, "\n";
