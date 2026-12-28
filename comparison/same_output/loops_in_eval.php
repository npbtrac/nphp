<?php
// Functions that `eval` declares, whose loops and names go through "&".
eval('function a1() { $x = "v"; $y = &$x; $n = "x"; return $$n . "|"; }'); echo a1();
eval('function a2() { $x = "v"; $y = &$x; $n = "x"; $$n = "w"; return $y . "|"; }'); echo a2();
eval('function a3() { $x = 5; $y = &$x; $l = compact("x", "y"); $l["x"] = 7; return $x . $l["y"] . "|"; }'); echo a3();
eval('function a4() { $x = 5; $y = &$x; $t = ""; foreach (get_defined_vars() as $k => $v) $t .= $k . $v; return $t . "|"; }'); echo a4();
echo "\n";
eval('function b1() { $x = [1, 2]; foreach ($x as $k => &$v) { $v .= $k; } return $x[0] . $x[1] . "|"; }'); echo b1();
eval('function b2() { $x = [1, 2]; $y = &$x; foreach ($y as $k => &$v) { $v .= $k; if ($k == 0) $x[] = 8; } unset($v); return $x[0] . $x[1] . $x[2] . "|"; }'); echo b2();
eval('function b3() { $x = ["a" => [1, 2], "b" => [3]]; foreach ($x as &$r) foreach ($r as $k => &$v) { $v = $v * 2 . "k$k"; } unset($r, $v); $t = ""; foreach ($x as $k => $r) foreach ($r as $v) $t .= $k . $v; return $t . "|"; }'); echo b3();
eval('function b4() { $x = [1, 2, 3, 4]; foreach ($x as &$v) { if ($v == 2) continue; if ($v == 4) break; $v = 0; } $v = 9; $z = $x; $v = 10; return $x[0] . $x[1] . $x[2] . $x[3] . $z[3] . "|"; }'); echo b4();
eval('function b5($q) { foreach ($q as &$v) { if ($v == 2) return $v; $v++; } }'); echo b5([1, 2, 3]), '|';
eval('function b6() { $x = [1]; foreach ($x as &$v) { $x = 5; } return $x . "|"; }'); echo b6();
eval('function b7() { $x = 5; foreach ($x as &$v) { echo 1; } foreach ([1, 2] as &$v) { $v++; echo $v; } foreach ([] as $k => &$v) echo "no"; return "|"; }'); echo b7();
eval('function b8() { $o = ["l" => ["x" => 1, "y" => 2]]; foreach ($o["l"] as $k => &$v) { $v = $k . $v; } return $o["l"]["x"] . $o["l"]["y"] . "|"; }'); echo b8();
echo "\n";
eval('function c1($n) { $m = &$n; $f = fn() => $n + 1; $m = 5; $g = function () use ($n) { return $n; }; $h = function () use (&$n) { $n++; }; $h(); return $f() . $g() . $n . "|"; }'); echo c1(2);
eval('function c2($n) { $m = &$n; $m = "s"; $n[0] = "t"; $m .= $n; return isset($m) . empty($n) . ($n ?? "z") . strrev2($m) . "|"; } function strrev2($s) { $s = &$s; return $s; }'); echo c2(2);
eval('function c3($n) { $l = [$n]; $m = &$l[0]; $c = $l; $m = 9; $l["k"] = &$u; $u = 3; list("j" => $p, "k" => $q) = ["j" => $l[0], "k" => $l["k"]]; return $c[0] . $l[0] . $p . $q . "|"; }'); echo c3(2);
eval('function c4(...$r) { $m = &$r[1]; $m = "z"; $s = 0; switch ($m) { case "z": $s = 4; } while ($s > 0) { $w = &$s; $w--; } return $r[1] . $s . "$m {$r[0]}" . (int) $w . "|"; }'); echo c4(1, 2);
eval('function c5($a) { $b = &$a["x"]["y"]; return isset($a["x"]) . ($b === null) . (array_len($a)) . "|"; } function array_len($q) { $n = 0; foreach ($q as &$i) $n++; return $n; }'); echo c5([]);
echo "\n";
eval('function d1() { $x = 1; $y = &$x; $c = extract(["x" => "e", "z" => 2]); return $y . $x . $z . $c . "|"; }'); echo d1(), d1();
eval('function d2($n) { $x = [1]; $y = &$x; ${$n . "x"}[] = 5; $$n = $n; return count_all($y) . "$x[0]|"; } function count_all($l) { $t = 0; foreach ($l as $i) $t++; return $t; }'); echo d2("");
eval('function d3($n) { $x = 4; $y = &$x; $$n .= "k"; $$n = $$n . "l"; unset($$n); return $y . isset($$n) . isset($x) . "|"; }'); echo d3("x");
eval('function d4($n) { $x = 4; $y = &$x; $l = compact($n, "y"); $m = "a$n"; $ax = 1; $w = &$ax; $q = ${"a" . $n}; $t = ""; foreach ($l as $k => $v) $t .= "$k$v"; return $t . $q . $$m . "|"; }'); echo d4("x");
eval('function d5($n) { for ($i = 0; $i < 4; $i++) { $x = $i; $y = &$x; $$n = $$n + 10; echo $y, ","; } return "|"; }'); echo d5("x");
echo "\n";
eval('function t() { $x = 5; $l = [1, &$x, 3]; show($l); $l = [1, 2, 3]; $y = &$l[2]; show($l); $l["k"] = &$x; show($l); }'); t();
t();
function show($q) { foreach ($q as $w => $v) { echo $w, "=", $v, ","; } echo "\n"; }
