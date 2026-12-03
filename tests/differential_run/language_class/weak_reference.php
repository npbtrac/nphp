<?php
// WeakReference and WeakMap: they don't keep their objects alive.
// Object ids are left out: they depend on when temporary values are freed.
function dumpWithoutIds(...$dumpedValues)
{
    ob_start();
    var_dump(...$dumpedValues);
    echo preg_replace('/#\d+/', '#N', ob_get_clean());
}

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

function checkWeakMap()
{
    $weakMap = new WeakMap();
    $keyObject = new NoisyObject('key');
    $otherObject = new stdClass();
    $weakMap[$keyObject] = 'value one';
    $weakMap[$otherObject] = ['list'];
    $weakMap[$otherObject][] = 'appended';
    dumpWithoutIds(count($weakMap), $weakMap[$keyObject], isset($weakMap[$keyObject]));
    dumpWithoutIds($weakMap[$otherObject]);
    dumpWithoutIds($weakMap);
    foreach ($weakMap as $mapKey => $mapValue) {
        echo get_class($mapKey), " => ", json_encode($mapValue), "\n";
    }
    dumpWithoutIds(isset($weakMap[new stdClass()]), $weakMap[new stdClass()] ?? 'default');
    unset($keyObject);
    echo "after unset\n";
    dumpWithoutIds(count($weakMap));
    unset($weakMap[$otherObject]);
    dumpWithoutIds(count($weakMap));

    foreach (['string key', null] as $badKey) {
        try {
            $weakMap[$badKey] = 1;
        } catch (Throwable $caughtError) {
            echo get_class($caughtError), ": ", $caughtError->getMessage(), "\n";
        }
    }
    try {
        $weakMap[] = 1;
    } catch (Error $caughtError) {
        echo $caughtError->getMessage(), "\n";
    }
    try {
        dumpWithoutIds($weakMap[$otherObject]);
    } catch (Error $caughtError) {
        echo $caughtError->getMessage(), "\n";
    }
    try {
        $weakMap->newProperty = 1;
    } catch (Error $caughtError) {
        echo $caughtError->getMessage(), "\n";
    }
    try {
        serialize($weakMap);
    } catch (Exception $caughtError) {
        echo $caughtError->getMessage(), "\n";
    }

    $copiedMap = clone $weakMap;
    $copiedMap[$otherObject] = 'copy';
    dumpWithoutIds(count($weakMap), count($copiedMap));
}
checkWeakMap();

$firstObject = new NoisyObject('first');
$firstReference = WeakReference::create($firstObject);
dumpWithoutIds($firstReference === WeakReference::create($firstObject));
$gotObject = $firstReference->get();
dumpWithoutIds($gotObject === $firstObject);
unset($gotObject);
dumpWithoutIds($firstReference);
unset($firstObject);
dumpWithoutIds($firstReference->get());
dumpWithoutIds($firstReference);

function checkReferenceErrors($someReference)
{
    try {
        new WeakReference();
    } catch (Error $caughtError) {
        echo $caughtError->getMessage(), "\n";
    }
    try {
        clone $someReference;
    } catch (Error $caughtError) {
        echo $caughtError->getMessage(), "\n";
    }
}
checkReferenceErrors($firstReference);

echo "done\n";
