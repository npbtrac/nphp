<?php
// Joins of two short strings, of every length from 0 to 18, over and over
// into the same variable: written over the string it held before, and
// shared strings left as they are.
$long_text = 'abcdefghijklmnopqr';
$other_text = 'ABCDEFGHIJKLMNOPQR';
$first_items = [''];
$last_items = [''];
$first_text = '';
$last_text = '';
for ($text_index = 0; $text_index < 18; $text_index++) {
    $first_text .= $long_text[$text_index];
    $last_text .= $other_text[$text_index];
    $first_items[] = $first_text;
    $last_items[] = $last_text;
}
$kept_items = [];
$joined_text = 'start';
foreach ($first_items as $first_index => $first_text) {
    foreach ($last_items as $last_index => $last_text) {
        $joined_text = $first_text . $last_text;
        echo $joined_text, ' ';
        if (($first_index + $last_index) % 5 === 0) {
            $kept_items[] = $joined_text;
        }
        $joined_text = $last_items[$last_index] . $first_items[$last_index];
        echo $joined_text, ' ', $first_items[$first_index] . $last_items[$last_index] === $first_text . $last_text ? 1 : 0, "\n";
        $joined_text = $joined_text . $first_text;
        echo $joined_text, ' ';
        $joined_text = $last_text . $joined_text;
        echo $joined_text, "\n";
        if ($last_index % 4 === 0) {
            $joined_text = '';
        }
    }
}
foreach ($kept_items as $kept_text) {
    echo $kept_text, ' ';
}
foreach ($first_items as $first_index => $first_text) {
    echo $first_text, $last_items[$first_index], "\n";
}
// The joined string a function is given is gone after the call.
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $first_text = $first_items[$turn_index % 19];
    echo ctype_lower($first_text . $first_items[18 - $turn_index % 19]) ? 1 : 0;
    echo ctype_upper($first_text . $last_items[$turn_index * 7 % 19]) ? 1 : 0;
}
echo "\n";
