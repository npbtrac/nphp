<?php
class Counter {
    private $count = 0;
    private static $made = 0;
    public function incrementer() { return function ($step = 1) { $this->count += $step; return $this->count; }; }
    public function staticMaker() { return static fn() => ++self::$made; }
    private function secret($x) { return "secret $x"; }
    public function exposeSecret() { return [$this, 'secret']; }
    public function secretClosure() { return $this->secret(...); }
    public static function create(...$args) { return new static(...$args); }
    public function __invoke($x) { return "invoked $x"; }
}
$counter = new Counter;
$inc = $counter->incrementer();
var_dump($inc(), $inc(5), $inc(step: 2));
$maker = $counter->staticMaker();
var_dump($maker(), $maker());
$secret = $counter->secretClosure();
var_dump($secret('a'));
var_dump($counter('b'), call_user('Counter::create') instanceof Counter);
function call_user($callable, ...$args) { return $callable(...$args); }
$values = [];
$collect = function ($value) use (&$values) { $values[] = $value; };
$collect(1); $collect(2);
var_dump($values);
$fib = function ($n) use (&$fib) { return $n < 2 ? $n : $fib($n - 1) + $fib($n - 2); };
var_dump($fib(10));
$adder = fn($x) => fn($y) => $x + $y;
var_dump($adder(3)(4));
$peek = function () { return $this->count; };
$bound = Closure::bind($peek, $counter, Counter::class);
var_dump($bound());
$bound2 = $peek->bindTo($counter, $counter);
var_dump($bound2(), $peek->call($counter));
$tick = function () { static $n = 0; return ++$n; };
$tick2 = function () { static $n = 0; return ++$n; };
var_dump($tick(), $tick(), $tick2());
$fromCallable = Closure::fromCallable('call_user');
var_dump($fromCallable(fn() => 'from callable'));
var_dump((function () { return func_name_test(); })());
function func_name_test() { return 'nested'; }

