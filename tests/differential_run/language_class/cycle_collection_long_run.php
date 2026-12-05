<?php
// Cycles through generators, fibers, SplObjectStorage and WeakMap are
// collected, and a long loop making cyclic garbage of every shape keeps
// memory flat (a long-running worker, a queue worker, a test runner).

class CycleHolder
{
    public $heldValue;
    public array $listenerItems = [];

    public function makeListener(): Closure
    {
        return function () {
            return $this->heldValue;
        };
    }
}

function yieldHeld($heldValue)
{
    yield 1;
    yield 2;
}

function makeGeneratorCycle(): CycleHolder
{
    $cycleHolder = new CycleHolder();
    $innerGenerator = (function () use ($cycleHolder) {
        yield 1;
        yield 2;
    })();
    $innerGenerator->current();
    $cycleHolder->heldValue = $innerGenerator;
    return $cycleHolder;
}

function makeDelegatingCycle(): CycleHolder
{
    $cycleHolder = new CycleHolder();
    $innerGenerator = yieldHeld($cycleHolder);
    $outerGenerator = (function ($delegateGenerator) {
        yield from $delegateGenerator;
    })($innerGenerator);
    $outerGenerator->current();
    $cycleHolder->heldValue = $outerGenerator;
    return $cycleHolder;
}

function makeUnstartedChainCycle(): CycleHolder
{
    $cycleHolder = new CycleHolder();
    $cycleHolder->heldValue = yieldHeld(yieldHeld($cycleHolder));
    return $cycleHolder;
}

function makeFiberCycle(): CycleHolder
{
    $cycleHolder = new CycleHolder();
    $suspendedFiber = new Fiber(function () use ($cycleHolder) {
        Fiber::suspend(1);
    });
    $suspendedFiber->start();
    $cycleHolder->heldValue = $suspendedFiber;
    return $cycleHolder;
}

function makeStorageCycle(): SplObjectStorage
{
    $objectStorage = new SplObjectStorage();
    $objectStorage[$objectStorage] = $objectStorage;
    return $objectStorage;
}

function makeWeakMapCycle(): CycleHolder
{
    $weakMap = new WeakMap();
    $cycleHolder = new CycleHolder();
    $keyHolder = new CycleHolder();
    $weakMap[$keyHolder] = $cycleHolder;
    $cycleHolder->heldValue = [$weakMap, $keyHolder];
    return $cycleHolder;
}

function makeListenerCycle(): CycleHolder
{
    $cycleHolder = new CycleHolder();
    $cycleHolder->listenerItems[] = $cycleHolder->makeListener();
    $cycleHolder->listenerItems[] = fn () => $cycleHolder->heldValue;
    return $cycleHolder;
}

function makeTraceCycle(): CycleHolder
{
    $cycleHolder = new CycleHolder();
    $cycleHolder->heldValue = (function ($traceArgument) {
        try {
            throw new RuntimeException('kept');
        } catch (RuntimeException $caughtException) {
            return $caughtException;
        }
    })($cycleHolder);
    return $cycleHolder;
}

$shapeMakerMap = [
    'generator' => 'makeGeneratorCycle',
    'yield from' => 'makeDelegatingCycle',
    'unstarted chain' => 'makeUnstartedChainCycle',
    'fiber' => 'makeFiberCycle',
    'SplObjectStorage' => 'makeStorageCycle',
    'WeakMap' => 'makeWeakMapCycle',
    'listener closures' => 'makeListenerCycle',
    'exception trace' => 'makeTraceCycle',
];

// One cycle of each shape: freed by gc_collect_cycles().
foreach ($shapeMakerMap as $shapeName => $makeShape) {
    $cycleObject = $makeShape();
    $weakReference = WeakReference::create($cycleObject);
    unset($cycleObject);
    gc_collect_cycles();
    echo $shapeName, ': ', $weakReference->get() === null ? 'freed' : 'kept', "\n";
}

// Many of each, left to the automatic collection: memory stays flat.
foreach ($shapeMakerMap as $shapeName => $makeShape) {
    gc_collect_cycles();
    $runCount = gc_status()['runs'];
    $startUsage = memory_get_usage();
    $peakGrowth = 0;
    for ($loopIndex = 0; $loopIndex < 60000; $loopIndex++) {
        $cycleObject = $makeShape();
        if ($loopIndex % 5000 === 0) {
            $peakGrowth = max($peakGrowth, memory_get_usage() - $startUsage);
        }
    }
    unset($cycleObject);
    gc_collect_cycles();
    $endGrowth = memory_get_usage() - $startUsage;
    echo $shapeName, ': ', gc_status()['runs'] > $runCount ? 'collected' : 'not collected',
        ', ', $peakGrowth < 48 * 1024 * 1024 ? 'bounded' : "grows ($peakGrowth)",
        ', ', $endGrowth < 1024 * 1024 ? 'flat' : "grows ($endGrowth)",
        // A collection that frees garbage keeps the threshold at its start:
        // counting none would make it grow, and the garbage with it.
        ', threshold ', gc_status()['threshold'] <= 10001 ? 'kept' : 'raised', "\n";
}
