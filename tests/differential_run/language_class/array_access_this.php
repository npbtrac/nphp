<?php
// Writing to `$this[...]` in a class that implements ArrayAccess, as
// Laravel's Application does (`$this['env'] = ...`).
class ValueStore implements ArrayAccess
{
    private array $valueMap = [];

    public function offsetExists(mixed $offsetKey): bool
    {
        echo "exists $offsetKey\n";
        return isset($this->valueMap[$offsetKey]);
    }

    public function offsetGet(mixed $offsetKey): mixed
    {
        echo "get $offsetKey\n";
        return $this->valueMap[$offsetKey] ?? null;
    }

    public function offsetSet(mixed $offsetKey, mixed $offsetValue): void
    {
        echo "set ", var_export($offsetKey, true), "\n";
        if ($offsetKey === null) {
            $this->valueMap[] = $offsetValue;
        } else {
            $this->valueMap[$offsetKey] = $offsetValue;
        }
    }

    public function offsetUnset(mixed $offsetKey): void
    {
        echo "unset $offsetKey\n";
        unset($this->valueMap[$offsetKey]);
    }

    public function runWrites(): string
    {
        $returnedValue = $this['env'] = 'local';
        echo "returned $returnedValue\n";
        $this[] = 'appended';
        $this['count'] = 1;
        $this['count'] += 2;
        $this['count']++;
        $this['name'] ??= 'first';
        $this['name'] ??= 'second';
        var_dump(isset($this['env']), empty($this['missing']));
        unset($this['env']);
        var_dump($this['count'], $this['name'], $this['env']);
        return 'done';
    }
}

$valueStore = new ValueStore();
echo $valueStore->runWrites(), "\n";
