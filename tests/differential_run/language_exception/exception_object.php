<?php
class MyEx extends Exception {
    public $extra = 5;
    public function __construct($m, private $tag = "t") { parent::__construct($m, 42); }
}
class A { function run($x) { throw new MyEx("boom"); } static function st($a, $b) { (new A)->run([1]); } }
try { A::st(1, "two"); } catch (MyEx $e) {
    echo $e->getCode(), "\n";
    echo $e->getTraceAsString(), "\n";
    var_dump($e->getTrace());
    var_dump($e);
    echo $e, "\n";
}
$e = new ErrorException("ee", 1, E_WARNING, "file.php", 7);
echo $e->getSeverity(), $e->getFile(), $e->getLine(), "\n";
var_dump($e);
try { clone $e; } catch (Error $x) { echo $x->getMessage(), "\n"; }
$c = function ($a) { throw new Exception("in closure"); };
try { $c(5); } catch (Exception $e) { echo $e->getTraceAsString(), "\n"; }
A::st(2, 3);
