<?php
// A default value that reads a constant is made a float where its
// parameter is checked, after the parameters before it: a stack trace of
// a call refused before that shows the whole number.
const OWN_NUMBER = 7;

function half_of(float $number = PHP_INT_MAX, float $level = E_ALL, ?float $written = 5)
{
    return $number / 2 + $level + $written;
}

function name_number($value)
{
    if ($value === null) {
        return 'null ';
    }
    return ($value === (float) $value ? 'float ' : 'int ') . $value . ' ';
}

function show_number(float $number = E_ALL, int|float $either = E_ALL, ?float $own = OWN_NUMBER)
{
    echo name_number($number), name_number($either), name_number($own), "\n";
}

function needs_list(array $list, float $level = E_ALL, float $double = 2 * E_ALL, float $written = 5, ?float $own = OWN_NUMBER, $last = 1)
{
    return $level;
}

for ($turn = 0; $turn < 3; $turn++) {
    show_number();
    show_number(either: 1);
    call_user_func('show_number', own: 2);
    echo name_number(half_of()), name_number(half_of(written: null)), name_number(needs_list([], last: 2)), "\n";
}
echo name_number(call_user_func('needs_list', [], last: 3)), "\n";
needs_list(list: 1, last: 2);
