<?php
// An array that holds itself by reference, and the copies made of it
// (Zend/tests/bug69376.phpt).
$first = [1, 2]; $first[] = &$first; $held = $first; unset($first);
$copy = $held; $copy[] = 5; print_r($held); print_r($copy);
$copy[2][] = 7; print_r($held); print_r($copy);
$list = ['k' => 1]; $list['self'] = &$list; $a = $list; unset($list); $b = $a; $b['x'] = 1; $b['self'] = 'gone'; var_dump($a, $b);
$list = ['k' => 1]; $list['self'] = &$list; $a = $list; unset($list); $b = $a; unset($b['k']); $b['self'] = 'gone'; print_r($a); print_r($b);
$list = []; $list[] = &$list; $a = $list; unset($list); $a[] = 3; $a[0] = 4; print_r($a);
$list = []; $list[] = &$list; $a = $list; unset($list); foreach ($a as $k => &$v) { echo $k; $v = 9; } print_r($a);
function change($p) { $p[0] = 'changed'; return $p; }
$list = []; $list[0] = &$list; $a = $list; unset($list); $r = change($a); print_r($a); print_r($r);
$list = []; $list[0] = &$list; $a = $list; unset($list); $r = array_values($a); $r[0] = 1; print_r($a);
$list = []; $list[0] = &$list; $a = $list; unset($list); $r = [...$a]; $r[0] = 1; print_r($a);
$list = []; $list[0] = &$list; $a = $list; unset($list); $r = $a + [1, 2]; $r[0] = 1; print_r($a);
$list = []; $list[0] = &$list; $a = $list; unset($list); [$x] = $a; $x[0] = 1; print_r($a);
$list = []; $list[0] = &$list; $a = $list; $b = $a; unset($list); $b[0] = 3; print_r($a);print_r($b);
