<?php
// Chains of `.`: joined in few steps, but read, warned and worked out
// in PHP's order.
function shout($text) { echo "[", $text, "]"; return $text; }
$a = 'a'; $b = 2; $c = 1.5; $d = true; $e = false; $f = null; $n = 1e999 - 1e999;
$g = 'g';
echo $a . $b . $c . $d . $e . $f . "\n";
echo $a . '-' . $b . ':' . true . false . null . 1 . 2.5 . -0.0 . 1e25 . "\n";
echo $a . $b . $c . $a . $b . $c . $a . $b . $c . $a . $b . $c . "|\n";
echo 'x' . $missing . $a . $missing2 . "\n";
echo $a . $missing . $b . "\n";
echo $missing . $missing . "\n";
echo $c . $n . $a . "\n";
echo $n . $missing . "\n";
echo $missing . $n . $b . "\n";
echo $a . shout('s') . $b . shout('t') . "\n";
echo $g . ($g = "changed") . $g . "\n";
$s = 'start';
$s = $s . '-' . $b . '-' . $s;
echo $s, "\n";
$s = $b . $s . $s . $c;
echo $s, "\n";
$t = ($a . $b) . ($c . $d) . $e;
echo $t, "\n";
echo 'p' . ($b + 1) . 'q' . ($c * 2) . 'r' . ($b == 2) . "\n";
for ($i = 0; $i < 3; $i++) { $loop = 'n' . $i . ' ' . ($i / 2) . "\t" . $loop; }
echo $loop, "\n";
echo 0.1 + 0.2 . ' ' . 1/3 . ' ' . -1.5e-7 . ' ' . 123456789012345678 . "\n";
echo $a . $b . shout('third') . $c . "\n";
echo shout('first') . $missing . $a . "\n";
echo $n . shout('second') . $missing . "\n";
echo $a . ($b = 7) . $b . ($b = 8) . $b . "\n";
$u = 'u';
echo $u . $u . $u . $u . $u . $u . $u . $u . $u . $u . $u . $u . $u . $u . $u . $u . $u . $u . "\n";
echo $c . 'a' . 'b' . 3 . 4.5 . true . $c . null . false . 'end' . "\n";
echo $missing3 . $n . $missing4 . $n . "\n";
