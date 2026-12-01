<?php
declare(strict_types=1);
function t($f) { try { $f(); } catch (Error $e) { echo $e::class, ": ", $e->getMessage(), " @", $e->getLine(), "\n"; } }
function fi(int $x) { var_dump($x); } function ff(float $x) { var_dump($x); } function fs(string $x): string { return 5; }
t(fn() => fi("5")); ff(5); t(fn() => fs("a")); t(fn() => fi(true));
class A { public int $i = 0; public float $f = 0.0; }
$a = new A; t(function() use ($a) { $a->i = "5"; }); $a->f = 3; var_dump($a->f);
