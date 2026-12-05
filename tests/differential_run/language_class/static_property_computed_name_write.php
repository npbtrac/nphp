<?php
// Writing static properties through a computed name: `A::$$name = ...`,
// `A::${expr}`, compound assignments, array elements, references.
class A
{
    public static $x = 1;
    public static array $arr = [];
    protected static $hidden = 'h';
}
$n = 'x';
A::$$n = 5;
var_dump(A::$x);
A::${'x'} += 2;
var_dump(A::$x);
$m = 'arr';
A::$$m[] = 3;
A::$$m['k'] = 4;
A::${'a' . 'rr'}['nested'][] = 5;
var_dump(A::$arr);
$r = &A::$$n;
$r = 9;
var_dump(A::$x);
A::$$n++;
--A::$$n;
var_dump(A::$x);
unset($r);
var_dump(isset(A::$$n), isset(A::$$m['k']), empty(A::$$m['zz']));
try {
    A::$$m = 'str';
} catch (TypeError $e) {
    echo $e->getMessage(), "\n";
}
$c = 'A';
$c::$$n = 11;
var_dump(A::$x);
try {
    $missingName = 'missing';
    A::$$missingName = 1;
} catch (Error $e) {
    echo $e->getMessage(), "\n";
}
try {
    $hiddenName = 'hidden';
    A::$$hiddenName = 1;
} catch (Error $e) {
    echo $e->getMessage(), "\n";
}
list(A::$$n, A::$$m) = [20, [1]];
var_dump(A::$x, A::$arr);
[$n => A::$$n] = ['x' => 21];
var_dump(A::$x);
foreach ([1, 2] as A::$$n) {
}
var_dump(A::$x);
