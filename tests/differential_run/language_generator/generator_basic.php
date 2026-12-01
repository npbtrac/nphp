<?php
function gen() { echo "start\n"; $x = yield 1; echo "got $x\n"; yield 'k' => 2; yield 3; return 99; }
$g = gen();
var_dump($g instanceof Traversable, $g instanceof Iterator);
var_dump($g);
foreach ($g as $k => $v) { echo "$k => $v\n"; }
var_dump($g->getReturn());
$g = gen();
var_dump($g->current());
var_dump($g->send("hello"));
var_dump($g->key());
$g->next(); var_dump($g->key(), $g->current(), $g->valid());
$g->next(); var_dump($g->valid(), $g->current(), $g->getReturn());
function counter() { $i = 0; while (true) { $cmd = yield $i++; if ($cmd === 'stop') return "stopped at $i"; } }
$c = counter(); foreach ($c as $v) { if ($v == 3) $c->send('stop'); } var_dump($c->getReturn());
function inner() { yield 1; yield 2; return "inner done"; }
function outer() { $r = yield from inner(); echo "inner returned $r\n"; yield from [10 => 'a', 11 => 'b']; yield 3; }
foreach (outer() as $k => $v) echo "$k=$v\n";
function thrower() { try { yield 1; } catch (Exception $e) { echo "caught in gen: ", $e->getMessage(), "\n"; yield 2; } finally { echo "gen finally\n"; } }
$t = thrower(); $t->current(); var_dump($t->throw(new Exception("into")));
$t->next(); var_dump($t->valid());
$g = gen(); foreach ($g as $v) {} try { foreach ($g as $v) {} } catch (Exception $e) { echo $e::class, ": ", $e->getMessage(), "\n"; }
$g = gen(); $g->current(); $g->next(); try { $g->rewind(); } catch (Exception $e) { echo $e->getMessage(), "\n"; }
function keys() { yield 5 => 'a'; yield 'b'; yield 'x' => 'c'; yield 'd'; }
foreach (keys() as $k => $v) echo "$k:$v ";
echo "\n";
$lazy = (function () { echo "never\n"; yield; })();
echo "created\n";
function early() { try { yield 1; yield 2; } finally { echo "cleanup\n"; } }
$e = early(); $e->current(); unset($e); echo "after unset\n";
function genex() { yield 1; throw new LogicException("in gen"); }
try { foreach (genex() as $v) echo $v, "\n"; } catch (LogicException $e) { echo "outer caught ", $e->getMessage(), "\n"; echo $e->getTraceAsString(), "\n"; }
