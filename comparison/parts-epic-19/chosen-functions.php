<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// calls to functions with a body in each branch, of which the run picks
// one. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$chosen_total = 0;
$chosen_check = 0;
$chosen_step = rand(1, 2);
if ($chosen_step == 1) {
    function step_number($given_number) { return $given_number + 1; }
    function join_step($given_number) { return 'one ' . $given_number; }
} else {
    function step_number($given_number) { return $given_number + 2; }
    function join_step($given_number) { return 'two ' . $given_number; }
}
$chosen_word = $chosen_step == 1 ? 'one ' : 'two ';
$chosen_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $given_number = rand(-1000, 1000);
    $chosen_total = $chosen_total + step_number($given_number);
    $chosen_check = $chosen_check + $given_number + $chosen_step;
    if (join_step($given_number) === $chosen_word . $given_number) { $chosen_count++; }
}
echo $chosen_total === $chosen_check ? 'same' : 'different', ' ', $chosen_count, "\n";
