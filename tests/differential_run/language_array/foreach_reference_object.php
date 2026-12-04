<?php
// foreach by reference over an object's properties: each property the
// loop reaches becomes a reference (json-schema walks decoded objects so).
$decoded = json_decode('{"a":1,"b":{"c":2},"d":"x"}');
foreach ($decoded as $propertyName => &$propertyValue) {
    if (is_int($propertyValue)) {
        $propertyValue *= 10;
    }
    echo $propertyName, "\n";
}
unset($propertyValue);
var_dump($decoded);

class ScopedProperties
{
    public $publicValue = 1;
    protected $protectedValue = 2;
    private $privateValue = 3;

    public function renameAll()
    {
        foreach ($this as $propertyName => &$propertyValue) {
            $propertyValue = "$propertyName!";
        }
    }
}

$scopedObject = new ScopedProperties();
$scopedObject->renameAll();
var_dump($scopedObject);
foreach ($scopedObject as &$propertyValue) {
    $propertyValue = 0;
}
unset($propertyValue);
var_dump($scopedObject);

