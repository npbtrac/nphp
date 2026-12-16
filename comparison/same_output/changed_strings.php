<?php
// Strings changed in place, then compared: what a string held before never
// counts (epic 17, stories 4 and 5).
function show_comparisons($left, $right) {
    echo "[$left] ", $left === $right ? 'same' : 'other', ' ', $left == $right ? 'equal' : 'unequal',
        ' ', $left <=> $right, ' ', $left < $right ? 'below' : 'not below', "\n";
}
// Padded past the end: alone, shared, and past what a short string holds.
$first = 'ab'; $first[5] = 'x'; show_comparisons($first, 'ab   x');
$base = 'ab'; $second = $base; $second[5] = 'x'; show_comparisons($second, 'ab   x'); echo $base, "\n";
$base = 'a'; $third = $base; $third[21] = 'z'; show_comparisons($third, 'a                    z');
$fourth = $base; $fourth[22] = 'z'; show_comparisons($fourth, 'a                     z');
$fifth = $base; $fifth[90] = 'z'; show_comparisons($fifth, 'a' . '                                                                                         ' . 'z');
// A long string's memory, then a short one's, for another string.
for ($turn = 0; $turn < 6; $turn++) {
    $long_part = $turn % 2 == 0 ? 'abcdefghijklmnopqrst' : 'a';
    $label = "{$long_part}-$turn";
    show_comparisons($label, $turn % 2 == 0 ? 'abcdefghijklmnopqrst-' . $turn : 'a-' . $turn);
    $short = $turn % 2 == 0 ? "abc$turn" : "$turn";
    show_comparisons($short, $turn % 2 == 0 ? 'abc' . $turn : '' . $turn);
    $letter = $label[-1];
    show_comparisons($letter, '' . $turn);
    $letter[0] = 'q';
    show_comparisons($letter, 'q');
}
// Numbers written over, and as parts.
$number = '1000'; $number[1] = 'e'; show_comparisons($number, '10'); show_comparisons($number, '1e00');
$copy = $number; $copy[1] = '2'; show_comparisons($copy, '1200'); show_comparisons($number, $copy);
$one = 1; $zero = 0; show_comparisons("{$one}{$zero}", '1e1'); show_comparisons("$one$zero", "1$zero");
echo eval('$text = "x"; $same = $text; $same[3] = "y"; return $same === "x  y" ? "same" : "other";'), "\n";
