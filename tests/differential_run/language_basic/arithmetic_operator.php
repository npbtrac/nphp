<?php
// Ints, floats, numeric strings, overflow into floats, and the warnings.
$int_value = 7;
$float_value = 2.5;
var_dump($int_value + 3, $int_value - 10, $int_value * 6, $int_value / 2, 10 / 5);
var_dump($int_value % 3, -7 % 3, 7 % -3, PHP_INT_MIN % -1, $float_value * 2);
var_dump(2 ** 10, 2 ** 0.5, 2 ** -1, 2 ** 63, (-2) ** 63, 0 ** 0, 10 ** 20);
var_dump(PHP_INT_MAX + 1, PHP_INT_MIN - 1, PHP_INT_MAX * 2, -PHP_INT_MIN, PHP_INT_MIN / -1);
var_dump("5" + "3", "1.5" + 1, "1e3" + 1, " 4" + 1, "4 " + 1, null + 1, true + 1);
var_dump("12abc" + 1);
var_dump(5.7 % 2, 1.5 | 2, ~1.5);
var_dump(0.1 + 0.2, 1e15 + 1, -0.0, 1e400, -1e400);
