<?php
// Arrays that hold themselves through a reference.
function join_items($s, $l) { $o = ''; foreach ($l as $v) { $o .= ($o === '' ? '' : $s) . $v; } return $o; }
$a = [1]; $a[1] = &$a; echo count($a), count($a[1]), count($a[1][1]), "\n"; echo count($a, 1), "\n";
$a = [1, 2]; $a[1] = &$a; $b = $a; $b[0] = 5; echo $a[0], $b[1][0], count($b), "\n"; echo count($b, 1), "\n";
$a = [1]; $a['x'] = [2, &$a]; echo count($a, 1), "\n"; unset($a['x']); echo count($a, 1), "\n";
$a = [1]; $a[1] = &$a; echo $a == $a ? 'same' : 'not', "\n";
$a = [1]; $a[1] = &$a; $b = $a; echo $a === $b ? 'same' : 'not', "\n";
$a = [1]; $a[1] = &$a; foreach ($a as $k => $v) { echo $k; } echo "\n"; foreach ($a as $k => &$v) { echo $k; if ($k == 1) { break; } } echo "\n";
$a = [1]; $a[1] = &$a; echo $a; echo "\n"; $a = 1; echo $a, "\n";
$a = [1]; $a[] = &$a; $a[] = &$a; $a[1][] = 7; echo join_items(',', [count($a), $a[3]]), "\n"; $a = null;
$x = [3]; $l = [&$x, &$x]; echo count($l, 1), "\n"; echo $l == [[3], [3]] ? 'eq' : 'ne', "\n";
$a = []; $a['s'] = &$a; $a['s']['s']['n'] = 4; echo $a['n'], count($a), "\n"; if ($a) { echo "t\n"; } $c = (array) $a; echo count($c + [9, 9]), "\n"; function read_inner($a) { return $a['s']['s']['n']; } echo read_inner($a), "\n"; echo read_inner([...$a]), "\n";

$a = []; $a['s'] = &$a; $a['n'] = 4; echo count($a), count($a['s']), "\n";
$a = []; $a['s'] = &$a; $a['s']['n'] = 4; echo count($a), count($a['s']), "\n";
$a = []; $a['s'] = &$a; $a['s']['s']['n'] = 4; echo count($a), count($a['s']), "\n";
$a = []; $a[] = &$a; $a[0]['n'] = 4; echo count($a), count($a[0]), "\n";
$a = []; $a[0] = &$a; $a[0][0]['n'] = 4; echo count($a), count($a[0]), "\n";
$a = []; $a['q'] = []; $a['q']['s'] = &$a; $a['q']['s']['n'] = 4; echo count($a), "\n"; $a['q']['s']['q']['m'] = 4; echo count($a['q']), "\n";
$a = []; $a['s'] = &$a; $a['s'] = 5; echo $a, "\n";
$a = []; $a[0] = &$a; $a[0][0][0] = 'x'; echo $a, "\n"; $a = []; $a['k'] = &$a; $a['k']['k'] .= 'x'; echo $a, "\n";
$a = [1]; $a[1] = &$a; $b = $a; $a[1][1][] = 5; echo count($a), count($b), count($b[1]), "\n"; unset($a[1][1][0]); echo count($a), count($b), "\n"; unset($a[1][1]); echo count($a), count($b), "\n";
$a = [1]; $a[1] = &$a; $a[1] = [3, 4, 5]; echo count($a), "\n"; $a[1] = &$a; $a[1][] = $a; echo count($a), count($a[3]), "\n"; unset($a[1]); echo count($a), "\n";
$r = &$u; $r['x'] = 1; $u['x']++; $u['y'] ??= 3; $u['z'][] = $u; echo count($u), $u['x'], count($r['z'][0]), "\n"; $w = &$un; $w['q'] .= 'a'; unset($un2['a']); $z2 = &$un2; unset($un2['a']['b']); echo $un2 === null ? 'null' : 'other', "\n";
$t = 'abc'; $s = &$t; $s[1] = 'X'; echo $t, "\n"; $s = ''; $s2 = &$s; $n = null; $m = &$n; $m[] = 4; echo count($n), "\n"; $n[$n[0]] = $n[0] = 7; echo count($m), "\n";
