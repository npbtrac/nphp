<?php
// Loops whose variables become references in the middle of a turn.
// exits from the middle of loops
$i = 0; $a = 1; $b = 2; $names = ['x', 'a', 'y', 'b', 'k', 'n', 'names', 'a'];
for ($k = 0; $k < 8; $k++) { $n = $names[$k] ?? 'zz'; $c = &$$n; echo $k, $n, gettype_of_a($c), ' '; $c = $k . 'v'; unset($c); echo is_array_like_a($names), $a, $b, "\n"; if ($k > 20) break; }
function gettype_of_a($v) { return $v === null ? 'null' : 'val'; }
function is_array_like_a($v) { return $v === (array) $v ? 'arr' : 'scalar'; }
echo $a, $b, $x, $y, $k, "\n";
$words = ['p', 'q', 'word', 'r', 'total'];
$total = 0;
foreach ($words as $index => $word) { $total += $index; $r = &$$word; echo $index, $word, '|', $total, "\n"; $r = 100 + $index; $total++; }
echo $total, $word, $index, $p, $q, "\n"; unset($r);
foreach ([1, 2, 3] as $one) { foreach (['m', 'one', 'two', 'o'] as $two) { if ($two === 'm') continue; $z = &$$two; $z .= '.'; echo $one, $two, ' '; unset($z); if ($two === 'two') break; } echo $one, "|\n"; }
echo $one, $two, $m ?? 'none', "\n";
function link_it_a($name, $v) { global $$name; $$name = $v; return $v; }
$g = 5; $sum = 0;
for ($i = 0; $i < 5; $i++) { $sum += $i; link_it_a($i == 3 ? 'sum' : 'other', 50); $sum += 1; echo $sum, ' '; }
echo $sum, $other, $i, "\n";
$w = 0; while ($w < 4) { $w++; if ($w == 2) { echo link_it_a('w', 3), $w, ' '; } else { $q2 = $w; } echo $w, ' '; }
echo $w, $q2, "\n";
$d = 0; do { $d++; switch ($d) { case 1: echo 'one'; break; case 2: link_it_a('d', 7); echo $d; break; default: echo 'def'; } } while ($d < 9); echo $d, "\n";
function local_loop_a($list) { $s = 0; $t = 't'; foreach ($list as $key => $item) { $s += strlen_of_a($item); $l = &$$item; $l = $l . '+' . $key; echo $s, $t, '-'; } echo "\n"; return $s . $t . $l; }
function strlen_of_a($v) { return $v === 't' ? 1 : 2; }
echo local_loop_a(['u', 't', 'uu', 's', 'item', 'list', 'key']), "\n"; echo local_loop_a(['u', 'uu', 't']), "\n";
for ($i = 0; $i < 3; $i++) { for ($j = 0; $j < 3; $j++) { $nm = $j == 1 && $i == 1 ? 'j' : 'jj'; $ref = &$$nm; $ref = $j; unset($ref); echo $i, $j, ' '; } } echo $i, $j, $jj, "\n";
echo $undefined_one ?? 'u', "\n";
for ($i = 0; $i < 3; $i++) { echo $late, 'L'; $v = 'late'; $e = &$$v; $e = $i; unset($e); }
echo "\n";
foreach ($names as &$byref) { $cc = &$$words[0]; $byref = $byref; } unset($byref);
$arr = [1, 2, 3]; foreach ($arr as $q3) { $nn = 'arr'; $h = &$$nn; $h[] = $q3; unset($h); } echo count($arr), $q3, "\n";
foreach ($arr as $q3) { $arr[] = $q3; if (count($arr) > 20) break; link_it_a('q3', 9); echo $q3; } echo count($arr), "\n";
function num_b($v) { return (int) $v % 1000; }
$m = 'b'; $list = [1, 2];
foreach ($list as &$$m) { $list[0] = &$x1; }
$c = &$$m;
for ($i = 0; $i < 5; $i++) {
    foreach ($list as $a) { $c = num_b($c) + 4; }
}
echo $a;
function show_c($v) { if ($v === (array) $v) { echo '['; foreach ($v as $k => $i) { echo $k, '='; show_c($i); } echo ']'; } else { echo $v === null ? 'null' : ($v === true ? 'T' : ($v === false ? 'F' : $v)), ','; } }
function num_c($v) { return (int) $v % 1000; }
function bump_c(&$p) { $p = num_c($p) + 1; return $p; }
function word_it_c(&$p, $q = 'w') { $p = num_c($p) . $q; }
function plain_c($p) { return num_c($p) + 2; }
function &give_c($g) { global $$g; return $$g; }
function link_it_c($g, $v) { global $$g; $$g = $v; }
function swap_c($g, $h) { global $$g, $$h; $t = $$g; $$g = $$h; $$h = $t; }
function sum_it_c($g, $most) { global $$g; $$g = num_c($$g); for ($i = 0; $i < $most; $i++) { $$g += $i; } }
function take_ref_c($k) { $r = &$GLOBALS[$k]; $r = num_c($r) + 7; }

$n = 'a'; $m = 'b'; $list = [1, 2, 'k' => 3];
$a = 'x';
bump_c($list['k']);
$b = num_c($b) + 4;
foreach ($list as &$$m) { $list[0] = &$x1; }
$k = num_c($b); $k++; $a = $k;
$a = &$list['k'];
$list = [null, &$a, 'k' => (num_c((${'x' . rand(1, 1)} ?? 'x')) * num_c($b))]; show_c($list);
$GLOBALS['c'] = &$$m;
for ($i = 0; $i < 5; $i++) {
    foreach ($list as $a) { $c = num_c($c) + 4; }
    $m = 'y' . 1;
    $k = num_c($x1); $k++; $$n = $k;
    echo ' '; show_c($x1);
    bump_c($GLOBALS[$m]);
}
show_c($a ?? '-');
show_c($b ?? '-');
show_c($c ?? '-');
show_c($x1 ?? '-');
show_c($x2 ?? '-'); show_c($y1 ?? '-'); show_c($list);
