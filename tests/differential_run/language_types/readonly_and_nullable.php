<?php
function t($f) { try { $f(); } catch (Error $e) { echo $e::class, ": ", $e->getMessage(), " @", $e->getLine(), "\n"; } }
class A { public readonly int $r; public readonly array $arr; function __construct() { $this->arr = [1]; }
  function __clone() { $this->r = 10; } function addArr() { $this->arr[] = 2; } }
class B extends A { function initR() { $this->r = 9; } }
$b = new B; $b->initR(); var_dump($b->r);
t(function() { $a = new A; $a->r = 1; });
t(function() { $a = new A; $a->addArr(); });
t(function() { $a = new A; $a->arr[] = 5; });
t(function() { $a = new A; $r = &$a->arr; });

$c = clone $b; var_dump($c->r);
function d(int $x = null) { var_dump($x); }
d();
function e(): int { return 1.0; } var_dump(e());
function g(?int $a, int ...$rest) { var_dump($rest); }
t(fn() => g(1, 2, "x"));
function h(int &$r) { $r = "str"; }
$v = "5"; h($v); var_dump($v);
t(function() { $v = "abc"; h($v); });
$f = function (int $x): string { return $x; }; var_dump($f(3));
$g = fn(int $x): int => $x * 2; t(fn() => $g("z"));
class P { public function __construct(public readonly int $id = 0, protected(set) ?string $name = null) {} }
$p = new P(3, "n"); var_dump($p->id, $p->name);
t(function() { $p = new P; $p->id = 2; });
class Q { public int $i = 0; } t(function() { $q = new Q; $q->i = false; }); t(function() { $q = new Q; $q->i = null; });
