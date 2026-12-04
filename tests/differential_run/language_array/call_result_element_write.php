<?php
// Writing to an element of a call's result: PHP keeps the result in a
// temporary, so an ArrayAccess object gets offsetSet() and an array
// result is changed and then dropped.

class LoggingBox implements ArrayAccess
{
    public array $item_map = [];

    public function offsetExists(mixed $key): bool
    {
        return isset($this->item_map[$key]);
    }

    public function offsetGet(mixed $key): mixed
    {
        echo "offsetGet(", var_export($key, true), ")\n";
        return $this->item_map[$key] ?? null;
    }

    public function offsetSet(mixed $key, mixed $value): void
    {
        echo "offsetSet(", var_export($key, true), ", ", var_export($value, true), ")\n";
        $key === null ? $this->item_map[] = $value : $this->item_map[$key] = $value;
    }

    public function offsetUnset(mixed $key): void
    {
    }

    public static function makeShared(): self
    {
        static $shared_box = new LoggingBox();
        return $shared_box;
    }

    public function returnSelf(): self
    {
        return $this;
    }
}

function get_shared_box(): LoggingBox
{
    return LoggingBox::makeShared();
}

function get_plain_array(): array
{
    return [1, 2];
}

get_shared_box()[] = 'appended';
get_shared_box()['key'] = 'keyed';
LoggingBox::makeShared()['static'] = 'from static call';
get_shared_box()->returnSelf()['method'] = 'from method call';
get_plain_array()[] = 3;
get_plain_array()[0] = 'lost';
get_shared_box()['nested']['inner'] = 'indirect';
var_dump(get_shared_box()->item_map);
