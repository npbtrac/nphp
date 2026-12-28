<?php
// `global` and `$GLOBALS` given another reference, by code from `eval` and
// by functions it calls, while another scope uses the variable.
$ga = 'G'; $gc = 'C'; $gd = 'D';
function t() { global $ga; $GLOBALS['ga'] = &$d; return $ga; }
function u() { global $gc; eval('$GLOBALS["gc"] = &$d;'); return $gc; }
function v() { global $gd; w(); return $gd; }
function w() { eval('unset($GLOBALS["gd"]);'); }
function x() { global $gd; z(); return $gd; }
function z() { eval('$GLOBALS["gd"] = &$d;'); }
echo t(), "|", $ga ?? 'null', "\n";
echo u(), "|", $gc ?? 'null', "\n";
echo v(), "|", $gd ?? 'null', "\n";
$gd = 'D2'; echo x(), "|", $gd ?? 'null', "\n";
$ga = 'A2'; foreach ([1, 2] as $GLOBALS['ga']) { t(); }
$y = 2;
function change_name() { eval('global $y; echo $y; $y = 3; echo $y;'); }
function change_item() { eval('$y = &$GLOBALS["y"]; echo $y; $y = 4; echo $y;'); }
change_name(); echo $y, "\n"; change_item(); echo $y, "\n";
function share_first() { eval('$GLOBALS["second"] = &$GLOBALS["first"]; $GLOBALS["second"] = 5;'); }
eval('$first = 1; $second = 2; share_first(); echo $first, $second; $first = 7; echo $second; $second .= "x"; echo $first, "\n";');
// `static` of `eval` itself is new each time it runs.
foreach ([1, 5, 6] as $turn) {
    echo $e ?? 'none';
    eval('static $e = 1; echo $e; echo $GLOBALS["e"]; $e++; echo $e;');
    echo $e, "\n";
}
foreach ([1, 2, 3] as $turn) {
    eval('eval(\'$r = &$shared; static $n = 1; echo $n++; $r = $n;\');');
    echo $n, $r, $shared, "\n";
}
// `.=` reads its right side first when either is a reference.
function join_missing() { $z = &$left; unset($z); $left .= $right; echo $left, "\n"; }
join_missing();
eval('$u = &$v; $v .= $missing; $v .= $u . "t"; echo $u, "\n";');
