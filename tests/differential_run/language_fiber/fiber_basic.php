<?php
$fiber = new Fiber(function (string $x): string {
    echo "start $x\n";
    $y = Fiber::suspend('first');
    echo "resumed with $y\n";
    $z = deep();
    echo "deep gave $z\n";
    return "done";
});
function deep() { $w = Fiber::suspend('from deep'); return "w=$w"; }
var_dump($fiber->isStarted());
$v = $fiber->start('A'); var_dump($v, $fiber->isSuspended(), $fiber->isRunning());
$v = $fiber->resume('B'); var_dump($v);
$v = $fiber->resume('C'); var_dump($v, $fiber->isTerminated(), $fiber->getReturn());
try { $fiber->resume(); } catch (FiberError $e) { echo get_class_ok($e), ": ", $e->getMessage(), "\n"; }
function get_class_ok($e) { return $e::class; }
try { Fiber::suspend(1); } catch (FiberError $e) { echo $e->getMessage(), "\n"; }
$f2 = new Fiber(function () { try { Fiber::suspend(); } catch (Exception $e) { echo "caught in fiber: ", $e->getMessage(), "\n"; } return 5; });
$f2->start(); $f2->throw(new Exception("thrown in")); var_dump($f2->getReturn());
$f3 = new Fiber(function () { throw new LogicException("escapes"); });
try { $f3->start(); } catch (LogicException $e) { echo "outer caught ", $e->getMessage(), "\n"; }
try { $f3->getReturn(); } catch (FiberError $e) { echo $e->getMessage(), "\n"; }
$f4 = new Fiber(fn() => 1);
try { $f4->getReturn(); } catch (FiberError $e) { echo $e->getMessage(), "\n"; }
try { $f4->resume(); } catch (FiberError $e) { echo $e->getMessage(), "\n"; }
$f4->start(); try { $f4->start(); } catch (FiberError $e) { echo $e->getMessage(), "\n"; }
$f5 = new Fiber(function () { try { echo "in f5\n"; Fiber::suspend(); echo "never\n"; } finally { echo "f5 finally\n"; } });
$f5->start(); unset($f5); echo "after unset f5\n";
var_dump(Fiber::getCurrent());
$f6 = new Fiber(function () { var_dump(Fiber::getCurrent() instanceof Fiber); $inner = new Fiber(function () { echo "inner\n"; Fiber::suspend(1); echo "inner resumed\n"; }); $inner->start(); echo "outer continues\n"; Fiber::suspend(2); $inner->resume(); });
var_dump($f6->start()); $f6->resume(); var_dump($f6->isTerminated());
$f7 = new Fiber(function () { Fiber::suspend(); });
$f7->start();
echo "end\n";
