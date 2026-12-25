<?php
// One part of script-epic-34.php alone, in its loop of 1,000,000 turns:
// ctype_xdigit on a string made of two random pieces, both of which may be
// empty. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$piece_items = ['', '42', '7', 'hello', 'World', 'a1', 'F0', ' ', "\t\n", '-', '?!', "\x01", 'ABC', 'xyz'];
// Whether a piece has a byte that isn't one of the hexadecimal digits.
$wrong_items = [0, 0, 0, 1, 1, 0, 0, 1, 1, 1, 1, 1, 0, 1];
$kind_count = 0;
$kind_check = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $first_index = rand(0, 13);
    $second_index = rand(0, 13);
    $joined_text = $piece_items[$first_index] . $piece_items[$second_index];
    if (ctype_xdigit($joined_text)) {
        $kind_count++;
    }
    if ($first_index + $second_index > 0 && $wrong_items[$first_index] + $wrong_items[$second_index] === 0) {
        $kind_check++;
    }
}
echo $kind_count === $kind_check ? 'same' : 'different', ' ', $turn_index, "\n";
