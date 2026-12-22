<?php
// Code put together for eval at one place that differs only in its
// numbers, run again in another order: nphp keeps one program for all of
// it, and each must run with its own numbers. Values that aren't whole
// numbers, and code of another form, must not be taken for one another.
$variable = 7;
$text = 'abcdefgh';
$printed = '';
for ($round = 0; $round < 3; $round++) {
    for ($i = 0; $i < 12; $i++) {
        $number = ($i * 5 + $round * 7) % 12 - 4;
        $form = ($i + $round) % 9;
        $code = 'return ' . $number . ' * 2 + $variable;';
        if ($form == 1) {
            $code = 'return $variable - ' . $number . ';';
        }
        if ($form == 2) {
            $code = 'return ' . $number . '.0;';
        }
        if ($form == 3) {
            $code = 'return "n' . $number . '" . $variable;';
        }
        if ($form == 4) {
            $code = 'if ($variable > ' . $number . ') { return "above"; } return ' . $number . ';';
        }
        if ($form == 5) {
            $code = 'return $text[' . $number . '] . ' . "'" . $number . "'" . ';';
        }
        if ($form == 6) {
            $code = 'return ' . $number . ' == 3 ? 1.5 : ' . $number . ' * 9000000000000000000;';
        }
        if ($form == 7) {
            $code = 'for ($t = 0, $s = 0; $t < 4; $t++) { $s = $s + ' . $number . '; } return $s;';
        }
        if ($form == 8) {
            $code = "\n" . 'return $missing_' . ($i % 2) . ' ?? ' . $number . ';';
        }
        echo $form, ' ', $number, ' ', eval($code), "\n";
    }
}

// Zero and its negative, as floats.
print_zeros(3);
function print_zeros($count)
{
    for ($i = 0; $i < $count * 2; $i++) {
        $zero = $i % 2 == 0 ? '0.0' : '-0.0';
        echo eval('return ' . $zero . ';'), ' ';
    }
    echo "\n";
}

// eval inside itself, at the same place, with other numbers.
function count_down($number)
{
    if ($number < 1) {
        return 0;
    }
    return eval('$inner = count_down(' . $number . ' - 1); return $inner + ' . $number . ';');
}
echo count_down(6), ' ', count_down(3), ' ', count_down(6), "\n";

// A warning of kept code has the line and the values of its own text.
for ($i = 0; $i < 4; $i++) {
    $number = $i % 2 + 20;
    echo eval('$got = $text[' . $number . "];\nreturn " . $number . ' . "-" . $got;'), "\n";
}

// Functions code from eval declares, once it ran.
for ($i = 1; $i < 4; $i++) {
    eval('echo "declares ' . $i . ' "; function show_made_' . $i . '($a) { $b = "v" . $a; return $b . ' . $i . '; } echo show_made_' . $i . '(0), "\n";');
}
for ($i = 1; $i < 4; $i++) {
    $name = 'show_made_' . $i;
    echo $name($i * 2), ' ', show_made_1($i), "\n";
}
for ($i = 3; $i > -2; $i--) {
    echo eval('return ' . $variable . ' % ' . $i . ' + divide_' . 'ten(' . $i . ');'), "\n";
}
function divide_ten($number)
{
    return 10 / $number;
}
