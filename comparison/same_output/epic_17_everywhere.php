<?php
// Everything epic 17 built, in one piece of code, in the four places code
// runs: at the top of a file, in a function, in an included file (at the
// top and in a function) and in `eval`; and then `exit` with a text.
declare(strict_types=1);
const EPIC_NUMBER = 17;
echo EPIC_NUMBER, "\n";

// Numbers in every written form, and their operators (story 2).
echo 0x1A, ' ', 0b101, ' ', 017, ' ', 0o17, ' ', 1_000_000, ' ', 1e3, ' ', .5e-3, "\n";
echo 2 ** 3 ** 2, ' ', -2 ** 2, ' ', ~5, ' ', +7, ' ', 6 & 3, ' ', 6 | 3, ' ', 6 ^ 3, ' ', 1 << 5, ' ', -64 >> 3, "\n";
echo PHP_INT_MAX + 1, ' ', PHP_INT_MIN, ' ', INF, ' ', NAN, ' ', -0.0, ' ', PHP_FLOAT_DIG, ' ', 9 ** 0.5, PHP_EOL;

// Giving a value in every way (story 3).
$first_number = $second_number = 12;
$first_number += 5; $first_number -= 2; $first_number *= 4; $first_number /= 3; $first_number %= 7;
$first_number **= 2; $first_number <<= 3; $first_number |= 5; $first_number &= 60; $first_number ^= 9; $first_number >>= 1;
$given_text = 'text'; $given_text .= $first_number; $missing_value ??= 'given';
$letter_text = 'Az'; $letter_text++; $null_value = null; ++$null_value; $half_number = 1.5; --$half_number;
$variable_name = 'second_number'; $$variable_name += 1; ++$$variable_name;
echo $first_number, ' ', $second_number, ' ', $given_text, ' ', $missing_value, ' ', $letter_text, ' ', $null_value, ' ', $half_number, "\n";
if (($found_number = $second_number * 2) !== 0) { echo 'found ', $found_number, "\n"; }

// Comparing and choosing (story 4).
echo 1 <=> 2, ' ', 'b' <=> 'a', ' ', (1 <> 2) ? 'differs' : 'same', ' ', 0 ?: 'other', ' ', $unknown_value ?? 'none', "\n";
$is_chosen = true and false; $is_other = (true xor true) or false;
echo $is_chosen ? 'yes' : 'no', ' ', $is_other ? 'yes' : 'no', ' ', 'abc' == 0 ? 'yes' : 'no', ' ', '1e3' == '1000' ? 'yes' : 'no', ' ', null == false ? 'yes' : 'no', "\n";

// Strings in every written form (story 5).
$part_text = 'part';
echo "a $part_text, {$part_text}s \x41\u{1F600}\101\e[0m\v\f\0|", $part_text[0], $part_text[-1], "\n";
$part_text[1] = 'o'; $part_text[6] = '!';
echo <<<TEXT
      Kept $part_text
    and "{$part_text}" \$part_text
    TEXT, "\n", <<<'TEXT'
    Raw $part_text \n
    TEXT, "\n";

// Casts, and asking about a variable (story 6).
echo (int) '12abc', ' ', (integer) 3.99, ' ', (float) '1e3', ' ', (double) '.5x', ' ', (string) 0.1, ' ', (binary) 'b', ' ', (int) (bool) 'a', ' ', (int) (boolean) '0', "\n";
$kept_value = 0; $dropped_value = 1; unset($dropped_value, $never_given);
echo isset($kept_value, $dropped_value) ? 'set' : 'not set', ' ', empty($kept_value) ? 'empty' : 'full', ' ', isset($kept_value) ? 'set' : 'not set', ' ', $dropped_value ?? 'dropped', "\n";
(void) ($kept_value + 1);

// The other statements (story 7).
$turn_index = 0;
do {
    switch ($turn_index) {
        case 0: echo 'zero '; continue 2;
        case 1: echo 'one ';
        case 2: echo 'two '; break;
        default: echo 'more ';
    }
    echo match (true) { $turn_index < 2 => 'low ', $turn_index === 2, $turn_index === 3 => 'middle ', default => 'high ' };
} while (++$turn_index < 5);
for ($outer_index = 0; $outer_index < 3; $outer_index++):
    for ($inner_index = 0; $inner_index < 3; $inner_index++):
        if ($inner_index == 1): continue 2; elseif ($outer_index == 2): break 2; else: print $outer_index . $inner_index . ' '; endif;
    endfor;
endfor;
while ($turn_index > 0): $turn_index--; switch ($turn_index): case 2: echo 'colon'; endswitch; endwhile;
goto end_label;
echo 'jumped over';
end_label:
echo ' [', __FUNCTION__, "]\n";

function run_in_function()
{
    // Numbers in every written form, and their operators (story 2).
    echo 0x1A, ' ', 0b101, ' ', 017, ' ', 0o17, ' ', 1_000_000, ' ', 1e3, ' ', .5e-3, "\n";
    echo 2 ** 3 ** 2, ' ', -2 ** 2, ' ', ~5, ' ', +7, ' ', 6 & 3, ' ', 6 | 3, ' ', 6 ^ 3, ' ', 1 << 5, ' ', -64 >> 3, "\n";
    echo PHP_INT_MAX + 1, ' ', PHP_INT_MIN, ' ', INF, ' ', NAN, ' ', -0.0, ' ', PHP_FLOAT_DIG, ' ', 9 ** 0.5, PHP_EOL;

    // Giving a value in every way (story 3).
    $first_number = $second_number = 12;
    $first_number += 5; $first_number -= 2; $first_number *= 4; $first_number /= 3; $first_number %= 7;
    $first_number **= 2; $first_number <<= 3; $first_number |= 5; $first_number &= 60; $first_number ^= 9; $first_number >>= 1;
    $given_text = 'text'; $given_text .= $first_number; $missing_value ??= 'given';
    $letter_text = 'Az'; $letter_text++; $null_value = null; ++$null_value; $half_number = 1.5; --$half_number;
    $variable_name = 'second_number'; $$variable_name += 1; ++$$variable_name;
    echo $first_number, ' ', $second_number, ' ', $given_text, ' ', $missing_value, ' ', $letter_text, ' ', $null_value, ' ', $half_number, "\n";
    if (($found_number = $second_number * 2) !== 0) { echo 'found ', $found_number, "\n"; }

    // Comparing and choosing (story 4).
    echo 1 <=> 2, ' ', 'b' <=> 'a', ' ', (1 <> 2) ? 'differs' : 'same', ' ', 0 ?: 'other', ' ', $unknown_value ?? 'none', "\n";
    $is_chosen = true and false; $is_other = (true xor true) or false;
    echo $is_chosen ? 'yes' : 'no', ' ', $is_other ? 'yes' : 'no', ' ', 'abc' == 0 ? 'yes' : 'no', ' ', '1e3' == '1000' ? 'yes' : 'no', ' ', null == false ? 'yes' : 'no', "\n";

    // Strings in every written form (story 5).
    $part_text = 'part';
    echo "a $part_text, {$part_text}s \x41\u{1F600}\101\e[0m\v\f\0|", $part_text[0], $part_text[-1], "\n";
    $part_text[1] = 'o'; $part_text[6] = '!';
    echo <<<TEXT
          Kept $part_text
        and "{$part_text}" \$part_text
        TEXT, "\n", <<<'TEXT'
        Raw $part_text \n
        TEXT, "\n";

    // Casts, and asking about a variable (story 6).
    echo (int) '12abc', ' ', (integer) 3.99, ' ', (float) '1e3', ' ', (double) '.5x', ' ', (string) 0.1, ' ', (binary) 'b', ' ', (int) (bool) 'a', ' ', (int) (boolean) '0', "\n";
    $kept_value = 0; $dropped_value = 1; unset($dropped_value, $never_given);
    echo isset($kept_value, $dropped_value) ? 'set' : 'not set', ' ', empty($kept_value) ? 'empty' : 'full', ' ', isset($kept_value) ? 'set' : 'not set', ' ', $dropped_value ?? 'dropped', "\n";
    (void) ($kept_value + 1);

    // The other statements (story 7).
    $turn_index = 0;
    do {
        switch ($turn_index) {
            case 0: echo 'zero '; continue 2;
            case 1: echo 'one ';
            case 2: echo 'two '; break;
            default: echo 'more ';
        }
        echo match (true) { $turn_index < 2 => 'low ', $turn_index === 2, $turn_index === 3 => 'middle ', default => 'high ' };
    } while (++$turn_index < 5);
    for ($outer_index = 0; $outer_index < 3; $outer_index++):
        for ($inner_index = 0; $inner_index < 3; $inner_index++):
            if ($inner_index == 1): continue 2; elseif ($outer_index == 2): break 2; else: print $outer_index . $inner_index . ' '; endif;
        endfor;
    endfor;
    while ($turn_index > 0): $turn_index--; switch ($turn_index): case 2: echo 'colon'; endswitch; endwhile;
    goto end_label;
    echo 'jumped over';
    end_label:
    echo ' [', __FUNCTION__, "]\n";
}
run_in_function();
run_in_function();

include __DIR__ . '/epic_17_part.inc';

function include_in_function()
{
    include __DIR__ . '/epic_17_part.inc';
}
include_in_function();

$evaluated_code = <<<'CODE'
// Numbers in every written form, and their operators (story 2).
echo 0x1A, ' ', 0b101, ' ', 017, ' ', 0o17, ' ', 1_000_000, ' ', 1e3, ' ', .5e-3, "\n";
echo 2 ** 3 ** 2, ' ', -2 ** 2, ' ', ~5, ' ', +7, ' ', 6 & 3, ' ', 6 | 3, ' ', 6 ^ 3, ' ', 1 << 5, ' ', -64 >> 3, "\n";
echo PHP_INT_MAX + 1, ' ', PHP_INT_MIN, ' ', INF, ' ', NAN, ' ', -0.0, ' ', PHP_FLOAT_DIG, ' ', 9 ** 0.5, PHP_EOL;

// Giving a value in every way (story 3).
$first_number = $second_number = 12;
$first_number += 5; $first_number -= 2; $first_number *= 4; $first_number /= 3; $first_number %= 7;
$first_number **= 2; $first_number <<= 3; $first_number |= 5; $first_number &= 60; $first_number ^= 9; $first_number >>= 1;
$given_text = 'text'; $given_text .= $first_number; $missing_value ??= 'given';
$letter_text = 'Az'; $letter_text++; $null_value = null; ++$null_value; $half_number = 1.5; --$half_number;
$variable_name = 'second_number'; $$variable_name += 1; ++$$variable_name;
echo $first_number, ' ', $second_number, ' ', $given_text, ' ', $missing_value, ' ', $letter_text, ' ', $null_value, ' ', $half_number, "\n";
if (($found_number = $second_number * 2) !== 0) { echo 'found ', $found_number, "\n"; }

// Comparing and choosing (story 4).
echo 1 <=> 2, ' ', 'b' <=> 'a', ' ', (1 <> 2) ? 'differs' : 'same', ' ', 0 ?: 'other', ' ', $unknown_value ?? 'none', "\n";
$is_chosen = true and false; $is_other = (true xor true) or false;
echo $is_chosen ? 'yes' : 'no', ' ', $is_other ? 'yes' : 'no', ' ', 'abc' == 0 ? 'yes' : 'no', ' ', '1e3' == '1000' ? 'yes' : 'no', ' ', null == false ? 'yes' : 'no', "\n";

// Strings in every written form (story 5).
$part_text = 'part';
echo "a $part_text, {$part_text}s \x41\u{1F600}\101\e[0m\v\f\0|", $part_text[0], $part_text[-1], "\n";
$part_text[1] = 'o'; $part_text[6] = '!';
echo <<<TEXT
      Kept $part_text
    and "{$part_text}" \$part_text
    TEXT, "\n", <<<'TEXT'
    Raw $part_text \n
    TEXT, "\n";

// Casts, and asking about a variable (story 6).
echo (int) '12abc', ' ', (integer) 3.99, ' ', (float) '1e3', ' ', (double) '.5x', ' ', (string) 0.1, ' ', (binary) 'b', ' ', (int) (bool) 'a', ' ', (int) (boolean) '0', "\n";
$kept_value = 0; $dropped_value = 1; unset($dropped_value, $never_given);
echo isset($kept_value, $dropped_value) ? 'set' : 'not set', ' ', empty($kept_value) ? 'empty' : 'full', ' ', isset($kept_value) ? 'set' : 'not set', ' ', $dropped_value ?? 'dropped', "\n";
(void) ($kept_value + 1);

// The other statements (story 7).
$turn_index = 0;
do {
    switch ($turn_index) {
        case 0: echo 'zero '; continue 2;
        case 1: echo 'one ';
        case 2: echo 'two '; break;
        default: echo 'more ';
    }
    echo match (true) { $turn_index < 2 => 'low ', $turn_index === 2, $turn_index === 3 => 'middle ', default => 'high ' };
} while (++$turn_index < 5);
for ($outer_index = 0; $outer_index < 3; $outer_index++):
    for ($inner_index = 0; $inner_index < 3; $inner_index++):
        if ($inner_index == 1): continue 2; elseif ($outer_index == 2): break 2; else: print $outer_index . $inner_index . ' '; endif;
    endfor;
endfor;
while ($turn_index > 0): $turn_index--; switch ($turn_index): case 2: echo 'colon'; endswitch; endwhile;
goto end_label;
echo 'jumped over';
end_label:
echo ' [', __FUNCTION__, "]\n";
CODE;
eval($evaluated_code);

function eval_in_function($evaluated_code)
{
    eval($evaluated_code);
}
eval_in_function($evaluated_code);

eval("exit('ended in eval\n');");
