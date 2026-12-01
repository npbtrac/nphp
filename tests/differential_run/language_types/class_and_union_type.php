<?php
function t($f) { try { $f(); } catch (Error $e) { echo $e::class, ": ", $e->getMessage(), "\n"; } }
class P { public function make(): static { return new static; } public function me(): self { return $this; } }
class C extends P { public function par(): parent { return new P; } public function bad(): parent { return new stdClass; } }
var_dump((new C)->make() instanceof C, (new C)->me() instanceof C);
t(fn() => (new C)->bad());
function it(iterable $i) { return 1; } t(fn() => it(5));
function obj(object $o): object { return $o; } var_dump(obj(new P) instanceof P); t(fn() => obj(1));
function cb(callable $c) { return $c(); } var_dump(cb(fn() => 3)); t(fn() => cb("nope_fn"));
function fl(float $f) { var_dump($f); } fl(3);
function mx(mixed $m): mixed { return $m; } var_dump(mx(null));
function nl(?P $p = null) { var_dump($p); } nl();
function un(int|string|null $v): string|int { return $v ?? "null"; } var_dump(un(null), un(4.0));
function tf(true $t, false $f) { var_dump($t, $f); } tf(true, false); t(fn() => tf(1, 0));
class H { public int $v = 0 { set(int $value) { $this->v = $value * 2; } } }
$h = new H; $h->v = "3"; var_dump($h->v);
interface I {} class J implements I {} function ij(I&Stringable $x) {} t(fn() => ij(new J));
abstract class Shape { abstract public function area(): float; } class Sq extends Shape { public function area(): float { return 4; } } var_dump((new Sq)->area());
