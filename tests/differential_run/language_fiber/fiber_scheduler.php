<?php
// A tiny scheduler.
$tasks = [];
foreach (['a', 'b', 'c'] as $name) {
    $tasks[] = new Fiber(function () use ($name) {
        for ($i = 0; $i < 3; $i++) { echo "$name$i "; Fiber::suspend(); }
        return strtoupper_ok($name);
    });
}
function strtoupper_ok($s) { return "<$s>"; }
foreach ($tasks as $t) $t->start();
while ($tasks) {
    foreach ($tasks as $k => $t) {
        if ($t->isTerminated()) { echo "[", $t->getReturn(), "] "; unset($tasks[$k]); continue; }
        $t->resume();
    }
}
echo "\n";
$f = new Fiber(function () { throw new RuntimeException("boom"); });
try { $f->start(); } catch (RuntimeException $e) { echo $e->getTraceAsString(), "\n"; }
var_dump((new Fiber(fn() => 1))->isStarted());
$f = new Fiber(function (...$args) { return array_sum_ok($args); });
function array_sum_ok($a) { $s = 0; foreach ($a as $v) $s += $v; return $s; }
$f->start(1, 2, 3); var_dump($f->getReturn());
