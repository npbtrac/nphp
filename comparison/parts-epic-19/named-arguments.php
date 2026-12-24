<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// arguments given by name, out of order, and with one left out before the
// last. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$named_total = 0;
$named_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // Arguments given by name: out of order, and with one left out.
    $named_number = rand(1, 1000);
    $named_step = rand(1, 9);
    $named_total += add_step(step_number: $named_step, some_number: $named_number);
    $named_label = join_label($named_number, label_end: '?');
    $named_total += $named_label === 'n' . $named_number . '?';
    $named_check += $named_number + $named_step + 1;
}

function add_step($some_number, $step_number = 3) {
    return $some_number + $step_number;
}
function join_label($label_number, $label_start = 'n', $label_end = '!') {
    return $label_start . $label_number . $label_end;
}
echo $named_total, ' ', $named_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
