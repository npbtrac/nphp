<?php
// Turns that leave interpreter mode's loop of numbers for an `echo` and
// come back to it at a random number or a text with many number steps
// after it: with values of every type on the way, and jumps in and out.

function mix_turns($turn_limit, $odd_value)
{
    $number_total = 0;
    $check_total = 0;
    $changing_value = 1;
    for ($turn_index = 0; $turn_index < $turn_limit; $turn_index++) {
        echo $turn_index, ': ';
        $random_number = rand(5, 5) + $turn_index;
        $number_total += ($random_number << 2) + ($random_number & 7) + ($random_number >> 3) * 8;
        $check_total += $random_number * 5;
        $random_text = "f{$random_number}";
        $random_text .= '!';
        $number_total += (int) ($random_text[0] === 'f') + (int) ($random_text === 'f7!');
        $random_kind = $random_number % 4;
        $random_part = $random_kind > 1 ? $random_kind : null;
        $number_total += ($random_part ?? $random_kind) + isset($random_part) + ($random_kind <=> 1);
        $check_total += $random_kind + ($random_kind > 1) * 2 - ($random_kind < 1);
        $is_same = $changing_value === 'text';
        $is_equal = $changing_value == '1';
        $is_below = $changing_value < 'b';
        $check_total += $is_same * 100 + $is_equal * 10 + $is_below;
        $kept_value = $changing_value ?? $random_number;
        $check_total += $kept_value === $changing_value ? 1 : 1000;
        if ($turn_index == 3) {
            $changing_value = $odd_value;
        } elseif ($turn_index == 5) {
            $changing_value = null;
        } elseif ($turn_index == 7) {
            $changing_value = 2.5;
        }
        switch ($random_kind) {
            case 0:
                $number_total += 5;
                break;
            case 1:
                continue 2;
            default:
                $number_total += 7;
        }
        for ($inner_index = 0; $inner_index < $random_kind; $inner_index++) {
            $number_total += $inner_index * 3 - $random_kind;
            $check_total -= $inner_index;
        }
        echo $number_total, ' ', $check_total, "\n";
    }
    return $number_total + $check_total;
}

echo mix_turns(12, 'text'), "\n";
echo mix_turns(12, 'apple'), "\n";
echo mix_turns(12, true), "\n";
echo mix_turns(12, null), "\n";
echo mix_turns(12, '1e0'), "\n";

// The steps after the random number warn, overflow and divide by 0.
$large_total = PHP_INT_MAX - 40;
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    echo 'turn ';
    $random_number = rand(3, 3);
    $large_total += $random_number * 3 + $turn_index;
    $second_total = $random_number * 2 + $turn_index;
    $third_total = $second_total * 2 - $random_number;
    $fourth_total = $third_total % 5 + $second_total * 3;
    $sum_total = $second_total + $third_total + $fourth_total;
    $sum_total = $sum_total * 2 + $second_total - $third_total;
    if ($turn_index == 4) {
        $sum_total += $missing_value;
    }
    $sum_total += $second_total & 6 | $third_total;
    $sum_total += $fourth_total ^ $second_total;
    $sum_total += $sum_total > 100 ? $second_total : $third_total;
    $sum_total = $sum_total * 3 - $fourth_total + $second_total * $third_total;
    $sum_total = $sum_total - $third_total * 2 + $random_number;
    echo $large_total, ' ', $sum_total, ' ', $random_number / 2, "\n";
}
// A loop in it that a jump leaves, and one with a `while`.
for ($outer_index = 0; $outer_index < 5; $outer_index++) {
    echo "outer ";
    $random_number = rand(2, 2);
    $loop_total = 0;
    while (true) {
        $loop_total += $random_number * 2 + $outer_index;
        if ($loop_total > 30) {
            break;
        }
        for ($inner_index = 0; $inner_index < 4; $inner_index++) {
            $loop_total += $inner_index % 3 + $random_number;
            if ($inner_index == $outer_index) {
                continue 2;
            }
            $loop_total++;
        }
    }
    $loop_total = $loop_total * 2 + 1 - $random_number;
    echo $loop_total, "\n";
}
// `<=>` of a number and a boolean asks whether both count as true.
$true_value = true;
$false_value = false;
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    echo 8 <=> $true_value, $true_value <=> 8, 0 <=> $false_value, -3 <=> $false_value, $true_value <=> $false_value, ' ';
    echo $turn_index <=> $true_value, $true_value <=> $turn_index, 0 <=> $true_value, $false_value <=> 0, "\n";
}
// The last turn stops with an error.
for ($turn_index = 5; $turn_index > -5; $turn_index = $turn_index - 1) {
    echo 'last ';
    for ($inner_index = 0; $inner_index < 2; $inner_index++) {
        echo $inner_index, ' ';
        $random_number = rand(4, 4);
        $first_total = $random_number + $turn_index * 2;
        $second_total = $first_total * 3 - $random_number;
        $third_total = $second_total + $first_total * 2;
        $fourth_total = $third_total - $second_total + $first_total;
        $fifth_total = $fourth_total * 2 + $third_total % 7;
        $sixth_total = $fifth_total + $fourth_total - $third_total;
        $seventh_total = $sixth_total * 2 + $fifth_total * 3 + 100 % $turn_index;
        $seventh_total += $first_total + $second_total + $third_total + $fourth_total;
        $seventh_total += $fifth_total * 2 - $sixth_total + ($first_total > 3) + ($second_total == 7);
        echo $seventh_total, "\n";
    }
}
