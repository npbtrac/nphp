<?php
// calls of values beside functions with a parameter by reference
function add_into(&$total, $size) { $total += $size; return $total; }
function set_word(&$word) { $word = 'set'; }
function plain($a, $b = 1) { return $a . '/' . $b; }
function choose($k) { return $k ? function (&$x) { $x .= '+'; return $x; } : fn($x) => $x . '-'; }
function choose_plain($k) { return $k ? fn($x) => $x . '*' : fn($x) => $x . '-'; }
$n = 5; $m = 6; $t = 0;
$add = function ($s) use ($n) { return $s + $n; };
$ref = function (&$s) { $s = $s * 2; return $s; };
$byname = 'add_into'; $byname2 = 'ADD_INTO'; $first = add_into(...); $copy = $first;
echo $add($n), ' ', $ref($m), $m, ' ', $byname($t, $n), $t, $byname2($t, 1), $t, $first($t, 2), $t, $copy($t, 3), $t, "\n";
$some = rand(0, 1) ? 'plain' : plain(...); $u = 1; echo $some($u, 3), $u, "\n";
$mixed = rand(1, 1) ? 'set_word' : 'plain'; $w = 'w'; $mixed($w); echo $w, "\n";
foreach (['set_word', 'plain'] as $f) { $w = 'v'; $f($w); echo $w, ' '; } echo "\n";
[$l1, $l2] = ['set_word', 'plain']; $w = 'q'; $l1($w); echo $w, "\n";
$late = 'plain'; $late = 'set_word'; $w = 'r'; $late($w); echo $w, "\n";
$text = 'ab'; function a(&$z) { $z = 'by a'; } $w = 's'; $text[0]($w); echo $w, "\n";
$c1 = choose(1); $c0 = choose(0); $w = 'k'; echo $c1($w), $w, $c0($w), $w, choose(1)($w), $w, "\n";
$p1 = choose_plain(1); $w = 'k'; echo $p1($w), $w, choose_plain(0)($w), $w, "\n";
$handed = null; function hand($g) { $w = 'h'; $g($w); return $w; } echo hand('set_word'), hand('plain'), hand($ref), "\n";
$join = 'set' . '_word'; $w = 'j'; $join($w); echo $w, "\n";
$held = ['p' => plain(...), 'q' => $ref]; $z = 4; echo $held['p']($z), $z, $held['q']($z), $z, "\n";
$held['p'] = $ref; echo $held['p']($z), $z, "\n";
$fill = null; $fill ??= 'set_word'; $w = 'f'; $fill($w); echo $w, "\n";
$opt = 'set'; $opt .= '_word'; $w = 'o'; $opt($w); echo $w, "\n";
function change_it(&$v) { $v = 'set_word'; } $moved = 'plain'; change_it($moved); $w = 'c'; $moved($w); echo $w, "\n";
$taken = 'plain'; $other = &$taken; $other = 'set_word'; $w = 'x'; $taken($w); echo $w, "\n";
$g = 'plain'; function to_global() { global $g; $g = 'set_word'; } to_global(); $w = 'y'; $g($w); echo $w, "\n";
$in = $inner = 'set_word'; $w = 'i'; $in($w); echo $w, "\n";
if (rand(1, 1)) { function pick(&$x) { $x = 'one'; } } else { function pick($x) { } } $pn = 'pick'; $w = 'e'; $pn($w); echo $w, "\n";
