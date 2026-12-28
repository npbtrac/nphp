<?php
// Epic 21, story 2: array_push, array_pop, array_shift, array_unshift and
// array_splice, which change the array of a variable: one of the script, of
// a function, an element, a reference, one linked by `global` or `static`,
// one found by its name; and copies of it, which stay as they are.
function show_one($v, $d) {
    $p = '';
    for ($i = 0; $i < $d; $i++) { $p .= ' '; }
    if ($v === null) { echo $p, "null\n"; }
    elseif ($v === true) { echo $p, "true\n"; }
    elseif ($v === false) { echo $p, "false\n"; }
    elseif ($v !== $v) { echo $p, "float NAN\n"; }
    elseif ($v === (array) $v) {
        echo $p, "array\n";
        foreach ($v as $k => $x) { echo $p, $k === (int) $k ? 'int ' : 'string ', $k, " =>\n"; show_one($x, $d + 2); }
        // The key the next value gets.
        $v[] = 1;
        foreach ($v as $k => $x) {}
        echo $p, 'next ', $k, "\n";
    }
    elseif ($v === (int) $v) { echo $p, 'int ', $v, "\n"; }
    elseif ($v === (string) $v) { echo $p, 'string ', $v, "\n"; }
    else { echo $p, 'float ', $v, "\n"; }
}
function show(...$values) { foreach ($values as $v) { show_one($v, 0); } }

$a = [1, 2];
show(array_push($a, 3, 4));
show($a);
array_push($a, [5], "x");
show($a);
show(array_pop($a));
show($a);
show(array_shift($a));
show($a);
show(array_unshift($a, 'z', 'y'));
show($a);
$b = $a;
array_push($a, $a);
show($a, $b);
$a = ['a' => 1, 5 => 2];
array_push($a, 3);
show($a);
show(array_shift($a));
show($a);
array_unshift($a, 9);
show($a);
show(array_pop($a), array_pop($a), array_pop($a), array_pop($a), array_pop($a), $a);
$e = [];
show(array_pop($e), array_shift($e), $e);
$m = ['l' => [1], 'k' => ['q' => [2]]];
array_push($m['l'], 2);
array_push($m['k']['q'], 3);
show(array_pop($m['k']['q']));
show($m);
$x = [1, 2, 3, 4, 5];
show(array_splice($x, 1, 2));
show($x);
show(array_splice($x, 1, 0, ['a', 'b']));
show($x);
array_splice($x, -2);
show($x);
array_splice($x, 1, 1, 'one');
show($x);
array_splice($x, 1, null, null);
show($x);
$x = ['a' => 1, 'b' => 2, 3, 4];
show(array_splice($x, 1, 2, ['n' => 5, 6]));
show($x);
array_splice(offset:0, array:$x, replacement:[7]);
show($x);
array_splice($x, 0, length:1);
show($x);
$l = [4, 5];
array_push($x, ...$l);
show($x);
array_push($x, 1, ...$l, ...[8]);
show($x);
array_unshift($x, ...[1, 2]);
show($x);
function f(&$p){ array_push($p, 1); array_pop($p); array_unshift($p, 0); }
f($x);
show($x);
$r = &$x;
array_push($r, 'r');
show($x);
$n = 'x';
array_push($$n, 'nn');
show($x);
function g(){ global $x; array_shift($x); static $st=[]; array_push($st, count($x)); return $st; }
g();
show(g(), $x);
$GLOBALS['x'][]=1;
array_push($GLOBALS['x'], 2);
show($x);
show(array_pop(array_values([1, 2, 3])));
for($i=0;$i<40;$i++) array_push($e, $i);
show(count($e));
while(array_shift($e)!==30);
show($e);
$q = [3 => 1, 7 => 2];
show(array_pop($q));
$q[]=1;
show($q);
show(call_user_func('array_push', [1], 2));
show(call_user_func_array('array_pop', [[1, 2]]));
$big = [1, 2, 3];
array_push($big, $big[0]++, $big[0]);
show($big);
$x = array_pop($x);
show($x);
$w = [1, 2, 3];
foreach($w as $v){ array_shift($w); }
show($w);
end($w);
array_push($w, 1, 2);
show(current($w));
next($w);
show(key($w));
array_unshift($w, 1);
show(key($w));
eval('array_push($w, 77); array_splice($w, 0, 1); show(array_pop($w));');
show($w);
