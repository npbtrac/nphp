<?php
declare(strict_types=1);
// `call_user_func` and `call_user_func_array` found by their names make the
// call themselves: `strict_types` of the file that calls is not for it.
function w(int $a, ...$r): int { return $a + count($r); }
echo w(1, 2, 3), "\n";
$f = 'call_user_func_array'; echo $f('w', ["8", 9]), "\n";
$g = 'call_user_func'; echo $g('w', "8", 9), "\n";
echo $f($f, ['w', ["4"]]), "\n";
$h = 'w'; echo $h(...[3, 4]), "\n";
echo call_user_func_array('call_user_func', ['w', "8"]), "\n";
eval('function ev(int $a): int { return $a; }');
$f = "call_user_func_array"; echo $f("ev", ["7"]);
$f="call_user_func"; echo $f("ev", "8");
echo call_user_func_array("call_user_func", ["ev", "9"]);
// The function's name before `...$list`, and names of the two values: PHP
// makes these calls itself, so the values are converted here too.
echo "\n", call_user_func('w', ...['4', '5']), "\n";
echo call_user_func(...['w', '6'], ...['7']), "\n";
echo call_user_func_array(callback: 'w', args: ['8', '9']), "\n";
