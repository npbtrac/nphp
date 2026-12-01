<?php
function double($x) { return $x * 2; }
$r = 5 |> double(...) |> (fn($x) => $x + 1) |> 'double';
var_dump($r);
var_dump("abc" |> strrev_ok(...));
function strrev_ok($s) { return "<$s>"; }
class P { public function __construct(public readonly int $a = 1, public int $b = 2) {} public function withA($a) { return clone($this, ['a' => $a]); } }
$p = new P; $q = $p->withA(5); var_dump($p, $q);
$o = new stdClass; $o->x = 1; $c = clone($o, ['x' => 2, 'y' => 3]); var_dump($c);
try { clone($p, ['a' => 9]); } catch (Error $e) { echo $e->getMessage(), "\n"; }
#[\NoDiscard]
function important() { return 1; }
important();
(void) important();
$v = important();
#[\NoDiscard("use the result")]
function important2() { return 2; }
important2();
#[\Deprecated]
function old() {}
old();
#[\Deprecated("use new()", since: "1.0")]
function old2() {}
old2();
class K { #[\Deprecated] const X = 1; #[\Deprecated("no")] public function m() {} }
echo K::X, "\n"; (new K)->m();
function withDefault($cb = static function ($x) { return $x * 3; }) { return $cb(2); }
var_dump(withDefault());
class W { const F = static function () { return "closure in const"; }; const G = \strrev_ok(...); }
var_dump((W::F)(), (W::G)("x"));
