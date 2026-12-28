<?php
// Part of epic 20 (story 3): strings taken apart into words and bytes.
// Each turn takes one with numbers rand() gives apart; the totals are
// counted in two ways and must agree.
$number_total = 0;
$number_check = 0;
$count_total = 0;
$count_check = 0;
for ($turn_index = 0; $turn_index < 500000; $turn_index++) {
    $first_number = rand(100, 999);
    $second_number = rand(100, 999);
    $list_text = "$first_number,$second_number;17 all";
    // Between separators.
    for ($part_text = strtok($list_text, ',;'); $part_text !== false; $part_text = strtok(',; ')) {
        $number_total += (int) $part_text;
    }
    $number_check += $first_number + $second_number + 17;
    // Bytes as numbers, and back.
    $byte_number = ord($list_text[0]);
    $number_total += (int) chr($byte_number);
    $number_check += intdiv($first_number, 100);
    // Words, and the bytes used.
    $count_total += str_word_count("the number $first_number of words");
    $count_check += 4;
    $count_total += strlen(count_chars('item' . $byte_number, 3));
    $count_check += $byte_number === 55 ? 5 : 6;
    // The first byte of a set.
    if (strpbrk($list_text, ';:') === ';17 all') { $count_total++; }
    $count_check++;
}
echo $number_total, ' ', $number_check, "\n";
echo $count_total, ' ', $count_check, "\n";
