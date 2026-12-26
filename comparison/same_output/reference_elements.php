<?php
// Elements that are references: how they are made, read, copied and removed.
function join_items($s, $l) { $o = ''; foreach ($l as $v) $o .= ($o === '' ? '' : $s) . ((array) $v === $v ? 'A' : $v); return $o; }
function show_list($name, $list) { $out = ''; foreach ($list as $k => $v) { if ((array) $v === $v) { $out .= "$k=>["; foreach ($v as $kk => $w) $out .= (array) $w === $w ? "$kk=>[..]," : "$kk=>$w,"; $out .= "],"; } else { $out .= $k . '=>' . ($v === null ? 'null' : $v) . ','; } } echo $name, ': ', $out, "\n"; }
$n = rand(5, 5);
$l = [1, 2, 3];
$r = &$l[1]; $r = $n; show_list('take', $l); echo $l[1], "\n";
$l[1]++; echo $r, "\n"; $l[1] .= 'x'; echo $r, "\n";
$c = $l; $r = 'shared'; show_list('copy', $c); $c[1] = 'viacopy'; show_list('orig', $l); echo $r, "\n";
unset($r); $c[1] = 'still'; show_list('orig', $l);
unset($c); $d = $l; $d[1] = 'alone'; show_list('orig', $l); show_list('d', $d);
$v = 'v'; $l[0] = &$v; $v = 'w'; show_list('store', $l); $l[] = &$v; $l['key'] = &$v; $v .= '!'; show_list('store2', $l);
unset($l[0]); show_list('unset', $l); echo $v, "\n"; $l['key'] = 9; echo $v, "\n";
$m = [&$v, 'a' => &$v, 5 => 1, &$l['key'], [&$v]]; $v = 10; show_list('lit', $m); show_list('l', $l);
$x = &$undef['a']['b'][]; $x = 7; show_list('made', $undef['a']); echo count($undef), "\n";
$y = &$l['missing']; show_list('missing', $l); $y = 1; show_list('missing', $l);
$l2 = [1, 2]; $l2[0] = &$l2[1]; $l2[1] = 'both'; show_list('self', $l2); $l2[0] = &$l2[0]; show_list('self', $l2);
$a = ($l2[1] = &$v); echo $a, $l2[0], $l2[1], "\n";
$t = ['x' => ['y' => 1]]; $z = &$t['x']; $z['q'] = 2; $z['y'] = 3; show_list('deep', $t); $z = 5; show_list('deep', $t);
$s = [&$v, &$v]; $s[0]++; echo $s[1], $v, "\n"; echo join_items(',', $s), "\n"; echo $s[0] === $s[1] ? 'same' : 'not', "\n";
$q = [3, 1, 2]; $p = &$q[0]; $u = [...$q]; $u[0] = 'spread'; echo $q[0], $p, "\n"; $w = [7, ...$q]; $p = 'P'; echo join_items(',', $w), join_items(',', $u), "\n";
$e = $q + [9, 9, 9, 9]; $p = 'E'; echo join_items(',', $e), "\n";
echo join_pairs(['k' => &$v]), "\n"; function join_pairs($a) { return join_items('|', $a); }
$k = 'dyn'; $o = []; $rr = &$o[$k]; $rr = [1]; $rr[] = 2; echo count($o['dyn']), "\n";
$i = [1,2,3]; $ii = &$i[2]; $i[] = 4; $i[] = 5; $ii = 'three'; echo join_items(',', $i), "\n"; unset($i[1]); echo join_items(',', $i), "\n";
$last = &$i[4]; $last = 'l'; unset($last); echo isset($i[4]), isset($i[9]) ? 'y' : 'n', empty($i[2]) ? 'y' : 'n', $i[7] ?? 'def', $i[2] ?? 'def', "\n";
$num = [1, 2, 3]; $nr = &$num[0]; $sum = 0; for ($j = 0; $j < 3; $j++) { $sum += $num[$j]; $num[$j] = $j * 2; } echo $sum, $nr, join_items(',', $num), "\n";
foreach ($num as $kk => $vv) { echo $kk, $vv, ' '; } echo "\n";
