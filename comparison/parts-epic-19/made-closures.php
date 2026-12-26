<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// closures that a function makes, each with the values of its call, and
// that go on after it: four are kept at a time, and each is called later. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$kept_items = [make_adder(1, 'a'), make_adder(2, 'b'), make_adder(3, 'c'), make_adder(4, 'd')];
$kept_numbers = [1, 2, 3, 4];
$made_total = 0;
$made_check = 0;
$text_count = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $item_place = $turn_index % 4;
    $given_number = rand(1, 1000);
    $made_total += $kept_items[$item_place]($given_number);
    $made_check += $kept_numbers[$item_place] + $given_number;
    $kept_items[$item_place] = make_adder($given_number, 'n' . $given_number);
    $kept_numbers[$item_place] = $given_number;
    if ($kept_items[$item_place](null) === 'n' . $given_number) {
        $text_count++;
    }
}

function make_adder($first_number, $number_label) {
    return function ($second_number) use ($first_number, $number_label) {
        return $second_number === null ? $number_label : $first_number + $second_number;
    };
}
echo $made_total, ' ', $made_check, "\n";
echo $text_count, ' ', $turn_index, "\n";
echo $turn_count, ' ', $turn_index, "\n";
