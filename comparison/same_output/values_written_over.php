<?php
// Results written over what a variable holds already: a float over a
// float, a string or a whole number, a number joined to a string that
// another variable shares, two additions in one step, and variables
// removed by a name worked out while running.
$held_value = 'a string long enough to have memory of its own';
$shared_text = $held_value;
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $half_number = $turn_index / 2;
    $held_value = $half_number * 1.5;
    echo $held_value, ' ';
    $held_value = 1.5 - $half_number + 0.25;
    echo $held_value, ' ';
    $held_value = $half_number + $held_value - 0.5;
    echo $held_value, ' ', $shared_text, "\n";
    $held_value = $turn_index % 2 === 0 ? $shared_text : $turn_index;
}
$held_items = 'x';
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $number_text = 'n' . $turn_index;
    $kept_text = $number_text;
    $number_text = 'm' . ($turn_index + 10);
    $number_text .= $turn_index;
    echo $kept_text, ' ', $number_text, "\n";
}
$first_count = PHP_INT_MAX - 1;
$second_count = 0.5;
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $first_count++;
    $second_count += 2;
    echo $first_count, ' ', $second_count, "\n";
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $variable_name = 'made_' . $turn_index;
    $$variable_name = $turn_index * 1.5;
    echo isset($$variable_name) ? 'set ' : 'not set ';
    unset($$variable_name);
    echo isset($$variable_name) ? 'set' : 'not set', "\n";
}
unset(${'never_made'});
