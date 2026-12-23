<?php
// Floats that one step of a compiled program hands to the next one: every
// way in and out of a register, with what must not take it.

function show_value($shown_value)
{
    // With the digits echo leaves out.
    echo $shown_value, ' ', fmod($shown_value * 1048576, 1), "\n";
}

function hold_floats($first_value, $second_value)
{
    // A float on the left, on the right, and on both sides.
    show_value(sqrt($first_value) * 10);
    show_value(10 - sqrt($first_value));
    show_value(sqrt($first_value) - sqrt($second_value));
    show_value(1.5 / exp($first_value));
    show_value(round($first_value) / $second_value);
    show_value($second_value / ceil($first_value));
    // A call in a call, and as the second value.
    show_value(round(log(exp($first_value / 10)) * 10));
    show_value(hypot($first_value, sqrt($second_value)));
    show_value(fmod($first_value, floor($second_value)));
    show_value(pow($second_value, sqrt($first_value)));
    show_value(sqrt($first_value) ** 2);
    show_value(sqrt($second_value) % 3);
    show_value(-sqrt($first_value));
    // A step in between, and a jump between.
    $kept_value = floor($first_value) + 1;
    show_value($kept_value * 2 + $kept_value);
    show_value(($first_value > 2 ? sqrt($first_value) : 7) * 3);
    show_value(sqrt($first_value) * ($second_value > 1 ? 2 : 3));
    // Constants that are no float or whole number.
    show_value(sqrt($first_value) + true);
    show_value(sqrt($first_value) * '2.5');
    show_value(null - floor($first_value));
    show_value(sqrt($first_value) * ($second_value > 1));
}

hold_floats(4, 9);
hold_floats(2.5, 0.75);
hold_floats(0.25, 3);
hold_floats(1e300, 1e-300);
hold_floats(sqrt(-1), 2);
hold_floats(-log(0), 5);
hold_floats(-3.5, 2);
hold_floats('16', '2');

// At the top of a script, over a slot that held a string.
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $changed_value = 'text ' . $turn_index;
    $changed_value = floor($turn_index * 1.5) * 2;
    show_value($changed_value);
    show_value(sqrt($turn_index) + 1 + $turn_index);
}

// Warnings and errors on the way: the last one ends the script.
show_value(sqrt(4) * '3 apples');
show_value(sqrt(9) + $missing_value);
show_value(floor(-log(0)) / 0.5);
$zero_value = $turn_index - 4;
show_value(sqrt(4) / $zero_value);
