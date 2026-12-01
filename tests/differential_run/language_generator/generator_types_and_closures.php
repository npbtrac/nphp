<?php
function f(): Generator { yield 1; return 5; }
function g(): iterable { yield 1; }
function h(): Traversable { $x = yield; return; }
$f = f(); foreach ($f as $v) echo $v; echo $f->getReturn(), "\n";
$c = function () { yield 1; yield 2; };
foreach ($c() as $v) echo $v;
$a = fn() => yield 3;
foreach ($a() as $v) echo $v;
echo "\n";
function inf() { $i = 0; while (true) yield $i++; }
foreach (inf() as $v) { if ($v > 3) break; echo $v; }
echo "\n";
function withKeys() { $data = yield; while ($data !== null) { $data = yield strtoupper_ok($data); } }
function strtoupper_ok($s) { return "<$s>"; }
$w = withKeys(); $w->current(); var_dump($w->send("a"), $w->send("b"));
$gen = (function () { try { yield 1; } finally { echo "gen destroyed\n"; } })();
foreach ($gen as $v) { echo "loop $v\n"; break; }
$gen = null;
echo "end\n";
