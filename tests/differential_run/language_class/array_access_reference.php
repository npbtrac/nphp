<?php
// An ArrayAccess class whose offsetGet() returns by reference (Monolog's
// LogRecord, Laravel's View): nested writes change the stored element.
class ReferenceStore implements ArrayAccess
{
    private array $valueMap = ['extra' => [], 'count' => 1];

    public function offsetExists(mixed $offsetKey): bool
    {
        return isset($this->valueMap[$offsetKey]);
    }

    public function &offsetGet(mixed $offsetKey): mixed
    {
        echo "get $offsetKey\n";
        return $this->valueMap[$offsetKey];
    }

    public function offsetSet(mixed $offsetKey, mixed $offsetValue): void
    {
        echo "set $offsetKey\n";
        $this->valueMap[$offsetKey] = $offsetValue;
    }

    public function offsetUnset(mixed $offsetKey): void
    {
        unset($this->valueMap[$offsetKey]);
    }

    public function getValueMap(): array
    {
        return $this->valueMap;
    }
}

class ValueStore implements ArrayAccess
{
    private array $valueMap = ['extra' => []];

    public function offsetExists(mixed $offsetKey): bool
    {
        return isset($this->valueMap[$offsetKey]);
    }

    public function offsetGet(mixed $offsetKey): mixed
    {
        return $this->valueMap[$offsetKey];
    }

    public function offsetSet(mixed $offsetKey, mixed $offsetValue): void
    {
        $this->valueMap[$offsetKey] = $offsetValue;
    }

    public function offsetUnset(mixed $offsetKey): void
    {
    }
}

$referenceStore = new ReferenceStore();
$referenceStore['extra']['user'] = 'alice';
$referenceStore['extra'][] = 'appended';
$referenceStore['count'] = 5;
$referenceStore['count'] .= '!';
var_dump($referenceStore->getValueMap());

$valueStore = new ValueStore();
$valueStore['extra']['user'] = 'bob';
var_dump($valueStore['extra']);
