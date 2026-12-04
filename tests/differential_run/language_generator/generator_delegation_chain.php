<?php
// `yield from` chains: deep ones, send(), throw(), getReturn(), keys, a
// generator shared by several outer ones, and chains destroyed midway.

function leafGenerator($startValue)
{
    $receivedValue = yield 'leaf' => $startValue;
    echo "leaf got ", var_export($receivedValue, true), "\n";
    try {
        $receivedValue = yield $startValue + 1;
        echo "leaf got ", var_export($receivedValue, true), "\n";
    } catch (RuntimeException $caughtError) {
        echo "leaf caught ", $caughtError->getMessage(), "\n";
        yield 'after-catch' => 'caught';
    }
    return "leaf-return-$startValue";
}

function chainGenerator($depthLeft)
{
    if ($depthLeft === 0) {
        $leafResult = yield from leafGenerator(10);
        return $leafResult;
    }
    $innerResult = yield from chainGenerator($depthLeft - 1);
    return "$innerResult+$depthLeft";
}

echo "-- foreach over a deep chain\n";
$deepGenerator = chainGenerator(3000);
foreach ($deepGenerator as $chainKey => $chainValue) {
    echo var_export($chainKey, true), " => ", var_export($chainValue, true), "\n";
}
echo strlen($deepGenerator->getReturn()), " ", substr($deepGenerator->getReturn(), 0, 20), "\n";

echo "-- send() through a chain\n";
$sendGenerator = chainGenerator(500);
var_dump($sendGenerator->current());
var_dump($sendGenerator->send('first'));
var_dump($sendGenerator->key());
var_dump($sendGenerator->send('second'));
var_dump($sendGenerator->valid());
var_dump(substr($sendGenerator->getReturn(), 0, 30));

echo "-- throw() through a chain\n";
$throwGenerator = chainGenerator(500);
$throwGenerator->current();
$throwGenerator->next();
var_dump($throwGenerator->throw(new RuntimeException('boom')));
var_dump($throwGenerator->key());
$throwGenerator->next();
var_dump($throwGenerator->valid());

echo "-- an uncaught throw() goes up the chain\n";
function catchingOuter()
{
    try {
        yield from chainGenerator(200);
    } catch (LogicException $caughtError) {
        echo "outer caught ", $caughtError->getMessage(), "\n";
        return 'outer-done';
    }
}
$catchingGenerator = catchingOuter();
$catchingGenerator->current();
var_dump($catchingGenerator->throw(new LogicException('up')));
var_dump($catchingGenerator->valid(), $catchingGenerator->getReturn());

echo "-- an exception from the leaf\n";
function failingLeaf()
{
    yield 1;
    throw new DomainException('leaf failed');
}
function failingChain($depthLeft)
{
    if ($depthLeft === 0) {
        return yield from failingLeaf();
    }
    return yield from failingChain($depthLeft - 1);
}
try {
    foreach (failingChain(1000) as $failingValue) {
        var_dump($failingValue);
    }
} catch (DomainException $caughtError) {
    echo "caught ", $caughtError->getMessage(), " at line ", $caughtError->getLine(), "\n";
}

echo "-- keys of arrays and iterators in a chain\n";
function mixedChain()
{
    yield from ['a' => 1, 'b' => 2];
    yield from new ArrayIterator([5 => 'x', 6 => 'y']);
    $innerResult = yield from (function () {
        yield 100 => 'inner';
        yield 'plain';
        return 'inner-result';
    })();
    yield 'result' => $innerResult;
    yield 'auto';
}
function wrapChain($depthLeft)
{
    if ($depthLeft === 0) {
        return yield from mixedChain();
    }
    return yield from wrapChain($depthLeft - 1);
}
foreach (wrapChain(50) as $mixedKey => $mixedValue) {
    echo var_export($mixedKey, true), " => ", var_export($mixedValue, true), "\n";
}

echo "-- one inner generator shared by several outer ones\n";
function sharedInner()
{
    for ($loopIndex = 1; $loopIndex <= 4; $loopIndex++) {
        $sentValue = yield "s$loopIndex";
        echo "shared got ", var_export($sentValue, true), "\n";
    }
    return 'shared-return';
}
function sharingOuter($outerName, $innerGenerator)
{
    $innerResult = yield from $innerGenerator;
    echo "$outerName got $innerResult\n";
    return $outerName;
}
$sharedGenerator = sharedInner();
$firstOuter = sharingOuter('first', $sharedGenerator);
$secondOuter = sharingOuter('second', $sharedGenerator);
var_dump($firstOuter->current());
var_dump($secondOuter->current());
var_dump($firstOuter->send('from-first'));
var_dump($secondOuter->send('from-second'));
$firstOuter->next();
var_dump($firstOuter->current());
$secondOuter->next();
var_dump($firstOuter->valid(), $secondOuter->valid());
var_dump($secondOuter->getReturn());

echo "-- yield from a generator that already ran\n";
$startedInner = sharedInner();
$startedInner->current();
$startedInner->next();
$lateOuter = sharingOuter('late', $startedInner);
foreach ($lateOuter as $lateKey => $lateValue) {
    echo "$lateKey => $lateValue\n";
}

echo "-- destroying a chain midway runs finally blocks\n";
function finallyChain($depthLeft)
{
    try {
        if ($depthLeft === 0) {
            yield 'deepest';
            yield 'never';
        } else {
            yield from finallyChain($depthLeft - 1);
        }
    } finally {
        if ($depthLeft < 3 || $depthLeft % 1000 === 0) {
            echo "finally $depthLeft\n";
        }
    }
}
$finallyGenerator = finallyChain(4000);
var_dump($finallyGenerator->current());
unset($finallyGenerator);
echo "after unset\n";

foreach (finallyChain(5) as $loopValue) {
    var_dump($loopValue);
    break;
}
echo "after break\n";

echo "-- a generator can't resume itself or yield from itself\n";
function selfResuming()
{
    global $selfGenerator;
    try {
        $selfGenerator->next();
    } catch (Error $caughtError) {
        echo get_class($caughtError), ": ", $caughtError->getMessage(), "\n";
    }
    yield 1;
}
$selfGenerator = selfResuming();
$selfGenerator->current();
function outerOfSelf()
{
    global $outerSelf;
    try {
        $outerSelf->next();
    } catch (Error $caughtError) {
        echo "nested: ", $caughtError->getMessage(), "\n";
    }
    yield 2;
}
function wrapSelf()
{
    yield from outerOfSelf();
}
$outerSelf = wrapSelf();
var_dump($outerSelf->current());
function yieldsItself()
{
    global $itselfGenerator;
    try {
        yield from $itselfGenerator;
    } catch (Error $caughtError) {
        echo $caughtError->getMessage(), "\n";
    }
    yield 'done';
}
$itselfGenerator = yieldsItself();
var_dump($itselfGenerator->current());

echo "-- rewind after the first yield of a chain\n";
$rewindGenerator = chainGenerator(20);
$rewindGenerator->rewind();
var_dump($rewindGenerator->current());
$rewindGenerator->rewind();
$rewindGenerator->next();
try {
    $rewindGenerator->rewind();
} catch (Exception $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
