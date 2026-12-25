<?php
// What compiler mode knows of a variable's kinds and sizes before the
// program runs, and what it then leaves out: each function here has a
// value that would be wrong if it left out too much. Interpreter mode's
// steps for the same code are checked by it too.

function show_value($shown_value)
{
    // Then the digits `echo` leaves out, and whether it is a float: one
    // without a fraction is shown as a whole number.
    echo $shown_value, ' ', $shown_value - (float) ('' . $shown_value),
        $shown_value === $shown_value + 0.0 ? ' float' : ' other', "\n";
}

function keep_ranges($turn_limit)
{
    $sum_number = 0;
    for ($turn_index = 0; $turn_index < $turn_limit; $turn_index++) {
        $small_number = $turn_index % 100;
        $sum_number += intdiv($small_number * 7, 3) + $small_number % 9;
        $sum_number -= intdiv(-$small_number, 7) + -$small_number % 5;
    }
    return $sum_number;
}

function grow_past($start_number, $turn_limit)
{
    $large_number = $start_number;
    for ($turn_index = 0; $turn_index < $turn_limit; $turn_index++) {
        $large_number = $large_number * 3 + $turn_index;
    }
    return $large_number;
}

function divide_edges($left_number, $right_number)
{
    show_value(intdiv($left_number, $right_number));
    show_value($left_number % $right_number);
    show_value($left_number / $right_number);
}

function divide_truths($first_truth, $second_number)
{
    for ($turn_index = 0; $turn_index < 3; $turn_index++) {
        $truth_value = $first_truth && $turn_index != 1;
        show_value($truth_value / $second_number);
        show_value($truth_value % $second_number);
    }
}

function read_unset($sets_value)
{
    if ($sets_value) {
        $late_number = 5;
    }
    $sum_number = $late_number + 1;
    $sum_number += $late_number / 2;
    show_value($sum_number);
    show_value(-$late_number);
    show_value(is_nan($sum_number));
}

function pass_null($gives_null)
{
    $maybe_number = $gives_null ? null : 2.5;
    show_value(round($maybe_number));
    show_value(abs($maybe_number));
    show_value(fmod(7, $maybe_number + 2));
}

function assign_itself()
{
    $first_number = 5;
    $first_number = $first_number--;
    $second_number = 5;
    $second_number = $second_number++ + ++$second_number;
    $third_number = 1.5;
    $third_number = $third_number--;
    show_value($first_number);
    show_value($second_number);
    show_value($third_number);
}

function join_bits($left_text, $right_text)
{
    $joined_text = $left_text | $right_text;
    $shared_text = $left_text & $right_text;
    $other_text = $left_text ^ $right_text;
    echo $joined_text, "\n";
    echo $shared_text, "\n";
    echo $other_text, "\n";
    echo "12" | 3, "\n";
    echo "12" & "6", "\n";
}

function hand_floats($turn_limit)
{
    $float_total = 0;
    $nan_count = 0;
    for ($turn_index = 1; $turn_index <= $turn_limit; $turn_index++) {
        $float_total += round(log(exp($turn_index / 10)) * 10);
        $float_total += sqrt(floor($turn_index / 3)) - ceil($turn_index / 7 - 9);
        $float_total += round($turn_index / 4, 1) * -1;
        $held_float = pow($turn_index / 7, 1.5);
        $float_total += $held_float + hypot($held_float, $turn_index);
        if (is_nan(fdiv($turn_index - 5, 0) * 0) || !is_finite(fdiv($turn_index, $turn_index - 9))) {
            $nan_count++;
        }
        if (is_nan(sqrt(3 - $turn_index)) && $turn_index % 2) {
            continue;
        }
        if ($float_total > 4000) {
            break;
        }
    }
    show_value($float_total);
    show_value($nan_count);
    show_value($turn_index);
    show_value($held_float);
}

function change_kinds($turn_limit)
{
    $changing_value = 1;
    for ($turn_index = 0; $turn_index < $turn_limit; $turn_index++) {
        show_value($changing_value);
        if ($turn_index == 1) {
            $changing_value = $changing_value / 4;
        } elseif ($turn_index == 3) {
            $changing_value = "12";
        } elseif ($turn_index == 5) {
            $changing_value = $changing_value > 3;
        } else {
            $changing_value = $changing_value * 2;
        }
    }
}

function sign_zeros($zero_number)
{
    show_value(-$zero_number / 6);
    show_value($zero_number / -6);
    show_value(round(-0.4));
    show_value(ceil(-0.5));
    show_value(-0.0 + 0);
    show_value(floor(-0.0));
    show_value(round(-2.5));
    show_value(round(2.5));
    show_value(round(0.49999999999999994));
    show_value(fmod(-6, 3));
    show_value(0 * -1.5);
}

function compare_edge($first_edge)
{
    show_value(exp($first_edge));
    show_value(log($first_edge));
    show_value(log10($first_edge));
    show_value(sqrt($first_edge));
    show_value(round($first_edge));
    show_value(floor($first_edge));
    show_value(ceil($first_edge));
    for ($edge_index = 0; $edge_index < 17; $edge_index++) {
        $second_edge = pick_edge($edge_index);
        show_value(fpow($first_edge, $second_edge));
        show_value(hypot($first_edge, $second_edge));
        show_value(fdiv($first_edge, $second_edge));
        show_value(fmod($first_edge, $second_edge));
    }
}

function pick_edge($edge_index)
{
    return match ($edge_index) {
        0 => 0.0, 1 => -0.0, 2 => 1.0, 3 => -1.0, 4 => 0.5, 5 => 1e-320, 6 => 1e300, 7 => 1e-200, 8 => 709.79,
        9 => INF, 10 => -INF, 11 => NAN, 12 => 7, 13 => -3, 14 => 0, 15 => 512.0, 16 => 4503599627370496.0,
        17 => 0.9375, 18 => 0.93749999, 19 => 1.0647, 20 => 1.0648, 21 => 2.3e-308, 22 => 1e-20, 23 => 709.78,
        24 => -745.2, 25 => -708.4, 26 => 4503599627370495.5, 27 => 0.49999999999999994, 28 => 1023.5,
    };
}

show_value(keep_ranges(1000));
show_value(grow_past(7, 38));
show_value(grow_past(7, 39));
show_value(grow_past(7, 41));
show_value(grow_past(-7, 60));
show_value(grow_past(1.5, 4));
divide_edges(7, 2);
divide_edges(-7, 2);
divide_edges(7, -2);
divide_edges(2147483647, 2);
divide_edges(2147483648, 2);
divide_edges(-2147483648, -1);
divide_edges(4294967295, 65536);
divide_edges(4294967296, 4294967295);
divide_edges(PHP_INT_MAX, 3);
divide_edges(PHP_INT_MIN, 3);
divide_edges(PHP_INT_MIN, 1);
divide_edges(PHP_INT_MIN + 1, -1);
divide_edges(6, 4294967296);
divide_edges(-1, 4294967297);
divide_truths(true, -6);
divide_truths(false, 4);
read_unset(true);
read_unset(false);
pass_null(false);
pass_null(true);
assign_itself();
join_bits('abc', 'BC');
hand_floats(8);
hand_floats(200);
change_kinds(9);
sign_zeros(0);
sign_zeros(0.0);
// The same at the top of a script, in loops of their own.
$loop_total = 0;
for ($loop_index = 0; $loop_index < 200; $loop_index++) {
    $loop_total += round(log10(pow(10, $loop_index / 10)) * 10);
    $loop_total += fmod($loop_index * 7.5, 7.5) + hypot($loop_index * 3, $loop_index * 4);
    $loop_total += floor(-$loop_index / 3) + ceil($loop_index / 3) + sqrt($loop_index) + exp(-$loop_index);
    $loop_total += round($loop_index) + log($loop_index + 1) + log(1 + $loop_index / 100000) + pow($loop_index, 2);
    if (!is_nan(fdiv($loop_index, 0)) && is_infinite(fdiv(-$loop_index, 0))) {
        $loop_total++;
    }
}
show_value($loop_total);
show_value($loop_index);
// Where each float function's usual numbers end.
for ($edge_index = 0; $edge_index < 29; $edge_index++) {
    compare_edge(pick_edge($edge_index));
}
