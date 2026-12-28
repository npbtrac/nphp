<?php
// The same calls as in eval_sharing.php, the other way: the script declares
// the functions, and code from eval calls them.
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

echo "\nel: ";
eval('$a=[[1,2],\'k\'=>[\'z\'=>3]]; put($a[0][1]); put($a[\'k\'][\'z\'], 7); put($a[\'new\'][\'deep\']); put($a[]); put($a[][]); show($a);');

echo "\nun: ";
eval('put($zz); show($zz); $i=0; $a=[1,2,3]; put($a[$i++], $i); show($a); echo $i; plain($a[0], $a[9]);');

echo "\nnm: ";
eval('$q=5; put(k: 9, v: $q); show($q); put(v: $w); show($w); mix(b: $e, a: 4); show($e);');

echo "\nsp: ";
eval('$a=[1,2]; all(...$a); show($a); $b=[5]; put(...$b); show($b); $x=1;$y=2; all($x,$y); show($x);show($y); $c=[\'v\'=>1]; $d=[1,2]; all($x, ...$d); show($d); show($x);');

echo "\nrs: ";
eval('$l=[1,2,3]; $r=&pick($l,1); $r=50; show($l); $s=pick($l,2); $s=9; show($l); pick($l,0); echo pick($l,0)+1; foreach ([1] as $_) { $t = &pick($l,0); $t++; } show($l);');

echo "\nnt: ";
eval('$l=[1,2]; put(plain(1)); put(pick($l, 1)); show($l);');

echo "\nca: ";
eval('$q=[1]; call_user_func_array(\'put\', [1]); call_user_func(\'put\', 3); $z=1; call_user_func_array(\'put\', [&$z, 6]); show($z); call_user_func(\'put\', $z); show($z);');

echo "\ndy: ";
eval('foreach ([\'put\',\'plain\'] as $f) { $v=3; echo $f($v), \' \'; show($v); $a=[3]; $f($a[0]); show($a); $f($n[1]); show($n ?? \'none\'); }');

echo "\ncl: ";
eval('$c = function (&$p) use (&$x) { $p = 5; $x = $p + 1; }; $x=0; $c($m); show($m); show($x); $d = eval(\'return function (&$p) { $p .= "a"; };\'); $s=\'s\'; $d($s); show($s); $o=[\'h\'=>$d]; $o[\'h\']($s); show($s); eval(\'$c($s);\'); show($s); $fn = fn(&$g) => $g = 3; $fn($s); show($s); (eval(\'return fn(&$g) => $g = 8;\'))($s); show($s);');

echo "\nfc: ";
eval('$p = put(...); $p($s, 2); show($s); $p = eval(\'return put(...);\'); $p($s, 3); show($s);');

echo "\nlo: ";
eval('function run() { $t=0; for ($i=0;$i<2000;$i++) { put($t, $t); } return $t; } echo run(); $g=0; for ($i=0;$i<2000;$i++) { put($g, $g); } echo $g;');

echo "\ngl: ";
eval('function gg() { global $gv; put($gv, 3); $l=[\'a\'=>1]; put($l[\'a\']); show($l); static $st; put($st, ($st ?? 0) + 1); return $st; } echo gg(), gg(); show($gv); put($GLOBALS[\'made\'], 4); show($made);');

echo "\nsw: ";
eval('function sw2(&$a, &$b) { $t=$a; $a=$b; $b=$t; } $a=1; $b=\'t\'; sw2($a,$b); eval(\'sw2($a,$b);\'); eval(\'$h = [1, 2]; sw2($h[0], $h[1]); show($h); sw2($a, $h);\'); show($a); show($b); show($h);');

echo "\nfw: ";
eval('foreach ([1,2] as $v) { put($v, $v); show($v); } $w=[1,2]; foreach ($w as &$v) { put($v, $v); } unset($v); show($w); foreach (pick($w, 0) === 2 ? [1] : [] as $k) { show($k); }');

echo "\nst: ";
eval('$s=\'abc\'; $n=\'s\'; put($$n); show($s);');

echo "\ndep: ";
eval('function deep($n, &$o) { if ($n == 0) { put($o, 1); return; } deep($n - 1, $o); } deep(50, $o); show($o); eval(\'function rec($n, &$o) { if ($n == 0) { deep(3, $o); $o++; return; } rec($n - 1, $o); }\'); rec(30, $o); show($o);');
