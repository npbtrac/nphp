<?php

// ArrayObject over an array: reads, writes, nested writes, isset/empty.
$arrayObject = new ArrayObject(['a' => 1, 'b' => null, 'list' => [1]]);
$arrayObject['c'] = 3;
$arrayObject[] = 'appended';
$arrayObject['list'][] = 2;
$arrayObject['new']['deep'] = 'x';
$arrayObject['a'] += 10;
var_dump(
    count($arrayObject),
    $arrayObject['a'],
    isset($arrayObject['b']),
    $arrayObject->offsetExists('b'),
    empty($arrayObject['list']),
    $arrayObject['missing'] ?? 'default'
);
echo $arrayObject['missing'], "\n";
unset($arrayObject['c']);
var_dump($arrayObject, $arrayObject->getArrayCopy(), (array) $arrayObject, json_encode($arrayObject));
print_r($arrayObject);
echo "\n";

// Iteration: foreach, getIterator(), nested loops, changes while iterating.
foreach ($arrayObject as $outerKey => $outerValue) {
    echo $outerKey, ':', json_encode($outerValue), ' ';
}
echo "\n";
$iterator = $arrayObject->getIterator();
var_dump(get_class($iterator), $iterator->key(), $iterator->current());
$iterator->next();
$arrayObject['added'] = 'late';
foreach ($iterator as $iteratorKey => $iteratorValue) {
    echo $iteratorKey, ' ';
}
echo "\n";
$arrayIterator = new ArrayIterator([3 => 'c', 1 => 'a', 2 => 'b']);
$arrayIterator->seek(1);
var_dump($arrayIterator->current());
try {
    $arrayIterator->seek(9);
} catch (OutOfBoundsException $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
$arrayIterator->ksort();
echo implode(',', iterator_to_array($arrayIterator)), "\n";
$arrayIterator->uasort(fn ($left, $right) => strcmp($right, $left));
echo implode(',', $arrayIterator->getArrayCopy()), "\n";
var_dump([...new ArrayIterator(['x' => 1, 2])]);

// RecursiveArrayIterator.
$recursiveIterator = new RecursiveArrayIterator([1, [2, [3]], 4]);
foreach ($recursiveIterator as $recursiveKey => $recursiveValue) {
    if ($recursiveIterator->hasChildren()) {
        echo $recursiveKey, ' has ', count($recursiveIterator->getChildren()), ' children; ';
    }
}
echo "\n";

// Serialization, clone, flags and the iterator class.
class LoudIterator extends ArrayIterator
{
    public function current(): mixed
    {
        return 'loud ' . parent::current();
    }
}
$loudObject = new ArrayObject([1, 2], 0, 'LoudIterator');
foreach ($loudObject as $loudValue) {
    echo $loudValue, ' ';
}
echo "\n", serialize($loudObject), "\n";
var_dump(unserialize(serialize($loudObject))->getIteratorClass(), $loudObject->getFlags());
$clonedObject = clone $arrayObject;
$clonedObject['a'] = 'clone only';
var_dump($arrayObject['a'], $clonedObject['a']);
$exchanged = $arrayObject->exchangeArray(['fresh']);
var_dump(count($exchanged), $arrayObject->getArrayCopy());

// Errors.
foreach (['offset' => fn () => $arrayObject[[]], 'isset' => fn () => isset($arrayObject[[]])] as $caseName => $caseCallback) {
    try {
        $caseCallback();
    } catch (TypeError $caughtError) {
        echo $caseName, ': ', $caughtError->getMessage(), "\n";
    }
}
try {
    $arrayObject->uasort(function ($left, $right) use ($arrayObject) {
        $arrayObject['during'] = 1;
        return 0;
    });
} catch (Error $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
