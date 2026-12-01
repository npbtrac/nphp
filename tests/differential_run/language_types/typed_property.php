<?php
function t($f) { try { $f(); } catch (Error $e) { echo $e::class, ": ", $e->getMessage(), " @", $e->getLine(), "\n"; } }
class A {
    public int $i;
    public ?string $s = null;
    public readonly int $r;
    public private(set) int $ps = 1;
    protected(set) string $pt = "x";
    public int|float $n = 0;
    public self $me;
    public function __construct() { $this->r = 5; }
    public function setR() { $this->r = 6; }
    public function f(
        int $a,
        string $b
    ): static { return $this; }
    public function g(): self { return new stdClass; }
}
class B extends A { function setPs() { $this->ps = 3; } function initR() { $this->r = 9; } }
$a = new A;
var_dump($a);
t(fn() => $a->i);
$a->i = "12"; var_dump($a->i);
t(function() use ($a) { $a->i = "x"; });
t(function() use ($a) { $a->i = 1.5; });
t(function() use ($a) { $a->s = []; });
t(fn() => $a->setR());
t(function() use ($a) { $a->r = 1; });
t(function() use ($a) { unset($a->r); });
t(function() use ($a) { $a->ps = 2; });
t(fn() => (new B)->setPs());
t(function() use ($a) { $a->pt = "y"; });
t(function() use ($a) { $a->me = new stdClass; });
t(fn() => $a->f(1, []));
t(fn() => $a->g());
unset($a->i); t(fn() => $a->i);
var_dump($a);
$a->n = "1.5"; var_dump($a->n);
$a->i = PHP_INT_MAX; t(function() use ($a) { $a->i++; });
t(function() { $b = new B; echo $b->r, "\n"; });

