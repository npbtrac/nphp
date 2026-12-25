<?php
// What epic 34 has built, in a loop of 1,000,000 turns: the 11 functions
// of ctype, each on a string of its own made of two random pieces (digits,
// letters, both, spaces, punctuation, control characters, or nothing).
// Every value comes from rand(), so no turn can use what another worked
// out. Totals that must be the same are counted in two ways and printed in
// pairs.
$piece_items = ['', '42', '7', 'hello', 'World', 'a1', 'F0', ' ', "\t\n", '-', '?!', "\x01", 'ABC', 'xyz'];
// Whether a piece has a byte that isn't of the kind.
$alnum_wrong = [0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 0, 0];
$alpha_wrong = [0, 1, 1, 0, 0, 1, 1, 1, 1, 1, 1, 1, 0, 0];
$cntrl_wrong = [0, 1, 1, 1, 1, 1, 1, 1, 0, 1, 1, 0, 1, 1];
$digit_wrong = [0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1];
$lower_wrong = [0, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0];
$graph_wrong = [0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 0, 1, 0, 0];
$print_wrong = [0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0];
$punct_wrong = [0, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 1, 1, 1];
$space_wrong = [0, 1, 1, 1, 1, 1, 1, 0, 0, 1, 1, 1, 1, 1];
$upper_wrong = [0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 1];
$xdigit_wrong = [0, 0, 0, 1, 1, 0, 0, 1, 1, 1, 1, 1, 0, 1];
$alnum_count = 0;
$alnum_check = 0;
$alpha_count = 0;
$alpha_check = 0;
$cntrl_count = 0;
$cntrl_check = 0;
$digit_count = 0;
$digit_check = 0;
$lower_count = 0;
$lower_check = 0;
$graph_count = 0;
$graph_check = 0;
$print_count = 0;
$print_check = 0;
$punct_count = 0;
$punct_check = 0;
$space_count = 0;
$space_check = 0;
$upper_count = 0;
$upper_check = 0;
$xdigit_count = 0;
$xdigit_check = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    // Letters and digits.
    $first_index = rand(0, 13);
    $second_index = rand(0, 13);
    if (ctype_alnum($piece_items[$first_index] . $piece_items[$second_index])) { $alnum_count++; }
    if ($first_index + $second_index > 0 && $alnum_wrong[$first_index] + $alnum_wrong[$second_index] === 0) { $alnum_check++; }

    // Letters.
    $first_index = rand(0, 13);
    $second_index = rand(0, 13);
    if (ctype_alpha($piece_items[$first_index] . $piece_items[$second_index])) { $alpha_count++; }
    if ($first_index + $second_index > 0 && $alpha_wrong[$first_index] + $alpha_wrong[$second_index] === 0) { $alpha_check++; }

    // Control characters.
    $first_index = rand(0, 13);
    $second_index = rand(0, 13);
    if (ctype_cntrl($piece_items[$first_index] . $piece_items[$second_index])) { $cntrl_count++; }
    if ($first_index + $second_index > 0 && $cntrl_wrong[$first_index] + $cntrl_wrong[$second_index] === 0) { $cntrl_check++; }

    // Digits.
    $first_index = rand(0, 13);
    $second_index = rand(0, 13);
    if (ctype_digit($piece_items[$first_index] . $piece_items[$second_index])) { $digit_count++; }
    if ($first_index + $second_index > 0 && $digit_wrong[$first_index] + $digit_wrong[$second_index] === 0) { $digit_check++; }

    // Lowercase letters.
    $first_index = rand(0, 13);
    $second_index = rand(0, 13);
    if (ctype_lower($piece_items[$first_index] . $piece_items[$second_index])) { $lower_count++; }
    if ($first_index + $second_index > 0 && $lower_wrong[$first_index] + $lower_wrong[$second_index] === 0) { $lower_check++; }

    // Visible characters.
    $first_index = rand(0, 13);
    $second_index = rand(0, 13);
    if (ctype_graph($piece_items[$first_index] . $piece_items[$second_index])) { $graph_count++; }
    if ($first_index + $second_index > 0 && $graph_wrong[$first_index] + $graph_wrong[$second_index] === 0) { $graph_check++; }

    // Characters to print.
    $first_index = rand(0, 13);
    $second_index = rand(0, 13);
    if (ctype_print($piece_items[$first_index] . $piece_items[$second_index])) { $print_count++; }
    if ($first_index + $second_index > 0 && $print_wrong[$first_index] + $print_wrong[$second_index] === 0) { $print_check++; }

    // Punctuation.
    $first_index = rand(0, 13);
    $second_index = rand(0, 13);
    if (ctype_punct($piece_items[$first_index] . $piece_items[$second_index])) { $punct_count++; }
    if ($first_index + $second_index > 0 && $punct_wrong[$first_index] + $punct_wrong[$second_index] === 0) { $punct_check++; }

    // White space.
    $first_index = rand(0, 13);
    $second_index = rand(0, 13);
    if (ctype_space($piece_items[$first_index] . $piece_items[$second_index])) { $space_count++; }
    if ($first_index + $second_index > 0 && $space_wrong[$first_index] + $space_wrong[$second_index] === 0) { $space_check++; }

    // Uppercase letters.
    $first_index = rand(0, 13);
    $second_index = rand(0, 13);
    if (ctype_upper($piece_items[$first_index] . $piece_items[$second_index])) { $upper_count++; }
    if ($first_index + $second_index > 0 && $upper_wrong[$first_index] + $upper_wrong[$second_index] === 0) { $upper_check++; }

    // Hexadecimal digits.
    $first_index = rand(0, 13);
    $second_index = rand(0, 13);
    if (ctype_xdigit($piece_items[$first_index] . $piece_items[$second_index])) { $xdigit_count++; }
    if ($first_index + $second_index > 0 && $xdigit_wrong[$first_index] + $xdigit_wrong[$second_index] === 0) { $xdigit_check++; }
}
echo "\ntotals\n";
echo $alnum_count, ' ', $alnum_check, "\n";
echo $alpha_count, ' ', $alpha_check, "\n";
echo $cntrl_count, ' ', $cntrl_check, "\n";
echo $digit_count, ' ', $digit_check, "\n";
echo $lower_count, ' ', $lower_check, "\n";
echo $graph_count, ' ', $graph_check, "\n";
echo $print_count, ' ', $print_check, "\n";
echo $punct_count, ' ', $punct_check, "\n";
echo $space_count, ' ', $space_check, "\n";
echo $upper_count, ' ', $upper_check, "\n";
echo $xdigit_count, ' ', $xdigit_check, "\n";
echo $turn_index, " 1000000\n";
