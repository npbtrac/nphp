<?php
// Leaving a loop frees what it holds right away: a foreach's array, a
// switch's subject (also with `break 2` from an inner loop).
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

function breakForeach()
{
    foreach ([new NoisyObject(1), new NoisyObject(2)] as $loopItem) {
        break;
    }
    echo "after loop\n";
    unset($loopItem);
    echo "unset item\n";
}
breakForeach();

function breakSwitch()
{
    switch (new NoisyObject(3)) {
        default:
            break;
    }
    echo "after switch\n";
}
breakSwitch();

function breakTwoLevels()
{
    foreach ([1] as $outerItem) {
        foreach ([new NoisyObject(4)] as $innerItem) {
            unset($innerItem);
            break 2;
        }
    }
    echo "after nested loops\n";
}
breakTwoLevels();

function continueOuter()
{
    foreach ([1, 2] as $outerItem) {
        switch (new NoisyObject("s$outerItem")) {
            default:
                continue 2;
        }
    }
    echo "after continue\n";
}
continueOuter();
