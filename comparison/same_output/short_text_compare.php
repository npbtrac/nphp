<?php
// `===` and `!==` with a string of 1 to 8 bytes written in the script,
// which compiler mode compares as one word: strings of every length, of
// the same length with another first, middle or last byte, with bytes PHP
// strings may hold anywhere (a zero byte, a byte past 127), and every
// other kind of value.
function test_value($tested_value)
{
    $given_text = '';
    $is_one = $tested_value === 'n';
    $is_two = $tested_value === 'na';
    $is_three = $tested_value === 'nam';
    $is_four = $tested_value === 'name';
    $is_five = $tested_value === 'names';
    $is_seven = $tested_value === 'name_of';
    $is_eight = $tested_value === 'name_of_';
    $is_nine = $tested_value === 'name_of_9';
    $not_four = $tested_value !== 'name';
    $not_eight = $tested_value !== 'name_of_';
    $is_zero = $tested_value === "a\0b";
    $is_high = $tested_value === "\xFF\xFE\xFD\xFC";
    $is_empty = $tested_value === '';
    foreach ([$is_one, $is_two, $is_three, $is_four, $is_five, $is_seven, $is_eight, $is_nine,
        $not_four, $not_eight, $is_zero, $is_high, $is_empty] as $each_answer) {
        $given_text .= $each_answer ? '1' : '0';
    }
    if ($tested_value === 'n') {
        $given_text .= ' n';
    }
    if ($tested_value !== 'name') {
        $given_text .= ' other';
    }
    if ($tested_value === 'name_of') {
        $given_text .= ' seven';
    } elseif ($tested_value === "a\0b" || $tested_value === "\xFF\xFE\xFD\xFC") {
        $given_text .= ' bytes';
    }
    while ($tested_value === 'name_of_') {
        $given_text .= ' eight';
        $tested_value .= '9';
    }
    return $given_text . "\n";
}
$name_text = '';
for ($letter_index = 0; $letter_index < 10; $letter_index++) {
    // Made while the script runs, and written in it.
    echo test_value($name_text);
    $name_text .= 'name_of_9x'[$letter_index];
}
foreach (['Name', 'nBme', 'namE', 'nam', "nam\0", "name\0", 'name_oF_', 'Name_of_', 'name_of', "a\0b",
    "a\0c", "a\0", "\xFF\xFE\xFD\xFC", "\xFF\xFE\xFD\x7C", 'name_of_9', 'name_of_8'] as $each_text) {
    echo test_value($each_text);
}
foreach ([null, true, false, 0, 1, -5, 1.5, NAN, [], ['name'], 'name' => 'name'] as $each_key => $each_value) {
    echo test_value($each_value);
    echo $each_key === 'name' ? 'key' : 'place', $each_key !== 'name' ? '!' : '', "\n";
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    if ($turn_index === 1) {
        $late_text = 'late';
    }
    var_dump(@$late_text === 'late', @$late_text !== 'late');
    if (@$late_text === 'late') {
        echo "late\n";
    }
}
$shared_text = 'name';
$other_text = &$shared_text;
for ($turn_index = 0; $turn_index < 2; $turn_index++) {
    var_dump($other_text === 'name', $shared_text !== 'name');
    $other_text = 'names';
}
for ($turn_index = 0; $turn_index < 2; $turn_index++) {
    var_dump($unset_text === 'name', $unset_text !== 'name');
}
