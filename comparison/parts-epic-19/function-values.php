<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// functions as values: `name(...)` held in a variable and in an array,
// given to a function with a `callable` parameter, and the pipe (`|>`). The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$held_total = 0;
$held_check = 0;
$listed_total = 0;
$listed_check = 0;
$given_total = 0;
$given_check = 0;
$piped_total = 0;
$piped_check = 0;
$turn_count = 0;
$held_function = add_step(...);
$function_items = ['step' => add_step(...), 'scale' => scale_number(...)];
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $given_number = rand(1, 1000);
    $held_total += $held_function($given_number);
    $held_check += $given_number + 3;
    $chosen_key = rand(0, 1) ? 'step' : 'scale';
    $listed_total += $function_items[$chosen_key]($given_number);
    $listed_check += $chosen_key === 'step' ? $given_number + 3 : $given_number * 5;
    $given_total += apply_twice($held_function, $given_number);
    $given_check += $given_number + 6;
    $piped_total += $given_number |> add_step(...) |> scale_number(...);
    $piped_check += ($given_number + 3) * 5;
}

function add_step($some_number) {
    return $some_number + 3;
}
function scale_number($some_number) {
    return $some_number * 5;
}
function apply_twice(callable $given_function, $some_number) {
    return $given_function($given_function($some_number));
}
echo $held_total, ' ', $held_check, "\n";
echo $listed_total, ' ', $listed_check, "\n";
echo $given_total, ' ', $given_check, "\n";
echo $piped_total, ' ', $piped_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
