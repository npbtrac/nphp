<?php
// Code of `eval` in a loop gives a variable a reference that is there
// already: the loop, which used the variable as a plain one, sees it.
$b = 1; $c = 1; $e = &$c;
for ($j = 0; $j < 3; $j++) { echo $b . "x"; $b = 3; eval('$b = &$e;'); }
$e = 5; echo $b, $c, "\n"; unset($b);

$b = 1; $c = 2; $l = [&$c];
for ($j = 0; $j < 3; $j++) { echo $b + 1, ' '; eval('$b = &$l[0];'); $b++; }
echo $b, $c, "\n"; unset($b);

$b = 1; $n = 'c';
for ($j = 0; $j < 3; $j++) { echo $b . "x"; eval('$b = &$$n;'); $b .= $j; }
echo $b, $c, "\n"; unset($b);

$g = 1; $h = &$g;
function use_global() {
    $g = 2;
    for ($j = 0; $j < 3; $j++) { echo $g . "x"; eval('global $g;'); $g++; }
    $g = $g . 'y';
}
use_global(); echo $g, $h, "\n";

function use_globals_item() {
    $b = 2;
    for ($j = 0; $j < 3; $j++) { if ($b > 0) echo $b, ' '; eval('$b = &$GLOBALS["c"];'); $b = $j + 1; }
    return $b;
}
echo use_globals_item(), $c, "\n";

function use_static() {
    static $e = 8; $b = 1;
    for ($j = 0; $j < 3; $j++) { echo $b . "x"; eval('$b = &$e;'); $e++; }
    return $b;
}
echo use_static(), ' ', use_static(), "\n";

$l = [1, 2, 3]; $k = &$l[1]; $v = 9;
for ($j = 0; $j < 3; $j++) { echo $v . "x"; eval('foreach ($l as &$v) { if ($v % 2 == 0) break; }'); $v += 2; }
$k = 8; echo $v, $l[1], "\n"; unset($v);

$b = 1;
for ($j = 0; $j < 3; $j++) { echo $b . "x"; eval('$f = function () use (&$c) { $GLOBALS["b"] = &$c; return 1; }; $f(); [&$b] = $l;'); $b = "z$j"; }
echo $b, $l[0], $c, "\n"; unset($b);

$b = 1; $i = 0;
while ($i++ < 3) { $t = "$b|"; for ($j = 0; $j < 2; $j++) { $t .= $b; eval('$b = &$e;'); $b = $i . $j; } echo $t, ' '; }
echo $b, $e, "\n";

// A function that comes with such code links the script's variables, and so
// does a handler of errors it has: the loops of the script see that too.
eval('function change_late() { global $b; $b = 7; return 2; }
function link_late() { $GLOBALS["b"] = &$GLOBALS["c"]; }
function warn_late($level_value, $message_text) { $GLOBALS["b"] = &$GLOBALS["e"]; echo "!"; }');
function call_late() { link_late(); }
$b = 1;
for ($j = 0; $j < 3; $j++) { echo $b . 'x'; $b = $j; change_late(); }
echo $b, "\n";
for ($j = 0; $j < 3; $j++) { $t = [$b, change_late(), $b]; echo $t[0], $t[2], ' '; $b = $j; }
unset($b); $b = 2; $late_name = 'link_late';
for ($j = 0; $j < 3; $j++) { echo $b . 'x'; $late_name(); $c++; }
echo $b, "\n"; unset($b); $b = 2;
for ($j = 0; $j < 3; $j++) { echo $b . 'x'; call_late(); $c++; }
echo $b, "\n"; unset($b); $b = 2;
$late_closure = eval('return function () { $GLOBALS["b"] = &$GLOBALS["c"]; };');
$j = 0;
while ($j++ < 3) { echo $b . 'x'; $late_closure(); $c++; }
echo $b, "\n"; unset($b); $b = 2;
eval('set_error_handler("warn_late");');
for ($j = 0; $j < 3; $j++) { echo $b . 'x'; echo $missing_name; $e = $j; }
echo $b, "\n";
