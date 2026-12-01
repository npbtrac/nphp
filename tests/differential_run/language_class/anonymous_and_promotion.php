<?php
interface Shape { public function area(); }
class Point {
    public function __construct(public $x = 0, protected $y = 0, private $label = 'point') {
        echo "point body\n";
    }
    public function describe() { return "{$this->label} ({$this->x}, {$this->y})"; }
}
$point = new Point(3, 4);
var_dump($point);
echo $point->describe(), "\n";
$square = new class(5) extends Point implements Shape {
    public function __construct(public $side) { parent::__construct($side, $side, 'square'); }
    public function area() { return $this->side * $this->side; }
};
var_dump($square instanceof Shape, $square instanceof Point, $square->area());
var_dump($square);
$made = [];
for ($i = 0; $i < 2; $i++) { $made[] = new class { public $n = 1; }; }
var_dump($made[0]::class === $made[1]::class, $made[0] == $made[1]);
class Holder { public function __construct(public &$shared) {} }
$value = 1;
$holder = new Holder($value);
$value = 2;
var_dump($holder->shared);
$square->missing();
