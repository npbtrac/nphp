<?php
// Calls whose values are worked out between the call's start and its
// end, calls with more values than parameters, written values passed
// to parameters, and return of written values: each made in one step in
// interpreter mode (improvement 14.1). A value read when the call is
// made must still be the one that was passed.
function keep_first($first_number, $second_number) {
    return $first_number;
}
function show_text($shown_text) {
    echo $shown_text, "\n";
    return 1;
}
function sum_down($depth_number) {
    if ($depth_number <= 0) {
        return 0;
    }
    return $depth_number + sum_down($depth_number - 1);
}
function is_even_number($depth_number) {
    if ($depth_number == 0) {
        return true;
    }
    return is_odd_number($depth_number - 1);
}
function is_odd_number($depth_number) {
    if ($depth_number == 0) {
        return false;
    }
    return is_even_number($depth_number - 1);
}
function join_four($first_part, $second_part, $third_part, $fourth_part) {
    return $first_part . '|' . $second_part . '|' . $third_part . '|' . $fourth_part;
}
function give_label($label_number) {
    if ($label_number > 2) {
        return 'many';
    }
    if ($label_number == 2) {
        return 2.5;
    }
    if ($label_number == 1) {
        return null;
    }
    return;
}
function find_first($search_number) {
    for ($loop_index = 0; $loop_index < 10; $loop_index++) {
        $while_index = 0;
        while ($while_index < 2) {
            if ($loop_index * 2 + $while_index == $search_number) {
                return $loop_index;
            }
            $while_index++;
        }
    }
    return -1;
}

// Extra values: worked out, in order, and dropped.
echo keep_first(1, 2, 3), "\n";
echo keep_first(show_text('a'), show_text('b'), show_text('c')), "\n";
echo keep_first(7, 8, $missing_value), "\n";
echo keep_first(show_text('d'), 2, $missing_value . show_text('e')), "\n";
echo keep_first(rand(4, 4), 2, 3, 4, 5, 6, 7, 8, 9, 10), "\n";
// A variable changed after it was passed keeps the value passed.
$kept_number = 5;
echo keep_first($kept_number, $kept_number = 7), ' ', $kept_number, "\n";
echo keep_first($kept_number, $kept_number++, 3), ' ', $kept_number, "\n";
echo keep_first($kept_number, rand(1, 1) + $kept_number), ' ', $kept_number, "\n";
echo keep_first($kept_number, keep_first($kept_number = 1, 0)), ' ', $kept_number, "\n";
// A variable with no value passed to a parameter.
echo keep_first($missing_value, 1), "|\n";
// Written values as parameters, of every type.
echo join_four(1, 'x', 2.5, null), "\n";
echo join_four(true, false, -3, '0'), "\n";
echo join_four($kept_number, $kept_number + 1, 9223372036854775807, 1e100), "\n";
// Functions that call themselves and each other, at many depths.
for ($depth_number = 0; $depth_number < 40; $depth_number = $depth_number + 7) {
    echo $depth_number, ': ', sum_down($depth_number), ' ';
    if (is_even_number($depth_number)) {
        echo "even\n";
    } else {
        echo "odd\n";
    }
}
echo sum_down(5000), "\n";
// return of written values of every type, from inside loops.
for ($label_number = 0; $label_number < 4; $label_number++) {
    $label_value = give_label($label_number);
    if ($label_value === null) {
        echo "null\n";
    } else {
        echo $label_value, "\n";
    }
}
for ($search_number = -1; $search_number < 22; $search_number = $search_number + 5) {
    echo find_first($search_number), ' ';
}
echo "\n";
