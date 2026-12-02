<?php
function g() { yield 1; yield 2; yield 'k' => 3; }
function f($a, $b, $k = 0) { var_dump(func_get_args(), $k); }
f(...g());
var_dump([...g(), ...(function () { yield 5; yield 'x' => 6; })()]);
function r(&$a) { $a = 9; }
function r2(&$a, $b, $c) {}
r2(...g2());
function g2() { yield 1; yield 2; yield 3; }
class C { function m(&$x) {} }
(new C)->m(...g2());
function h() { yield 1.5 => 1; }
try { var_dump([...h()]); } catch (Error $e) { echo $e->getMessage(), "\n"; }
try { f(...h()); } catch (Error $e) { echo $e->getMessage(), "\n"; }
function n() { yield 'a' => 1; yield 2; }
try { f(...n()); } catch (Error $e) { echo $e->getMessage(), "\n"; }
class Cnt implements Countable { function count(): int { return 3; } }
var_dump(count(new Cnt), count(new Cnt, COUNT_RECURSIVE));
class Cnt2 implements Countable { function count(): int { return "7"; } }
