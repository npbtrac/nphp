<?php
// ArrayObject::ARRAY_AS_PROPS: property access goes to the storage
// unless the object has a real property of that name.

class ExtendedArrayObject extends ArrayObject
{
    public $declared_value = 'declared';
}

$array_object = new ArrayObject(['first_key' => 1], ArrayObject::ARRAY_AS_PROPS);
var_dump($array_object->first_key);
$array_object->second_key = 2;
var_dump($array_object['second_key']);
var_dump(isset($array_object->second_key), isset($array_object->missing_key));
var_dump(empty($array_object->first_key), $array_object->missing_key ?? 'default');
unset($array_object->first_key);
var_dump($array_object->getArrayCopy());
var_dump($array_object->missing_key);
var_dump(get_object_vars($array_object));

$extended_object = new ExtendedArrayObject([], ArrayObject::ARRAY_AS_PROPS);
$extended_object->declared_value = 'changed';
$extended_object->stored_value = 'stored';
var_dump($extended_object->declared_value, $extended_object->getArrayCopy());

$extended_object->setFlags(0);
$extended_object->plain_value = 'plain';
var_dump($extended_object->getArrayCopy(), $extended_object->plain_value);

class LoggingArrayObject extends ArrayObject
{
    public function offsetSet(mixed $key, mixed $value): void
    {
        echo "offsetSet($key)\n";
        parent::offsetSet($key, $value);
    }

    public function offsetGet(mixed $key): mixed
    {
        echo "offsetGet($key)\n";
        return parent::offsetGet($key);
    }
}

$logging_object = new LoggingArrayObject([], ArrayObject::ARRAY_AS_PROPS);
$logging_object->logged_key = 'value';
var_dump($logging_object->logged_key);

$array_iterator = new ArrayIterator(['iterator_key' => 'x'], ArrayIterator::ARRAY_AS_PROPS);
var_dump($array_iterator->iterator_key);
