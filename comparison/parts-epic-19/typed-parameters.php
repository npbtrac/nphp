<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// calls to functions whose parameters have types, with values that have
// them. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$typed_total = 0;
$typed_check = 0;
$typed_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $given_number = rand(-1000, 1000);
    $given_label = 'n' . $given_number;
    $typed_total = $typed_total + add_whole($given_number, 7) + scale_whole($given_number, null);
    $typed_check = $typed_check + $given_number + 7 + $given_number * 2;
    if (join_words($given_label, $given_number) === 'n' . $given_number . ' ' . $given_number) { $typed_count++; }
}
echo $typed_total === $typed_check ? 'same' : 'different', ' ', $typed_count, "\n";

function add_whole(int $first_number, int $second_number) {
    return $first_number + $second_number;
}
function scale_whole(int|float $given_number, ?int $scale_factor) {
    if ($scale_factor === null) { return $given_number * 2; }
    return $given_number * $scale_factor;
}
function join_words(string $first_word, int|string $second_word) {
    return $first_word . ' ' . $second_word;
}
