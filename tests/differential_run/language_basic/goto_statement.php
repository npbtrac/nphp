<?php
// `goto` and labels: backward and forward jumps, out of loops (which free
// what they hold), out of `try` and `catch` blocks (through `finally`),
// into `try` blocks, in closures and generators.
class NoisyObject
{
    public function __construct(public $objectName)
    {
    }

    public function __destruct()
    {
        echo "destroy {$this->objectName}\n";
    }
}

$loopCount = 0;
top_start:
$loopCount++;
echo "count=$loopCount\n";
if ($loopCount < 3) {
    goto top_start;
}

// Laravel's retry(): from a catch block back to before the try.
function runRetryLike($attemptLimit)
{
    $attemptCount = 0;
    beginning:
    $attemptCount++;
    try {
        if ($attemptCount < $attemptLimit) {
            throw new Exception("fail $attemptCount");
        }
        return "ok after $attemptCount";
    } catch (Exception $caughtError) {
        echo "caught ", $caughtError->getMessage(), "\n";
        goto beginning;
    }
}
echo runRetryLike(3), "\n";

function leaveForeachLoops()
{
    foreach ([new NoisyObject(1), new NoisyObject(2)] as $outerItem) {
        foreach ([1, 2] as $innerItem) {
            if ($innerItem == 2) {
                goto loops_done;
            }
            echo "inner=$innerItem\n";
        }
    }
    loops_done:
    echo "after loops\n";
    unset($outerItem);
    echo "unset item\n";
}
leaveForeachLoops();

function leaveTwoFinally()
{
    try {
        try {
            echo "in try\n";
            goto finally_out;
        } finally {
            echo "inner finally\n";
        }
    } finally {
        echo "outer finally\n";
    }
    finally_out:
    echo "out\n";
}
leaveTwoFinally();

function leaveInnerFinally()
{
    try {
        try {
            goto middle_label;
        } finally {
            echo "inner finally\n";
        }
        middle_label:
        echo "middle\n";
    } finally {
        echo "outer finally\n";
    }
}
leaveInnerFinally();

// A label right before `try` is outside it: the jump runs `finally`.
function jumpBeforeTry()
{
    $tryCount = 0;
    try_again:
    try {
        $tryCount++;
        if ($tryCount < 3) {
            goto try_again;
        }
    } finally {
        echo "finally $tryCount\n";
    }
}
jumpBeforeTry();

function leaveSwitch($subjectValue)
{
    switch ($subjectValue) {
        case 1:
            goto case_one;
        default:
            echo "default\n";
    }
    return;
    case_one:
    echo "one\n";
}
leaveSwitch(1);
leaveSwitch(2);

function leaveObjectSwitch()
{
    switch (new NoisyObject(9)) {
        default:
            goto after_switch;
    }
    after_switch:
    echo "after switch\n";
}
leaveObjectSwitch();

$skipCount = 0;
skip_loop:
if ($skipCount++ < 2) {
    echo "skip=$skipCount\n";
    goto skip_loop;
}
goto skip_label;
echo "not printed\n";
skip_label:
echo "end\n";

$jumpClosure = function () {
    goto closure_label;
    echo "no";
    closure_label:
    return "closure ok";
};
echo $jumpClosure(), "\n";

function makeCounter()
{
    $counterValue = 0;
    counter_top:
    yield $counterValue;
    if (++$counterValue < 3) {
        goto counter_top;
    }
}
foreach (makeCounter() as $yieldedValue) {
    echo "yield $yieldedValue\n";
}

function jumpInsideLoop()
{
    for ($loopIndex = 0; $loopIndex < 3; $loopIndex++) {
        if ($loopIndex == 1) {
            goto next_round;
        }
        echo "body $loopIndex\n";
        next_round:
    }
    while (true) {
        goto inner_label;
        echo "never\n";
        inner_label:
        echo "inner label\n";
        break;
    }
}
jumpInsideLoop();

function jumpIntoTry()
{
    goto inside_try;
    try {
        echo "not run\n";
        inside_try:
        echo "inside try\n";
        throw new Exception("thrown");
    } catch (Exception $caughtError) {
        echo "caught after jumping in\n";
    }
}
jumpIntoTry();

function leaveLoopThroughFinally()
{
    foreach ([1, 2, 3] as $loopItem) {
        try {
            if ($loopItem == 2) {
                goto loop_left;
            }
            echo "item=$loopItem\n";
        } finally {
            echo "finally $loopItem\n";
        }
    }
    loop_left:
    echo "left\n";
}
leaveLoopThroughFinally();

function jumpInsideFinally()
{
    try {
        echo "try\n";
    } finally {
        $finallyCount = 0;
        finally_again:
        if ($finallyCount++ < 2) {
            echo "finally round $finallyCount\n";
            goto finally_again;
        }
    }
}
jumpInsideFinally();

// Labels are case-sensitive, and each function has its own.
function useSameLabel()
{
    goto shared_label;
    echo "skipped\n";
    shared_label:
    goto Shared_Label;
    echo "skipped too\n";
    Shared_Label:
    echo "labels in a function\n";
}
useSameLabel();
goto shared_label;
echo "skipped at top\n";
shared_label:
echo "done\n";
