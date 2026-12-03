<?php
// Functions and methods that return by reference: `$a = &f()` binds to
// what they return, a plain call gets the value.
function &findCounter()
{
    static $counterValue = 0;
    return $counterValue;
}

$counterReference = &findCounter();
$counterReference += 5;
var_dump(findCounter());
$counterCopy = findCounter();
$counterCopy = 100;
var_dump(findCounter());

class ValueBag
{
    public array $itemMap = ['first' => 1];
    public static array $sharedMap = [];

    public function &findItem($itemKey)
    {
        return $this->itemMap[$itemKey];
    }

    public static function &findShared($sharedKey)
    {
        return self::$sharedMap[$sharedKey];
    }

    public function &makeValue()
    {
        $localValue = 'local';
        return $localValue;
    }

    public function &findTyped(): int
    {
        return $this->itemMap['first'];
    }
}

$valueBag = new ValueBag();
$itemReference = &$valueBag->findItem('first');
$itemReference = 10;
$newReference = &$valueBag->findItem('second');
$newReference = 'created';
var_dump($valueBag->itemMap);
$sharedReference = &ValueBag::findShared('shared');
$sharedReference[] = 'pushed';
var_dump(ValueBag::$sharedMap);
$localReference = &$valueBag->makeValue();
var_dump($localReference);
var_dump($valueBag->findTyped());

function returnPlain()
{
    return 5;
}
$plainReference = &returnPlain();
var_dump($plainReference);

$referenceClosure = function &(array &$closureArray) {
    return $closureArray[0];
};
$closureList = [1, 2];
$firstReference = &$referenceClosure($closureList);
$firstReference = 'changed';
var_dump($closureList);

var_dump((new ReflectionFunction('findCounter'))->returnsReference());
var_dump((new ReflectionMethod('ValueBag', 'findItem'))->returnsReference());
var_dump((new ReflectionFunction('returnPlain'))->returnsReference());
