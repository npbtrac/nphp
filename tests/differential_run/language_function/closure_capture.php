<?php
$x = 1;
$y = 2;
$capture = function ($a) use ($x, &$y) { $y++; return $a + $x + $y; };
$x = 10;
var_dump($capture(5), $y);
var_dump($capture);
$factor = 3;
$times = fn($a) => $a * $factor;
$factor = 100;
var_dump($times(2));
function outer_scope() { $v = 'outer'; return fn() => fn() => $v . ' ' . __FUNCTION__; }
echo outer_scope()()(), "\n";
class Box {
    private $items = [];
    public function adder() { return function ($item) { $this->items[] = $item; return count($this->items); }; }
    public function name() { return function () { return __METHOD__ . ' ' . static::class; }; }
}
$box = new Box;
$add = $box->adder();
var_dump($add('a'), $add('b'));
echo $box->name()(), "\n";
$copy = clone $add;
var_dump($copy('c'));
var_dump($add(...) === $add, ($box->adder())(...) instanceof Closure);
$static = static function () { return isset($this); };
var_dump($static(), Closure::bind($static, $box));
$undefined = function () use ($missing) { return $missing; };
var_dump($undefined());
