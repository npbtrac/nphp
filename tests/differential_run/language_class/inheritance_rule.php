<?php
interface Shape { const SIDES = 0; public function area(); }
abstract class Polygon implements Shape {
    abstract public function describe();
    public function area() { return 0; }
}
final class Square extends Polygon {
    const SIDES = 4;
    public function describe() { return 'square with ' . static::SIDES . ' sides, ' . self::class; }
}
$square = new Square;
echo $square->describe(), "\n";
var_dump($square instanceof Shape, $square instanceof Polygon, Shape::SIDES);
class Broken extends Square {}
