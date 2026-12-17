<?php
// `isset`, `empty` and `unset` (epic 17, story 6), in both modes as in PHP:
// of variables, of offsets with every kind of key, in loops and from eval.
echo "-- offsets\n";
$t='a0c'; $n=5; $z=null; $f=false; $e='';
$k=0;
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t[0]) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k=0;
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n[0]) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k=0;
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z[0]) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k=0;
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f[0]) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k=0;
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e[0]) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k=0;
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope[0]) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k='1';
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t['1']) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k='1';
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n['1']) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k='1';
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z['1']) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k='1';
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f['1']) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k='1';
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e['1']) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k='1';
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope['1']) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k='1x';
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t['1x']) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k='1x';
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n['1x']) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k='1x';
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z['1x']) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k='1x';
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f['1x']) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k='1x';
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e['1x']) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k='1x';
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope['1x']) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k=' 1';
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t[' 1']) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k=' 1';
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n[' 1']) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k=' 1';
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z[' 1']) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k=' 1';
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f[' 1']) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k=' 1';
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e[' 1']) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k=' 1';
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope[' 1']) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k='1 ';
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t['1 ']) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k='1 ';
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n['1 ']) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k='1 ';
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z['1 ']) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k='1 ';
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f['1 ']) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k='1 ';
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e['1 ']) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k='1 ';
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope['1 ']) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k='x';
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t['x']) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k='x';
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n['x']) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k='x';
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z['x']) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k='x';
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f['x']) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k='x';
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e['x']) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k='x';
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope['x']) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k=1.7;
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t[1.7]) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k=1.7;
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n[1.7]) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k=1.7;
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z[1.7]) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k=1.7;
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f[1.7]) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k=1.7;
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e[1.7]) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k=1.7;
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope[1.7]) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k='1.0';
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t['1.0']) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k='1.0';
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n['1.0']) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k='1.0';
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z['1.0']) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k='1.0';
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f['1.0']) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k='1.0';
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e['1.0']) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k='1.0';
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope['1.0']) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k=true;
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t[true]) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k=true;
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n[true]) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k=true;
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z[true]) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k=true;
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f[true]) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k=true;
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e[true]) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k=true;
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope[true]) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k=false;
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t[false]) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k=false;
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n[false]) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k=false;
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z[false]) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k=false;
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f[false]) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k=false;
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e[false]) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k=false;
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope[false]) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k=null;
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t[null]) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k=null;
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n[null]) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k=null;
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z[null]) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k=null;
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f[null]) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k=null;
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e[null]) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k=null;
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope[null]) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k=NAN;
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t[NAN]) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k=NAN;
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n[NAN]) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k=NAN;
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z[NAN]) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k=NAN;
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f[NAN]) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k=NAN;
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e[NAN]) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k=NAN;
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope[NAN]) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k=INF;
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t[INF]) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k=INF;
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n[INF]) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k=INF;
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z[INF]) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k=INF;
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f[INF]) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k=INF;
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e[INF]) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k=INF;
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope[INF]) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k=1e30;
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t[1e30]) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k=1e30;
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n[1e30]) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k=1e30;
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z[1e30]) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k=1e30;
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f[1e30]) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k=1e30;
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e[1e30]) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k=1e30;
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope[1e30]) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k='1e0';
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t['1e0']) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k='1e0';
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n['1e0']) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k='1e0';
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z['1e0']) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k='1e0';
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f['1e0']) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k='1e0';
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e['1e0']) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k='1e0';
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope['1e0']) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k='';
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t['']) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k='';
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n['']) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k='';
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z['']) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k='';
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f['']) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k='';
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e['']) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k='';
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope['']) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k=-3;
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t[-3]) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k=-3;
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n[-3]) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k=-3;
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z[-3]) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k=-3;
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f[-3]) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k=-3;
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e[-3]) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k=-3;
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope[-3]) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k=-4;
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t[-4]) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k=-4;
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n[-4]) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k=-4;
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z[-4]) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k=-4;
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f[-4]) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k=-4;
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e[-4]) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k=-4;
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope[-4]) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k='-1';
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t['-1']) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k='-1';
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n['-1']) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k='-1';
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z['-1']) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k='-1';
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f['-1']) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k='-1';
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e['-1']) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k='-1';
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope['-1']) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k=2.0;
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t[2.0]) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k=2.0;
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n[2.0]) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k=2.0;
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z[2.0]) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k=2.0;
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f[2.0]) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k=2.0;
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e[2.0]) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k=2.0;
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope[2.0]) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
$k=-0.5;
echo isset($t[$k]) ? 'Y' : 'n', empty($t[$k]) ? 'E' : 'f', isset($t[-0.5]) ? 'Y' : 'n', $t[$k] ?? 'D', isset($t[$k][0]) ? 'Y':'n', empty($t[0][$k]) ? 'E':'f', "\n";
if (isset($t[$k])) { echo 1; } if (!isset($t[$k])) { echo 2; } if (empty($t[$k])) { echo 3; } if (!empty($t[$k])) { echo 4; }
$k=-0.5;
echo isset($n[$k]) ? 'Y' : 'n', empty($n[$k]) ? 'E' : 'f', isset($n[-0.5]) ? 'Y' : 'n', $n[$k] ?? 'D', isset($n[$k][0]) ? 'Y':'n', empty($n[0][$k]) ? 'E':'f', "\n";
if (isset($n[$k])) { echo 1; } if (!isset($n[$k])) { echo 2; } if (empty($n[$k])) { echo 3; } if (!empty($n[$k])) { echo 4; }
$k=-0.5;
echo isset($z[$k]) ? 'Y' : 'n', empty($z[$k]) ? 'E' : 'f', isset($z[-0.5]) ? 'Y' : 'n', $z[$k] ?? 'D', isset($z[$k][0]) ? 'Y':'n', empty($z[0][$k]) ? 'E':'f', "\n";
if (isset($z[$k])) { echo 1; } if (!isset($z[$k])) { echo 2; } if (empty($z[$k])) { echo 3; } if (!empty($z[$k])) { echo 4; }
$k=-0.5;
echo isset($f[$k]) ? 'Y' : 'n', empty($f[$k]) ? 'E' : 'f', isset($f[-0.5]) ? 'Y' : 'n', $f[$k] ?? 'D', isset($f[$k][0]) ? 'Y':'n', empty($f[0][$k]) ? 'E':'f', "\n";
if (isset($f[$k])) { echo 1; } if (!isset($f[$k])) { echo 2; } if (empty($f[$k])) { echo 3; } if (!empty($f[$k])) { echo 4; }
$k=-0.5;
echo isset($e[$k]) ? 'Y' : 'n', empty($e[$k]) ? 'E' : 'f', isset($e[-0.5]) ? 'Y' : 'n', $e[$k] ?? 'D', isset($e[$k][0]) ? 'Y':'n', empty($e[0][$k]) ? 'E':'f', "\n";
if (isset($e[$k])) { echo 1; } if (!isset($e[$k])) { echo 2; } if (empty($e[$k])) { echo 3; } if (!empty($e[$k])) { echo 4; }
$k=-0.5;
echo isset($nope[$k]) ? 'Y' : 'n', empty($nope[$k]) ? 'E' : 'f', isset($nope[-0.5]) ? 'Y' : 'n', $nope[$k] ?? 'D', isset($nope[$k][0]) ? 'Y':'n', empty($nope[0][$k]) ? 'E':'f', "\n";
if (isset($nope[$k])) { echo 1; } if (!isset($nope[$k])) { echo 2; } if (empty($nope[$k])) { echo 3; } if (!empty($nope[$k])) { echo 4; }
echo "\n";
echo "-- loops\n";
function unset_in_branch($q7) { $v7 = 1; if ($q7) { unset($v7); } return isset($v7) ? $v7 : 'gone'; }
function unset_one_side($q7) { $v7 = 1; if ($q7) { unset($v7); } else { $v7 .= 0; } return empty($v7) ? 'none' : $v7; }
function unset_middle($q7) { $v7 = 1; if ($q7 == 0) { $v7 = 2; } elseif ($q7 == 1) { unset($v7); } else { $v7 = 3; } if (empty($v7)) { return 'none'; } return $v7; }
function unset_in_choice($q7) { $v7 = 1; $w7 = $q7 ? eval('unset($v7); return 5;') : ($v7 = 6); $q7 && eval('unset($w7);'); return (empty($v7) ? 'none' : $v7) . (empty($w7) ? 'none' : $w7); }
echo unset_one_side(1), unset_one_side(0), unset_middle(0), unset_middle(1), unset_middle(2), unset_in_choice(0), unset_in_choice(1), "\n";
function unset_in_loop($q7) { $v7 = 'a'; $r7 = ''; for ($i7 = 0; $i7 < 6; ++$i7) { $r7 .= $v7 ?? '-'; if ($i7 % 2 == $q7) { unset($v7); } else { $v7 = $i7; } } return $r7; }
function read_after($q7) { $v7 = 5; while ($q7 > 0) { --$q7; echo $v7; unset($v7); } return $v7 + 1; }
function break_away($q7) { $v7 = 1.5; while ($q7 < 2) { if ($q7) { unset($v7); } ++$q7; } return (int) $v7; }
function unset_counter() { for ($i7 = 0; $i7 < 5; ++$i7) { if ($i7 == 3) { unset($i7); } if (isset($i7)) { echo $i7; } else { $i7 = 4; } } return $i7; }
function unset_text() { $t7 = 'some long text here, over twenty two bytes'; $u7 = $t7; unset($t7); $u7 .= '!'; return $u7; }
function unset_parameter($p7) { unset($p7); $p7 = $p7 ?? 'again'; return $p7; }
function unset_by_name($n7) { $one7 = 1; $two7 = 2; unset($$n7); return ($one7 ?? 'none') . ($two7 ?? 'none'); }
function unset_by_eval($c7) { $one7 = 1; $two7 = 'two'; eval($c7); return ($one7 ?? 'none') . ($two7 ?? 'none'); }
function unset_sum($q7) { $s7 = 0; for ($i7 = 0; $i7 < 100; $i7++) { if ($i7 % 3 == 0) { $g7 = $i7; } if (isset($g7)) { $s7 += $g7; } if (empty($g7)) { $s7++; } unset($g7); } return $s7; }
echo unset_in_branch(0), unset_in_branch(1), ' ', unset_in_loop(0), ' ', unset_in_loop(1), "\n";
echo read_after(0), read_after(2), "\n", break_away(1), break_away(0), ' ', unset_counter(), ' ', unset_text(), unset_parameter(1), "\n";
echo unset_by_name('one7'), unset_by_name('two7'), unset_by_name('three7'), unset_by_name('n7'), ' ';
echo unset_by_eval('unset($one7);'), unset_by_eval('unset($two7); $two7 = 3;'), unset_by_eval('$x = "two7"; unset($$x);'), unset_by_eval('if ($one7) { unset($one7, $two7); }'), ' ', unset_sum(1), "\n";
$a7 = 1; $b7 = 2; $a7 && unset_in_branch(1); unset($a7, $b7, $never7); echo isset($a7, $b7) ? 1 : 2; $b7 = 3; echo isset($b7, $a7) ? 1 : 2, $b7, $a7, "\n";
for ($i7 = 0; $i7 < 3; ++$i7) { if (isset($k7)) { echo 'kept', $k7; unset($k7); } else { $k7 = $i7; } } unset($i7); echo $i7 ?? 'no counter', "\n";
$x7 = 3; $y7 = (unset_in_branch(1) === 'gone') ? $x7 : 0; unset($x7); ++$x7; $x7 .= 'z'; echo $x7, $y7; unset($y7); $y7 += 2; echo $y7, "\n";
echo (int) '12abc', (int) ' 7 ', (float) '1e3', (bool) '0.0' ? 't' : 'f', (string) 0.1 . (string) 1e100, (int) -1.9, (int) (0.1 + 0.7) * 10, (int) ((0.1 + 0.7) * 10), -(int) '5' ** 2, "\n";
while ($w7 = (int) ($w7 ?? 5) - 1) { echo $w7; } echo $w7, "\n";
echo "\n";
echo "-- variables\n";
echo isset($a) ? 1 : 2, isset($a,$b) ? 1 : 2, empty($a) ? 1 : 2, isset($$n) ? 1 : 2, empty($$n) ? 1 : 2;
$a=null; echo isset($a) ? 1 : 2; $a=0; echo isset($a)?1:2, empty($a)?1:2, isset($a,)?1:2, isset($a,$zz,$a)?1:2;
echo empty("0")?1:2, empty(1+0)?1:2, empty(f())?1:2, isset("abc"[0])?1:2, isset(f()[1])?1:2, isset((f())[5])?1:2, isset(g()[1])?1:2;
function f(){return "";} function g(){ return "xy"; }
$t='abc'; echo isset($t[$u]) ? 1:2, empty($t[$u])?1:2; echo empty(NAN)?1:2;
$s = isset($t) . "y" . (string)isset($t) . -empty($u); echo $s;
$x = isset($t) && !empty($t) || isset($q); echo $x; $y = !isset($t); echo $y === false ? 'F':'T';
echo isset($t) xor isset($q); echo (bool)NAN, !(bool)"a", (int)!1; if ((bool)NAN) { echo 'n'; } while (!empty($t)) { echo $t; $t = ''; }
echo isset(${'t'}) ? 1:2, isset(${'qq'}) ? 1:2; $n='t'; echo isset($$n)?1:2, isset($$n[0])?1:2, empty($$n)?1:2;
isset($a); empty($a); isset($t[$u2]);
echo isset(($a))?1:2, isset(($a)[0])?1:2, empty(($t))?1:2, empty($w = 5) ? 1 : 2, $w;
echo "\n";
echo "-- unset\n";
$a=1;$b="two long string more than twenty-two bytes"; unset($a,$b); echo $a; unset($a); unset($zz,); $n="q"; $q=5; unset($$n); echo $q; unset(${"a"."b"});
$a="x"; unset($a); $a .= "b"; echo $a; unset($a); $a++; echo $a; unset($a); $a ??= 4; echo $a; unset($a); $a += 2; echo $a, "\n";
for($i=0;$i<3;$i++){ echo $i; if ($i==1 && !isset($d)) { unset($i); $d=1; } } echo $i, "\n";
function unset_first($a){ unset($a); echo isset($a)?1:2; return func_get_arg(0).func_num_args(); } echo unset_first(5); function unset_shown($a,$b){ unset($a); echo $b,$a; } unset_shown(1,2);
function unset_cast($a){ unset($a); $c = (string)$a . 'x'; return $c; } echo unset_cast('m');
eval('unset($z);'); $z=1; eval('unset($z); $made = 4;'); echo isset($z)?1:2, $z, $made; eval('unset($made, $$n);'); echo $made ?? 'gone';
$nn='dyn'; $$nn = 7; echo $$nn; unset($$nn); echo $$nn ?? 'no'; $$nn = 8; echo $$nn; unset($$nn); echo $$nn;
$i = 0; while ($i < 3) { $k = $i; echo $k; if ($i == 1) { unset($k); } echo $k; $i++; }
if ($i == 3) { unset($i); } else { $i = 1; } echo "[$i]";
$this_name='this'; unset($$this_name); echo isset($$this_name) ? 1 : 2, isset($this) ? 1:2, empty($this);
$v = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'; $w = $v; unset($v); echo $w, $v; unset($w); echo (string)$w;
echo "\n";
