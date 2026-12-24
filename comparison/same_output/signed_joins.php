<?php
// Whole numbers of both signs joined to strings and compared with joined
// strings in loops, around every length a short number can have (epic
// 19). nphp must print exactly what PHP 8.5.13 prints, in both modes.
function join_step($given_number) { return 'one ' . $given_number; }
$edge_list = [0, 1, 9, 10, 99, 100, 999, 1000, 9999, 10000, 10001, 123456789, 9223372036854775807, -9223372036854775807 - 1];
$word = rand(1, 1) ? 'one ' : 'two ';
$long_word = str_part($word);
function str_part($word) {
    for ($index = 0; $index < 60; $index++) { $word .= 'abcd'; }
    return $word;
}
for ($edge_index = 0; $edge_index < count($edge_list); $edge_index++) {
    for ($turn_index = 0; $turn_index < 6; $turn_index++) {
        $number = $edge_list[$edge_index];
        if ($turn_index % 2 && $edge_index < 13) { $number = -$number; }
        $label = 'n' . $number;
        $first_label = "$number";
        $long_label = 'a label of some length, longer than one word ' . $number;
        $pair_label = $number . ':' . $number;
        echo $label, ' ', $first_label, ' ', $long_label, ' ', $pair_label, ' ';
        echo join_step($number) === $word . $number ? 'same' : 'different', ' ';
        echo join_step($number) === $word . ($number . 'x') ? 'same' : 'different', ' ';
        echo join_step($number) === $word . '-' . $number ? 'same' : 'different', ' ';
        echo $long_word . $number === $long_word . $number . $number ? 'same' : 'different', ' ';
        echo $long_word . $number . $number === $long_word . $number . $number ? 'same' : 'different', ' ';
        $kept_label = $label;
        $label = 'n' . -$turn_index;
        echo $kept_label, ' ', $label, "\n";
    }
}
