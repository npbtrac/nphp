<?php
// $GLOBALS (PHP 8.1+): a read-only copy of the global variables, and
// $GLOBALS[$name] reads and writes the global variable from any scope.
function listGlobalNames() { $GLOBALS['dyn'] = 5; var_dump(array_slice(array_keys($GLOBALS), 7)); }
$z = 1;
listGlobalNames();
$a0 = 2;
var_dump(array_slice(array_keys($GLOBALS), 7));
unset($GLOBALS['z']);
var_dump(isset($GLOBALS['z']), isset($GLOBALS['a0']), $GLOBALS['a0']);
foreach ($GLOBALS as &$v) {} echo "ok\n";
unset($v);
$x = 1; foreach ($GLOBALS as $k => &$v) { if ($k === "x") $v = 5; } var_dump($x);
unset($v);
function setByRef(&$a) { $a = 'set'; } setByRef($GLOBALS["q"]); var_dump(array_key_exists("q", $GLOBALS), $q);
function showValue($a) { var_dump($a); } showValue($GLOBALS["nothere"]); var_dump(isset($nothere));
showValue(a: $GLOBALS["x"]);
$GLOBALS["a"]["b"] = 1; var_dump($a); var_dump(isset($GLOBALS["a"]["b"]), $GLOBALS["a"]["b"] ?? 0);
var_dump(empty($GLOBALS), isset($GLOBALS));
function readMissing() { var_dump($GLOBALS["undefined"] ?? "d"); echo $GLOBALS["nope"]; } readMissing();
$fn = fn() => $GLOBALS["z"]; $z = 3; var_dump($fn());
$GLOBALS["xx"] ??= 4; var_dump($xx); list($GLOBALS["y"], $GLOBALS["w"]) = [1,2]; var_dump($y, $w);
$GLOBALS["k"] = 1; $r = &$GLOBALS["k"]; unset($GLOBALS["k"]); var_dump($r, isset($k));
var_dump($GLOBALS["GLOBALS"] ?? "none");
${1} = 42; var_dump($GLOBALS[1]);
$GLOBALS[1.5] = 2; var_dump(${"1.5"});
$ref = 1; $GLOBALS['zz'] =& $ref; $ref++; var_dump($zz);
$arr = [1, 2]; foreach ($arr as &$GLOBALS['loop']) {} $loop = 9; var_dump($arr);
class GlobalUser { function m() { $GLOBALS['fromMethod'] = __METHOD__; return $GLOBALS['x']; } }
var_dump((new GlobalUser)->m(), $fromMethod);
$c = function () { $GLOBALS['x'] += 10; unset($GLOBALS['y']); };
$c(); var_dump($x, isset($y));
function takeRef(&$ref) {}
try { takeRef($GLOBALS); } catch (Error $e) { echo $e->getMessage(), "\n"; }
function countUp() { $GLOBALS['cnt'] = 0; $GLOBALS['cnt']++; ++$GLOBALS['cnt']; $GLOBALS['cnt'] .= 'x'; return $GLOBALS['cnt']; }
var_dump(countUp());
var_dump("in string: $GLOBALS[x] {$GLOBALS['x']}");
$copy = $GLOBALS; $copy['x'] = 'changed'; var_dump($x);
var_dump(array_key_exists('x', $GLOBALS), array_key_exists('nothing', $GLOBALS));
function writeNested() { $GLOBALS['n']['deep'][] = 1; preg_match('/a(b)/', 'ab', $GLOBALS['matches']); }
writeNested(); var_dump($n, $matches);
set_error_handler(function () { unset($GLOBALS['undefinedHere']); });
$undefinedHere -= 1;
var_dump($undefinedHere);
