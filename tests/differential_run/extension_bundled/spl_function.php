<?php
interface I1{} interface I2 extends I1{} interface I3{} trait T1{} trait T2{}
class P implements I3{use T2;}
class C extends P implements I2, Countable { use T1; function count():int{return 0;} }
print_r(class_implements("C")); print_r(class_parents(new C)); print_r(class_uses("C"));
var_dump(class_implements("Nope"), class_implements("Nope2", false), class_parents("Generator"));
print_r(class_implements("Generator"));
enum E: string implements JsonSerializable { case A="a"; function jsonSerialize():mixed{return 1;} }
print_r(class_implements("E")); print_r(class_implements(E::A));
class S { function __toString(){return "";} } class S2 extends S implements Countable { function count():int{return 0;} }
print_r(class_implements("S2"));
interface J extends Countable, Stringable {} print_r(class_implements("J")); print_r(class_parents("J"));
print_r(class_parents(new InvalidArgumentException)); print_r(class_implements("InvalidArgumentException"));
try { class_implements(5); } catch (Throwable $e) { echo get_class($e),": ",$e->getMessage(),"\n"; }
spl_autoload_register(function ($c) { echo "autoload $c\n"; });
var_dump(class_implements("Lazy"), class_implements("Lazy", false));
$a = new stdClass; $b = new stdClass;
var_dump(spl_object_id($a), spl_object_id($b), spl_object_hash($a), strlen(spl_object_hash($b)));
function g(){ yield null=>1; yield 1.5=>2; yield true=>3; yield "7"=>4; yield 2.0=>5; }
var_dump(iterator_to_array(g()), iterator_to_array(g(), false), iterator_count(g()));
function h(){ yield [1]=>1; } try { iterator_to_array(h()); } catch (Throwable $e) { echo get_class($e),": ",$e->getMessage(),"\n"; }
function o(){ yield new stdClass=>1; } try { iterator_to_array(o()); } catch (Throwable $e) { echo get_class($e),": ",$e->getMessage(),"\n"; }
var_dump(iterator_to_array([3=>"a","x"=>"b"], false), iterator_to_array([3=>"a"]), iterator_count([1,2]));
var_dump(iterator_apply(g(), function(){ static $n=0; return ++$n < 2; }));
var_dump(iterator_apply(g(), function($x, $y){ echo "$x $y\n"; return true; }, [1, 2]));
try { iterator_apply(g(), "strlen", [1,2]); } catch (Throwable $e) { echo get_class($e),": ",$e->getMessage(),"\n"; }
class Agg implements IteratorAggregate { function getIterator(): Iterator { return g(); } }
var_dump(iterator_count(new Agg));
class BadAgg implements IteratorAggregate { function getIterator(): Traversable { return new BadAgg; } }
class Bad2 implements IteratorAggregate { #[\ReturnTypeWillChange] function getIterator() { return 5; } }
try { iterator_count(new Bad2); } catch (Throwable $e) { echo get_class($e),": ",$e->getMessage(),"\n"; }
$gen = g(); foreach ($gen as $v) {} try { iterator_to_array($gen); } catch (Throwable $e) { echo get_class($e),": ",$e->getMessage(),"\n"; }
var_dump(interface_exists('SplObserver'), interface_exists('RecursiveIterator'));
class Obs implements SplObserver { function update(SplSubject $s): void {} }
print_r(class_implements('Obs'));
