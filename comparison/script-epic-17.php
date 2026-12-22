<?php
// Everything epic 17 built, in a loop of 1,000,000 turns: numbers in
// every written form and their operators, every way to give a value,
// comparing and choosing, strings in every written form, casts and
// isset, and the other statements. Every value comes from rand(), so no
// turn can use what another worked out. Totals that must be the same are
// counted in two ways and printed in pairs.
declare(strict_types=1);
const PRINT_STEP = 2;
$number_total = 0;
$number_check = 0;
$given_total = 0;
$given_check = 0;
$choice_total = 0;
$choice_check = 0;
$text_count = 0;
$text_check = 0;
$cast_total = 0;
$cast_check = 0;
$branch_total = 0;
$branch_check = 0;
$loop_total = 0;
$loop_check = 0;
$colon_total = 0;
$colon_check = 0;
$print_total = 0;
$print_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // Numbers in every written form, and the operators on numbers. Each
    // result is worked out again with +, - and *.
    $left_bits = rand(0, 0xFFFF);
    $right_bits = rand(0b1, 1_000);
    $shift_count = rand(0, 0o17);
    $power_base = rand(-9, +9);
    $number_total = $number_total + ($left_bits << $shift_count) + ($left_bits & $right_bits) + ($left_bits | $right_bits);
    $number_check = $number_check + $left_bits * 2 ** $shift_count + $left_bits + $right_bits;
    $number_total = $number_total + ($left_bits & 0xFF) + ($left_bits >> 8) * 0x100 + ~$right_bits;
    $number_check = $number_check + $left_bits - $right_bits - 1;
    $number_total = $number_total + ($left_bits ^ $right_bits) + $power_base ** 3;
    $number_check = $number_check + $left_bits + $right_bits - 2 * ($left_bits & $right_bits) + $power_base * $power_base * $power_base;

    // Giving a value in every way.
    $step_number = rand(1, 100);
    $given_first = $given_second = rand(1, 1000);
    $given_first += $step_number;
    $given_first -= 3;
    $given_second *= 2;
    $given_second %= 700;
    $given_total += $given_first + $given_second;
    $given_check += $step_number - 3 + $given_second + ($given_first - $step_number + 3);
    $given_total += ++$step_number;
    $given_total += --$given_second;
    $given_check += $step_number + $given_second;
    $given_bits = $step_number;
    $given_bits <<= 2;
    $given_bits |= 1;
    $given_total += $given_bits;
    $given_check += $step_number * 4 + 1;
    $given_text = 'g';
    $given_text .= $step_number;
    $given_text .= '-';
    if ($given_text === 'g' . $step_number . '-') { $given_total++; }
    $given_check++;
    $given_empty = null;
    $given_empty ??= $step_number;
    $given_total += $given_empty;
    $given_check += $step_number;

    // Comparing and choosing.
    $first_choice = rand(0, 9);
    $second_choice = rand(0, 9);
    $choice_total += $first_choice > $second_choice ? $first_choice : $second_choice;
    $choice_total += $first_choice > $second_choice ? $second_choice : $first_choice;
    $choice_check += $first_choice + $second_choice;
    $choice_total += ($first_choice <=> $second_choice) + ($second_choice <=> $first_choice) + 1;
    $choice_check++;
    $choice_total += $first_choice ?: 10;
    $choice_check += $first_choice + 10 * ($first_choice == 0);
    $maybe_value = $second_choice > 4 ? $second_choice : null;
    $choice_total += $maybe_value ?? 3;
    $choice_check += $second_choice > 4 ? $second_choice : 3;
    if (($first_choice <> $second_choice xor $first_choice == $second_choice) and $first_choice < 10) { $choice_total++; }
    $choice_check++;

    // Strings in every written form, and one character of a string.
    $loop_value = rand(10, 999);
    $label_text = "n{$loop_value}";
    if ($label_text[0] === 'n' && $label_text[1] > 0) { $text_count++; }
    if ($label_text === 'n' . $loop_value) { $text_count++; }
    $wide_text = "$label_text:\x41\t$loop_value";
    if ($wide_text === $label_text . ":A\t" . $loop_value) { $text_count++; }
    $long_text = <<<TEXT
        Label $label_text
        and {$loop_value}
        TEXT;
    if ($long_text !== $wide_text && $long_text[-1] == $loop_value % 10) { $text_count++; }
    $label_text[0] = 'm';
    if ($label_text === "m$loop_value") { $text_count++; }
    $text_check += 5;

    // Casts, isset, empty and unset.
    $eighths = rand(0, 8000) / 8;
    $whole_part = (int) $eighths;
    $cast_total += $whole_part + ($eighths - $whole_part >= 0 && $eighths - $whole_part < 1);
    $cast_check += (int) (string) $whole_part + 1;
    $cast_total += (int) ($whole_part . ' pieces') + (float) $whole_part + (bool) $whole_part;
    $cast_check += $whole_part * 2 + ($whole_part != 0);
    $cast_number = rand(0, 3);
    unset($some_value);
    if ($cast_number > 1) { $some_value = $cast_number - 2; }
    if (isset($some_value)) { $cast_total++; }
    if (!empty($some_value)) { $cast_total++; }
    $cast_check += ($cast_number > 1) + ($cast_number > 2);

    // switch, with a case that falls through, and match.
    $case_number = rand(0, 6);
    switch ($case_number) {
        case 0:
            $branch_total += 1;
            break;
        case 1:
        case 2:
            $branch_total += 2;
            // It goes on into the next case.
        case 3:
            $branch_total += 3;
            break;
        default:
            $branch_total += 4;
    }
    $branch_check += $case_number == 0 ? 1 : ($case_number < 3 ? 5 : ($case_number == 3 ? 3 : 4));
    $branch_total += match ($case_number) {
        0, 1 => 10,
        2 => 20,
        3 => $case_number * 10,
        default => 40,
    };
    $branch_check += $case_number < 2 ? 10 : ($case_number > 3 ? 40 : $case_number * 10);
    $branch_total += match (true) {
        $case_number < 2 => 1,
        $case_number < 5 => 2,
        default => 3,
    };
    $branch_check += 1 + ($case_number >= 2) + ($case_number >= 5);

    // do ... while, continue, break 2, continue 2 and goto.
    $do_count = rand(1, 5);
    $do_index = 0;
    do {
        $do_index++;
        if ($do_index == 2) { continue; }
        $loop_total += $do_index;
    } while ($do_index < $do_count);
    $loop_check += $do_count * ($do_count + 1) / 2 - 2 * ($do_count > 1);
    $stop_number = rand(1, 3);
    for ($outer_index = 0; $outer_index < 4; $outer_index++) {
        for ($inner_index = 0; $inner_index < 3; $inner_index++) {
            if ($inner_index == 1) { continue 2; }
            if ($outer_index == $stop_number) { break 2; }
            $loop_total++;
        }
    }
    $loop_check += $stop_number;
    $goto_count = $stop_number;
    count_again:
    $loop_total++;
    $goto_count--;
    if ($goto_count > 0) { goto count_again; }
    $loop_check += $stop_number;

    // if, while, for and switch with a colon.
    $colon_number = rand(0, 4);
    if ($colon_number == 0):
        $colon_total += 1;
    elseif ($colon_number < 3):
        $colon_total += 2;
    else:
        $colon_total += 3;
    endif;
    $colon_check += 1 + ($colon_number > 0) + ($colon_number > 2);
    for ($colon_index = 0; $colon_index < $colon_number; $colon_index++):
        $colon_total++;
    endfor;
    while ($colon_index > 0):
        $colon_total++;
        $colon_index--;
    endwhile;
    $colon_check += $colon_number * 2;
    switch ($colon_number):
        case 4:
            $colon_total++;
            break;
        default:
            $colon_total += 2;
    endswitch;
    $colon_check += 2 - ($colon_number == 4);

    // print, <?=, a constant of the file, and __FUNCTION__.
    $print_number = rand(0, 1000);
    $print_total += print $print_number;
    $print_total += PRINT_STEP * name_printer($print_number);
    $print_check += 1 + 2 * $print_number;
    ?> is <?= $print_number + PRINT_STEP ?> less two
<?php
}

function name_printer($print_number) {
    return __FUNCTION__ === 'name_printer' ? $print_number : -1;
}
?>

totals
<?php
echo $number_total, ' ', $number_check, "\n";
echo $given_total, ' ', $given_check, "\n";
echo $choice_total, ' ', $choice_check, "\n";
echo $text_count, ' ', $text_check, "\n";
echo $cast_total, ' ', $cast_check, "\n";
echo $branch_total, ' ', $branch_check, "\n";
echo $loop_total, ' ', $loop_check, "\n";
echo $colon_total, ' ', $colon_check, "\n";
echo $print_total, ' ', $print_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
exit;
