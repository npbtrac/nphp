<?php
function plain($n) { $n++; return $n; }
$pick = rand(1, 1) ? 'plain' : 'h2';
eval('function h1($q, $f) { $n = "x"; $a = [1, 2]; $b = &$a[0]; $b++; [&$c, $d] = $a; $c = 9;
 $m = &$n; $m .= "y"; $r = h2(); $r .= 1; $l = [&$r, 2]; $l[0] = 7; $g = $q; $gg = &$g; $f2 = $f; $gg = plain($g); $w = $f2($g); $w2 = $f2($a[0]);
 $t = $n . ($n = "z"); $k = [$a, &$n]; $k[0][0] = 5; $k[1] .= "k";
 return [$a[0], $a[1], $r, $n, $g, $w, $w2, $t, $d, $m]; }
 function h2() { $s = 5; $p = &$s; $s++; return $p; }');
echo show(h1(3, $pick)), "\n";
echo show(h1(4, 'plain')), "\n";
function show($l) { $t = ""; foreach ($l as $i) $t .= $i . ","; return $t; }
eval('function r($n) { $m = &$n; if ($m > 0) { $m--; return r($n) + $m; } return 0; }
function s($n) { $a = ["x" => ["y" => $n]]; $p = &$a["x"]["y"]; $p .= "!"; $b = $a; $b["x"]["y"] = "q"; $z = &$new["k"][]; $z = 4; unset($p); $p = 1; return $a["x"]["y"] . $new["k"][0] . $p . $b["x"]["y"]; }
function t($n) { $x = 1.5; $y = &$x; $y += $n; if ($x > 3) $y = "big"; $s = "$x-$y"; for ($i = 0; $i < 5; $i++) { $q = &$i; $q++; $s .= $i; } return $s . isset($y) . isset($nope); }');
echo r(5), s('a'), t(1), t(9), "\n";
