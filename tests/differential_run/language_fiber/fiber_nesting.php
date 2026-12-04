<?php
// Fibers started and resumed from inside other fibers, many levels deep.

function startNested(int $levelNumber, int $deepestLevel): int
{
    if ($levelNumber === $deepestLevel) {
        $resumedValue = Fiber::suspend("deepest $levelNumber");
        return $resumedValue + $levelNumber;
    }
    $childFiber = new Fiber('startNested');
    $suspendedValue = $childFiber->start($levelNumber + 1, $deepestLevel);
    if ($suspendedValue !== null) {
        // Pass the innermost fiber's suspension up, then resume it.
        $resumedValue = Fiber::suspend($suspendedValue);
        $childFiber->resume($resumedValue);
    }
    return $childFiber->getReturn() + $levelNumber;
}

echo "-- nested starts and resumes\n";
$outerFiber = new Fiber('startNested');
var_dump($outerFiber->start(1, 400));
var_dump($outerFiber->isSuspended());
$outerFiber->resume(1000);
var_dump($outerFiber->isTerminated(), $outerFiber->getReturn());

echo "-- an exception thrown from the innermost fiber\n";
function throwNested(int $levelNumber): void
{
    if ($levelNumber === 0) {
        throw new RuntimeException('innermost');
    }
    (new Fiber('throwNested'))->start($levelNumber - 1);
}
try {
    (new Fiber('throwNested'))->start(300);
} catch (RuntimeException $caughtError) {
    echo get_class($caughtError), ": ", $caughtError->getMessage(), "\n";
}

echo "-- throw() into a fiber that waits in nested fibers\n";
function waitNested(int $levelNumber): string
{
    if ($levelNumber === 0) {
        try {
            Fiber::suspend('waiting');
        } catch (LogicException $caughtError) {
            return 'caught ' . $caughtError->getMessage();
        }
        return 'not thrown';
    }
    $childFiber = new Fiber('waitNested');
    $childFiber->start($levelNumber - 1);
    try {
        Fiber::suspend('parent waiting');
    } catch (LogicException $caughtError) {
        $childFiber->throw($caughtError);
    }
    return $childFiber->getReturn();
}
$waitingFiber = new Fiber('waitNested');
var_dump($waitingFiber->start(50));
$waitingFiber->throw(new LogicException('from main'));
var_dump($waitingFiber->getReturn());

echo "-- suspended nested fibers destroyed at the end run finally blocks\n";
function holdNested(int $levelNumber): void
{
    try {
        if ($levelNumber > 0) {
            $childFiber = new Fiber('holdNested');
            $childFiber->start($levelNumber - 1);
        }
        Fiber::suspend($levelNumber);
    } finally {
        if ($levelNumber < 2) {
            echo "finally $levelNumber\n";
        }
    }
}
$holdingFiber = new Fiber('holdNested');
var_dump($holdingFiber->start(200));
unset($holdingFiber);
echo "done\n";
