<?php
// References that cross between the script and code from eval: by names,
// through $GLOBALS, given back by functions, and in functions declared late.
function show($v) {
    // Only an array is more than any string.
    if ($v > 'zzzz') {
        echo '[';
        foreach ($v as $k => $i) {
            echo $k, '=>';
            show($i);
            echo ',';
        }
        echo ']';
    } else {
        echo $v ?? 'null';
    }
}
function put(&$v, $k = 1) { $v = $k + 1; return $k; }
function &pick(array &$l, $i) { return $l[$i]; }
function all(&...$r) { foreach ($r as $i => &$v) { $v = $i + 10; } }
function plain($a, $b = 2) { return $a + $b; }
function mix($a, &$b, ...$c) { $b = $a + count($c); }

echo "\ng1: ";
eval('$made=1; put($GLOBALS["made"],4); echo $made+1; $made .= "x"; echo $made;');
echo $made;
$made=3;
echo $made;

echo "\ng2: ";
function in2() { $q=2; eval('put($GLOBALS["mm"],4); $n="q"; put($$n, 8); echo $q+1; $q++; echo $q;'); $q++; echo $q; return $q; } $mm=1;
echo in2(), $mm+1;
$mm++;
echo $mm;

echo "\ng3: ";
eval('function late(&$v) { $v = 7; } function own() { $n="w"; $w=1; late($$n); $w++; return $w; } echo own(); $n="k"; late($$n); echo $k+1;');
echo $k+1;
$m="z";
late($$m);
echo $z+1;

echo "\ng4: ";
eval('$f = "put"; $x=1; $f($x); echo $x+1; $x+=2; call_user_func("plain", $x); echo call_user_func($f, $x);');

echo "\ng6: ";
for ($i=0;$i<3;$i++) { eval('if ($i == 1) { eval("function lat(&\$v) { \$v = 9; }"); } if ($i > 0) { lat($h); echo $h; $h = $h + 1; echo $h; }'); }

echo "\nh4: ";
eval('function &gr() { static $s = 1; $s++; return $s; }');
$a = gr();
$b = &gr();
$b = 10;
echo $a, gr(), call_user_func('gr');
$f='gr';
$c = &$f();
$c = 40;
echo $f() + 1;

echo "\nh5: ";
function &gs() { static $s = 1; $s++; return $s; } eval('$a = gs(); $b = &gs(); $b = 10; echo $a, gs(); $f="gs"; $c = &$f(); $c = 40; echo $f() + 1; foreach ([gs(), gs()] as $k => $v) { echo $k, $v; } echo gs() . "x";');

echo "\nh6: ";
function pl(&$a) { $a++; } eval('$t = [1,2]; foreach ($t as $k => &$v) { pl($v); } unset($v); echo $t[0], $t[1]; pl($t["q"]["r"]); echo $t["q"]["r"]; function two(&$a, $b) { $a = $b; } two($t, $t); echo $t[1];');
 two($t[0], $t);
echo $t[0][1];
