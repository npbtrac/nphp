<?php
// An interface's hooked property is visible to reflection (PHPUnit's
// test doubles read it to generate the hooks).

interface NamedThing
{
    public string $thingName { get; }
    public int $thingSize { get; set; }
}

$reflectedInterface = new ReflectionClass(NamedThing::class);
foreach ($reflectedInterface->getProperties() as $reflectedProperty) {
    var_dump(
        $reflectedProperty->getName(),
        (string) $reflectedProperty->getType(),
        $reflectedProperty->isPublic(),
        $reflectedProperty->isAbstract(),
        $reflectedProperty->isVirtual(),
        $reflectedProperty->hasHooks(),
        array_keys($reflectedProperty->getHooks()),
    );
}
var_dump($reflectedInterface->hasProperty('thingName'));
$singleProperty = new ReflectionProperty(NamedThing::class, 'thingSize');
var_dump($singleProperty->getDeclaringClass()->getName());

final class ConcreteThing implements NamedThing
{
    public string $thingName {
        get => 'concrete';
    }
    public int $thingSize = 3;
}

$concreteThing = new ConcreteThing();
var_dump($concreteThing->thingName, $concreteThing->thingSize);
var_dump(array_map(
    static fn (ReflectionProperty $reflectedProperty): string => $reflectedProperty->getName(),
    (new ReflectionClass(ConcreteThing::class))->getProperties(),
));
