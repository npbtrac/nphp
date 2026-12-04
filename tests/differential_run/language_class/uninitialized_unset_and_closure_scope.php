<?php
// unset() inside an uninitialized typed property does nothing, and a
// closure parameter's declaring class is the closure's scope.
class Holder { private static array $format_map; private array $own_map;
  static function drop_static(): void { unset(self::$format_map['x']); echo "static ok\n"; }
  function drop_own(): void { unset($this->own_map['x']); echo "own ok\n"; } }
Holder::drop_static(); (new Holder)->drop_own();
$closure_value = function ($foo, $bar = 'x') {};
$reflection_value = new ReflectionFunction($closure_value);
foreach ($reflection_value->getParameters() as $parameter_value) {
    var_dump($parameter_value->getDeclaringClass()?->getName(), $parameter_value->getDeclaringFunction()->getName());
}
class Owner { function make_closure() { return function ($foo) {}; } }
$owned_closure = (new Owner)->make_closure();
var_dump((new ReflectionFunction($owned_closure))->getParameters()[0]->getDeclaringClass()?->getName());
