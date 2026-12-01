<?php
function t($f) { try { $f(); } catch (TypeError $e) { echo $e::class, ": ", $e->getMessage(), " @", $e->getLine(), "\n"; } }
function fi(int $x) { var_dump($x); }
function ff(float $x) { var_dump($x); }
function fs(string $x) { var_dump($x); }
function fb(bool $x) { var_dump($x); }
function fu(int|float $x) { var_dump($x); }
function fu2(int|string $x) { var_dump($x); }
function fu3(bool|int $x) { var_dump($x); }
function fn1(?int $x) { var_dump($x); }
foreach (['5', '5.5', '5 apples', 'abc', 1.5, 1.0, true, null, 1e20, '1e3', ' 5', '5 ', [], NAN] as $v) {
  echo "-- "; var_dump($v);
  t(fn() => fi($v)); t(fn() => ff($v)); t(fn() => fs($v)); t(fn() => fb($v)); t(fn() => fu($v)); t(fn() => fu2($v)); t(fn() => fu3($v));
}
t(fn() => fn1(null));
function r1(): int { return "5"; } var_dump(r1());
function r2(): int { return "x"; } t('r2');
function r3(): ?int { } t('r3');
function r4(): void { return; } var_dump(r4());
function r5(): never { } t('r5');

function r7(int|string|null|A|bool|float|callable|array $a) {}
function r8(?A $a) {} function r9(A&B $a) {} function r10((A&B)|null $a) {} function r11(iterable $x) {} function r12(int|null $x) {} function r13(false $x) {} function r14(mixed $x){}
foreach (['r7','r8','r9','r10','r11','r12','r13','r14'] as $f) t(fn() => $f(new stdClass));
