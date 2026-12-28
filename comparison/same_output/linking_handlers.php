<?php
// Loops whose conditions, and whose handler of errors, give variables
// references.
$a = 1; $b = 2; $k = 'a'; $total = 0;
function link_it($n) { global $$n, $keep; $keep = &$$n; $$n = (int) $$n + 10; return true; }
function on_error($level, $text) { echo '[', $text, ']'; link_it('a'); return true; }
function set_it() { set_error_handler('on_error'); return 1; }
function add_one($n) { global $$n; $$n++; return $$n; }
for ($i = 0; $i < 6; $i++) {
  $total += $a; if ($i == 2) set_error_handler('on_error');
  $c = $a + ($i > 2 ? $missing : 0) + $a; echo $a, $c, ' '; $keep = 5; echo $a, $total, "\n";
}
restore_error_handler(); unset($keep);
$a = 1; $f = 'add_one';
for ($i = 0; $i < 6; $i++) { $total += $i; if ($f($i % 2 ? 'total' : 'a') > 3) { $b += $a; $r = &$total; $r++; } elseif (add_one('b') > 4) { $b--; } else { $b .= $i; $b = (int) $b % 100; } echo $a, ' ', $b, ' ', $total, "\n"; unset($r); }
$i = 0; while (add_one('i') < 8) { $x = $i * 2; $total += $x; if ($i == 4) continue; if ($i == 6) break; echo $x, $total, ' '; }
for ($i = 0; link_it('i') && $i < 60; add_one('i')) { $total -= $i; echo $i, ' ', $total, ';'; }
$i = 0; do { $total += $i; $i++; echo $total, ' '; } while ($f('i') < 9); echo "\n";
unset($keep); $u = 'set_it';
for ($i = 0; $i < 4; $i++) { $d = $a . ($i == 1 ? $u() : '') . $nothing . $a; echo $d, ' ', $a; $a -= 2; echo $a, "\n"; }
for ($i = 0; $i < 3; $i++) { $a = $i; $s = $nothing2 . $a; echo $s, $a, "\n"; }
restore_error_handler();
for ($i = 0; $i < 3; $i++) { $a = $i; call_user_func('set_error_handler', fn($l, $t) => link_it('i') && print($t . '!')); $s = $a . $nothing3 . $i; $a++; echo $s, $a, $i, "\n"; restore_error_handler(); }
function in_function($f) { $q = 0; for ($i = 0; $i < 3; $i++) { $n = $i ? 'q' : 'z'; $l = &$$n; $l = $i; if ($f('b') > 2) $q += 2; echo $q, $none ?? '-', $l; unset($l); } } in_function('add_one');
echo $a, $b, $total, "\n";
