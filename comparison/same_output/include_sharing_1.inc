<?php
// The functions of include_sharing.php.
function put(&$v, $k = 1) { $v = $k + 1; return $k; }
function &pick(array &$l, $i) { return $l[$i]; }
function all(&...$r) { foreach ($r as $i => &$v) { $v = $i + 10; } }
function plain($a, $b = 2) { return $a + $b; }
function mix($a, &$b, ...$c) { $b = $a + count($c); }
