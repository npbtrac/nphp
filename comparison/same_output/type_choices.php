<?php
// Tests of a type one after the other on one value, sums of what they
// choose, settype on variables, and numbers written as text (epic 20,
// story 1): the interpreter joins the steps of most of these loops.
$value_list = [1, 2.5, 'x', '7', null, true, [1], fn() => 1];
for ($turn_index = 0; $turn_index < 24; $turn_index++) {
    $tested_value = $value_list[$turn_index % 8];
    if (is_int($tested_value)) { echo 'i'; }
    elseif (is_float($tested_value)) { echo 'f'; }
    elseif (is_numeric($tested_value)) { echo 'n'; }
    elseif (is_string($tested_value)) { echo 's'; }
    elseif (is_null($tested_value)) { echo '0'; }
    elseif (is_scalar($tested_value)) { echo 'b'; }
    elseif (is_object($tested_value)) { echo 'o'; }
    elseif (is_countable($tested_value)) { echo 'c'; }
}
echo "\n";
// Two values in one chain, and tests something else reads too.
$short_list = [1, 'x', 2.5];
for ($turn_index = 0; $turn_index < 9; $turn_index++) {
    $first_value = $short_list[$turn_index % 3];
    $second_value = $short_list[($turn_index + 1) % 3];
    if (is_int($first_value)) { echo 'i'; }
    elseif (is_int($second_value)) { echo 'I'; }
    elseif (is_string($first_value)) { echo 's'; }
    if ($is_whole = is_int($first_value)) { echo '1'; }
    elseif ($is_text = is_string($first_value)) { echo '2'; }
    echo $is_whole ? 'T' : 'F', isset($is_text) && $is_text ? 'U' : 'V';
    echo is_int($first_value) || is_string($first_value) ? 'y' : 'n', is_scalar($first_value) && !is_float($first_value) ? 'y' : 'n';
    echo is_int($first_value) ? 1 : (is_string($first_value) ? 2 : 3), ' ';
}
echo "\n";
// A variable with no value in some turns, and references.
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    if ($turn_index === 2) { $late_value = 'a'; }
    if (is_int($late_value)) { echo 'i'; }
    elseif (is_string($late_value)) { echo 's'; }
    elseif (is_null($late_value)) { echo '0'; }
    $late_total = ($late_total ?? 0) + (is_null($late_value) ? 1 : 0);
    if ($turn_index === 3) { unset($late_value); }
}
echo $late_total, "\n";
for ($turn_index = 0; $turn_index < 9; $turn_index++) {
    $shared_value = &$short_list[$turn_index % 3];
    if (is_int($shared_value)) { echo 'i'; $shared_value = 'n'; }
    elseif (is_string($shared_value)) { echo 's'; $shared_value = 0.5; }
    elseif (is_float($shared_value)) { echo 'f'; $shared_value = 4; }
    unset($shared_value);
}
echo "\n";
// `$total += is_...($value) ? 1 : 0` with totals of every kind.
foreach ([0, 0.5, '3', PHP_INT_MAX - 2, true] as $start_total) {
    $found_total = $start_total;
    $other_total = 0;
    for ($turn_index = 0; $turn_index < 16; $turn_index++) {
        $tested_value = $value_list[$turn_index % 8];
        $found_total += is_scalar($tested_value) ? 1 : 0;
        $found_total += is_numeric($tested_value) ? 2 : 1;
        $other_total += is_int($tested_value) ? 5 : -3;
        $other_total += is_float($tested_value) ? 1000 : 20;
    }
    echo $found_total, gettype($found_total), $other_total, ' ';
}
echo "\n";
// What settype gives, read or not; variables with and without a value.
function change_text($changed_value) { settype($changed_value, 'string'); return $changed_value; }
echo change_text(5), change_text(null), change_text(1.5), change_text(true), change_text([1]), "\n";
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    if ($turn_index === 2) { unset($changed_value); }
    settype($changed_value, 'string');
    $changed_value .= '7q';
    settype($changed_value, 'int');
    echo $changed_value, settype($changed_value, 'string') ? 'T' : 'F';
    if (settype($changed_value, 'float')) { echo $changed_value + 0.5; }
    $is_changed = settype($changed_value, 'bool');
    echo gettype($changed_value), gettype($is_changed), ' ';
}
echo "\n";
// Numbers of every length as text: alone, before and after a string.
foreach ([0, 9, 10, 99, 100, 9999, 10000, 99999, 100000, 9999999, 10000000, 99999999, 100000000, 123456789012, -1, -10000, PHP_INT_MAX, PHP_INT_MIN] as $written_number) {
    $number_text = (string) $written_number;
    $kept_text = $number_text;
    echo $number_text, isset($number_text[8]) ? 1 : 0, 'k' . $written_number, $written_number . 'k', "0x$written_number";
    $number_text = $written_number . $kept_text;
    echo $number_text, "a long enough piece of text $written_number", "$written_number a long enough piece of text\n";
}
echo $kept_text, "\n";
