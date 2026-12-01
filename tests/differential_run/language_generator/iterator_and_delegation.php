<?php
class Coll implements IteratorAggregate {
    private $items = ['a' => 1, 'b' => 2];
    public function getIterator(): Iterator { return new ArrIt($this->items); }
}
class ArrIt implements Iterator {
    private $k; private $i = 0;
    public function __construct(private array $a) { $this->k = array_keys_ok($a); }
    public function current(): mixed { echo "[current]"; return $this->a[$this->k[$this->i]]; }
    public function key(): mixed { echo "[key]"; return $this->k[$this->i]; }
    public function next(): void { echo "[next]"; $this->i++; }
    public function rewind(): void { echo "[rewind]"; $this->i = 0; }
    public function valid(): bool { echo "[valid]"; return $this->i < count($this->k); }
}
function array_keys_ok($a) { $r = []; foreach ($a as $k => $v) $r[] = $k; return $r; }
foreach (new Coll as $k => $v) echo " $k=$v\n";
foreach (new ArrIt([5, 6]) as $v) echo " $v\n";
class Tree {
    public function __construct(public $v, public array $kids = []) {}
    public function walk() { yield $this->v; foreach ($this->kids as $kid) yield from $kid->walk(); }
}
$t = new Tree(1, [new Tree(2, [new Tree(3)]), new Tree(4)]);
foreach ($t->walk() as $k => $v) echo "$k:$v ";
echo "\n";
$gen = (function () { $x = yield; echo "received $x\n"; })();
$gen->send("first");
var_dump($gen->valid());
function g() { yield 1; yield 2; }
foreach (g() as $a) foreach (g() as $b) echo "$a$b ";
echo "\n";
function nothing() { return 5; yield; }
$n = nothing(); var_dump($n->valid(), $n->getReturn());
function fin() { try { yield 1; return 2; } finally { echo "fin runs\n"; } }
$f = fin(); foreach ($f as $v) echo "v=$v\n"; var_dump($f->getReturn());
function bad() { yield 1; throw new RuntimeException("bad"); }
$b = bad(); $b->current();
try { $b->next(); } catch (RuntimeException $e) { echo $e->getMessage(), "\n", $e->getTraceAsString(), "\n"; }
var_dump($b->valid());
try { (function() { yield; })()->getReturn(); } catch (Exception $e) { echo $e->getMessage(), "\n"; }
$self = (function () { yield 1; })();
function args($a, $b) { return "$a-$b"; }
function gy() { echo args(yield 1, yield 2), "\n"; }
$g = gy(); foreach ($g as $k => $v) { echo "y$v "; }
function kv() { yield from ['x' => 1]; yield 2; yield from g(); yield 3; }
foreach (kv() as $k => $v) echo "$k=>$v ";
echo "\n";
$g = g(); foreach ($g as $v) { break; } foreach ($g as $v) echo "again $v\n";
