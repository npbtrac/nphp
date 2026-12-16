<?php
// Every operator that gives a variable a value, and ++ and -- before and
// after one (epic 17, story 3), on every pair of these values where PHP
// doesn't stop the script: as a value, as a statement, and on a variable
// found by its name.
function pick_value($value_number) {
    if ($value_number == 0) { return 0; }
    if ($value_number == 1) { return 1; }
    if ($value_number == 2) { return -1; }
    if ($value_number == 3) { return 7; }
    if ($value_number == 4) { return -7; }
    if ($value_number == 5) { return 3; }
    if ($value_number == 6) { return 63; }
    if ($value_number == 7) { return PHP_INT_MAX; }
    if ($value_number == 8) { return PHP_INT_MIN; }
    if ($value_number == 9) { return 2.5; }
    if ($value_number == 10) { return -2.5; }
    if ($value_number == 11) { return 0.5; }
    if ($value_number == 12) { return -0.0; }
    if ($value_number == 13) { return 1e20; }
    if ($value_number == 14) { return INF; }
    if ($value_number == 15) { return NAN; }
    if ($value_number == 16) { return '5'; }
    if ($value_number == 17) { return '2.5'; }
    if ($value_number == 18) { return ' 12 '; }
    if ($value_number == 19) { return '7 dwarves'; }
    if ($value_number == 20) { return true; }
    if ($value_number == 21) { return false; }
    if ($value_number == 22) { return null; }
    if ($value_number == 23) { return 'abc'; }
    if ($value_number == 24) { return ''; }
    if ($value_number == 25) { return 'a'; }
    if ($value_number == 26) { return 'Az'; }
    if ($value_number == 27) { return 'zZ9'; }
    if ($value_number == 28) { return 'a longer string, kept apart'; }
}
function show_value($shown_value) {
    if ($shown_value === null) { echo 'null '; }
    elseif ($shown_value === true) { echo 'true '; }
    elseif ($shown_value === false) { echo 'false '; }
    elseif ($shown_value === $shown_value . '') { echo '"', $shown_value, '" '; }
    else { echo $shown_value, ' '; }
}
function assign_add($left_value, $right_value) {
    $first_value = $left_value;
    show_value($left_value += $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $left_value += $right_value;
    show_value($left_value);
    $left_value = $first_value;
    $name_text = 'left_' . 'value';
    show_value($$name_text += $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $$name_text += $right_value;
    show_value($left_value);
    echo "\n";
}
function assign_subtract($left_value, $right_value) {
    $first_value = $left_value;
    show_value($left_value -= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $left_value -= $right_value;
    show_value($left_value);
    $left_value = $first_value;
    $name_text = 'left_' . 'value';
    show_value($$name_text -= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $$name_text -= $right_value;
    show_value($left_value);
    echo "\n";
}
function assign_multiply($left_value, $right_value) {
    $first_value = $left_value;
    show_value($left_value *= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $left_value *= $right_value;
    show_value($left_value);
    $left_value = $first_value;
    $name_text = 'left_' . 'value';
    show_value($$name_text *= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $$name_text *= $right_value;
    show_value($left_value);
    echo "\n";
}
function assign_divide($left_value, $right_value) {
    $first_value = $left_value;
    show_value($left_value /= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $left_value /= $right_value;
    show_value($left_value);
    $left_value = $first_value;
    $name_text = 'left_' . 'value';
    show_value($$name_text /= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $$name_text /= $right_value;
    show_value($left_value);
    echo "\n";
}
function assign_modulo($left_value, $right_value) {
    $first_value = $left_value;
    show_value($left_value %= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $left_value %= $right_value;
    show_value($left_value);
    $left_value = $first_value;
    $name_text = 'left_' . 'value';
    show_value($$name_text %= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $$name_text %= $right_value;
    show_value($left_value);
    echo "\n";
}
function assign_power($left_value, $right_value) {
    $first_value = $left_value;
    show_value($left_value **= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $left_value **= $right_value;
    show_value($left_value);
    $left_value = $first_value;
    $name_text = 'left_' . 'value';
    show_value($$name_text **= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $$name_text **= $right_value;
    show_value($left_value);
    echo "\n";
}
function assign_and($left_value, $right_value) {
    $first_value = $left_value;
    show_value($left_value &= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $left_value &= $right_value;
    show_value($left_value);
    $left_value = $first_value;
    $name_text = 'left_' . 'value';
    show_value($$name_text &= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $$name_text &= $right_value;
    show_value($left_value);
    echo "\n";
}
function assign_or($left_value, $right_value) {
    $first_value = $left_value;
    show_value($left_value |= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $left_value |= $right_value;
    show_value($left_value);
    $left_value = $first_value;
    $name_text = 'left_' . 'value';
    show_value($$name_text |= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $$name_text |= $right_value;
    show_value($left_value);
    echo "\n";
}
function assign_xor($left_value, $right_value) {
    $first_value = $left_value;
    show_value($left_value ^= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $left_value ^= $right_value;
    show_value($left_value);
    $left_value = $first_value;
    $name_text = 'left_' . 'value';
    show_value($$name_text ^= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $$name_text ^= $right_value;
    show_value($left_value);
    echo "\n";
}
function assign_left($left_value, $right_value) {
    $first_value = $left_value;
    show_value($left_value <<= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $left_value <<= $right_value;
    show_value($left_value);
    $left_value = $first_value;
    $name_text = 'left_' . 'value';
    show_value($$name_text <<= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $$name_text <<= $right_value;
    show_value($left_value);
    echo "\n";
}
function assign_right($left_value, $right_value) {
    $first_value = $left_value;
    show_value($left_value >>= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $left_value >>= $right_value;
    show_value($left_value);
    $left_value = $first_value;
    $name_text = 'left_' . 'value';
    show_value($$name_text >>= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $$name_text >>= $right_value;
    show_value($left_value);
    echo "\n";
}
function assign_join($left_value, $right_value) {
    $first_value = $left_value;
    show_value($left_value .= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $left_value .= $right_value;
    show_value($left_value);
    $left_value = $first_value;
    $name_text = 'left_' . 'value';
    show_value($$name_text .= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $$name_text .= $right_value;
    show_value($left_value);
    echo "\n";
}
function assign_fill($left_value, $right_value) {
    $first_value = $left_value;
    show_value($left_value ??= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $left_value ??= $right_value;
    show_value($left_value);
    $left_value = $first_value;
    $name_text = 'left_' . 'value';
    show_value($$name_text ??= $right_value);
    show_value($left_value);
    $left_value = $first_value;
    $$name_text ??= $right_value;
    show_value($left_value);
    echo "\n";
}
function step_up($left_value) {
    $first_value = $left_value;
    show_value(++$left_value);
    show_value($left_value);
    $left_value = $first_value;
    ++$left_value;
    show_value($left_value);
    $left_value = $first_value;
    $name_text = 'left_' . 'value';
    show_value(++$$name_text);
    show_value($left_value);
    echo "\n";
}
function step_down($left_value) {
    $first_value = $left_value;
    show_value(--$left_value);
    show_value($left_value);
    $left_value = $first_value;
    --$left_value;
    show_value($left_value);
    $left_value = $first_value;
    $name_text = 'left_' . 'value';
    show_value(--$$name_text);
    show_value($left_value);
    echo "\n";
}
function step_after_up($left_value) {
    $first_value = $left_value;
    show_value($left_value++);
    show_value($left_value);
    $left_value = $first_value;
    $left_value++;
    show_value($left_value);
    $left_value = $first_value;
    $name_text = 'left_' . 'value';
    show_value($$name_text++);
    show_value($left_value);
    echo "\n";
}
function step_after_down($left_value) {
    $first_value = $left_value;
    show_value($left_value--);
    show_value($left_value);
    $left_value = $first_value;
    $left_value--;
    show_value($left_value);
    $left_value = $first_value;
    $name_text = 'left_' . 'value';
    show_value($$name_text--);
    show_value($left_value);
    echo "\n";
}
for ($left_number = 0; $left_number < 29; ++$left_number) {
    $left_value = pick_value($left_number);
    echo 'steps of ', $left_number, "\n";
    step_up($left_value);
    step_down($left_value);
    step_after_up($left_value);
    step_after_down($left_value);
    for ($right_number = 0; $right_number < 29; ++$right_number) {
        $right_value = pick_value($right_number);
        echo $left_number, ' and ', $right_number, "\n";
        assign_join($left_value, $right_value);
        assign_fill($left_value, $right_value);
        $are_numbers = $left_number < 23 && $right_number < 23;
        if ($are_numbers) {
            assign_add($left_value, $right_value);
            assign_subtract($left_value, $right_value);
            assign_multiply($left_value, $right_value);
            assign_power($left_value, $right_value);
            $whole_value = @($right_value | 0);
            if ($right_value != 0) { assign_divide($left_value, $right_value); }
            if ($whole_value != 0) { assign_modulo($left_value, $right_value); }
            if ($whole_value >= 0) {
                assign_left($left_value, $right_value);
                assign_right($left_value, $right_value);
            }
        }
        if ($are_numbers || $left_number >= 23 && $right_number >= 23) {
            assign_and($left_value, $right_value);
            assign_or($left_value, $right_value);
            assign_xor($left_value, $right_value);
        }
    }
}
