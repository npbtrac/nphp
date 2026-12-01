<?php
class Counter {
    public static $count = 0;
    const STEP = 2;
    public static function bump() { static::$count += self::STEP; return new static; }
    public function next() { return null; }
}
class SubCounter extends Counter {}
var_dump(get_class_name(SubCounter::bump()), Counter::$count, SubCounter::$count);
function get_class_name($object) { return $object::class; }
$maybe = null;
var_dump($maybe?->next(), $maybe?->value->deep, (new Counter)->next()?->value);
var_dump(isset($undefined?->value), $undefined?->value ?? 'fallback');
$object = new stdClass;
$object->list[] = 1;
$object->{'dynamic name'} = 'x';
unset($object->missing->deeper);
var_dump($object);
foreach ($object as $key => $value) { echo "$key\n"; }
