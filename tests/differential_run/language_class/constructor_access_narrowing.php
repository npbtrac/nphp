<?php
// A constructor may be less visible than its parent's (non-abstract) one,
// also when the parent is a built-in class; an abstract one may not.
class PlainParent
{
    public function __construct()
    {
    }
}
class NarrowChild extends PlainParent
{
    private function __construct()
    {
        echo "NarrowChild\n";
    }

    public static function makeChild()
    {
        return new NarrowChild();
    }
}
NarrowChild::makeChild();
class NarrowArrayObject extends ArrayObject
{
    protected function __construct()
    {
        echo "NarrowArrayObject\n";
    }

    public static function makeChild()
    {
        return new NarrowArrayObject();
    }
}
NarrowArrayObject::makeChild();
try {
    new NarrowChild();
} catch (Error $accessError) {
    echo $accessError->getMessage(), "\n";
}
abstract class AbstractParent
{
    abstract public function __construct();
}
class AbstractChild extends AbstractParent
{
    private function __construct()
    {
    }
}
