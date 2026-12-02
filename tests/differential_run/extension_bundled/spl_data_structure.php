<?php

// SplDoublyLinkedList, SplQueue and SplStack.
$list = new SplDoublyLinkedList();
$list->push(1);
$list->push(2);
$list[] = 3;
$list->unshift(0);
$list->add(2, 'added');
var_dump($list->count(), $list->top(), $list->bottom(), $list[2], isset($list[9]));
unset($list[2]);
foreach ($list as $listKey => $listValue) {
    foreach ($list as $innerValue) {
        echo $innerValue;
    }
    echo " $listKey=>$listValue\n";
}
$list->setIteratorMode(SplDoublyLinkedList::IT_MODE_LIFO | SplDoublyLinkedList::IT_MODE_DELETE);
foreach ($list as $listKey => $listValue) {
    echo "$listKey=>$listValue ";
}
echo count($list), "\n";
$queue = new SplQueue();
$queue->enqueue('a');
$queue->enqueue('b');
$stack = new SplStack();
$stack->push('x');
$stack->push('y');
var_dump($queue->dequeue(), $stack->pop(), $queue, $stack);
print_r($stack);
echo serialize($queue), "\n";
var_dump(unserialize(serialize($stack)));
foreach (['pop', 'shift', 'top', 'bottom'] as $methodName) {
    try {
        (new SplDoublyLinkedList())->$methodName();
    } catch (RuntimeException $caughtError) {
        echo $caughtError->getMessage(), "\n";
    }
}
try {
    $stack->setIteratorMode(SplDoublyLinkedList::IT_MODE_FIFO);
} catch (RuntimeException $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
try {
    $queue[5];
} catch (OutOfRangeException $caughtError) {
    echo $caughtError->getMessage(), "\n";
}

// SplMinHeap, SplMaxHeap, a heap with its own compare(), and
// SplPriorityQueue.
$minHeap = new SplMinHeap();
$maxHeap = new SplMaxHeap();
foreach ([5, 1, 8, 3, 9, 2] as $heapValue) {
    $minHeap->insert($heapValue);
    $maxHeap->insert($heapValue);
}
var_dump($minHeap->top(), $maxHeap->extract(), count($maxHeap));
foreach ($minHeap as $heapKey => $heapValue) {
    echo "$heapKey=>$heapValue ";
}
echo "\n";
class LengthHeap extends SplHeap
{
    protected function compare($value1, $value2): int
    {
        echo "compare($value1, $value2) ";
        return strlen($value1) <=> strlen($value2);
    }
}
$lengthHeap = new LengthHeap();
foreach (['aa', 'b', 'cccc', 'ddd'] as $heapValue) {
    $lengthHeap->insert($heapValue);
}
echo "\n", $lengthHeap->extract(), "\n";
var_dump($lengthHeap);
$queueByPriority = new SplPriorityQueue();
$queueByPriority->insert('low', 1);
$queueByPriority->insert('high', 10);
$queueByPriority->insert('mid', 5);
$queueByPriority->setExtractFlags(SplPriorityQueue::EXTR_BOTH);
var_dump($queueByPriority->top());
$queueByPriority->setExtractFlags(SplPriorityQueue::EXTR_DATA);
echo serialize($queueByPriority), "\n";
foreach ($queueByPriority as $priorityValue) {
    echo $priorityValue, ' ';
}
echo "\n";
class ThrowingHeap extends SplMinHeap
{
    protected function compare($value1, $value2): int
    {
        throw new RuntimeException('no compare');
    }
}
$throwingHeap = new ThrowingHeap();
$throwingHeap->insert(1);
try {
    $throwingHeap->insert(2);
} catch (RuntimeException $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
var_dump($throwingHeap->isCorrupted());
try {
    $throwingHeap->top();
} catch (RuntimeException $caughtError) {
    echo $caughtError->getMessage(), "\n";
}

// SplFixedArray.
$fixedArray = SplFixedArray::fromArray([1, 'two', 3.0]);
$fixedArray[1] = 'changed';
var_dump($fixedArray, $fixedArray->toArray(), (array) $fixedArray, json_encode($fixedArray));
print_r($fixedArray);
var_export($fixedArray);
echo "\n", serialize($fixedArray), "\n";
$fixedArray->setSize(5);
foreach ($fixedArray as $fixedKey => $fixedValue) {
    echo "$fixedKey=>", var_export($fixedValue, true), ' ';
}
echo "\n", get_class($fixedArray->getIterator()), "\n";
foreach (['$fixedArray[9]', '$fixedArray["x"]', '$fixedArray[] = 1'] as $caseName) {
    try {
        match ($caseName) {
            '$fixedArray[9]' => $fixedArray[9],
            '$fixedArray["x"]' => $fixedArray['x'],
            '$fixedArray[] = 1' => $fixedArray[] = 1,
        };
    } catch (Throwable $caughtError) {
        echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
    }
}

// SplObjectStorage.
$storage = new SplObjectStorage();
$firstObject = new stdClass();
$secondObject = new ArrayObjectStandIn();
$storage[$firstObject] = 'first';
$storage[$secondObject] = ['second'];
var_dump(count($storage), $storage[$firstObject], isset($storage[new stdClass()]), $storage);
foreach ($storage as $storageIndex => $storedObject) {
    echo $storageIndex, ': ', get_class($storedObject), ' ', json_encode($storage->getInfo()), "\n";
}
unset($storage[$firstObject]);
$otherStorage = new SplObjectStorage();
$otherStorage[$secondObject] = ['second'];
var_dump($storage == $otherStorage, count($storage));
echo serialize($storage), "\n";
try {
    $storage[new stdClass()];
} catch (UnexpectedValueException $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
class NamedStorage extends SplObjectStorage
{
    public function getHash(object $object): string
    {
        return get_class($object);
    }
}
$namedStorage = new NamedStorage();
$namedStorage[new stdClass()] = 1;
$namedStorage[new stdClass()] = 2;
var_dump(count($namedStorage), $namedStorage[new stdClass()]);

class ArrayObjectStandIn
{
}

// Last: nphp keeps an object whose constructor threw alive, which would
// shift the object ids above.
try {
    new SplFixedArray(-1);
} catch (ValueError $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
