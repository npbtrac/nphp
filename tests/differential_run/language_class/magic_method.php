<?php
class Magic {
    private $data = [];
    public function __get($name) { echo "get $name\n"; return $this->data[$name] ?? null; }
    public function __set($name, $value) { echo "set $name\n"; $this->data[$name] = $value; }
    public function __isset($name) { echo "isset $name\n"; return isset($this->data[$name]); }
    public function __unset($name) { echo "unset $name\n"; unset($this->data[$name]); }
    public function __call($name, $args) { echo "call $name(" . implode_test($args) . ")\n"; return 42; }
    public static function __callStatic($name, $args) { echo "callStatic $name\n"; return 7; }
    public function __toString() { return "Magic!"; }
}
function implode_test($args) { $out = ''; foreach ($args as $k => $v) { $out .= "$k=$v,"; } return $out; }
$m = new Magic;
$m->a = 1;
echo $m->a, "\n";
var_dump(isset($m->a), isset($m->b));
var_dump($m->b ?? "dflt");
unset($m->a);
var_dump($m->doIt(1, 2));
var_dump(Magic::stat());
echo $m, "\n";
echo "str: $m\n";
$s = (string) $m;
var_dump($s . "x");
$m->counter = 5;
$m->counter++;
$m->counter .= "z";
var_dump($m->counter);
$m->arr = [];
$m->arr[] = 1;
class D { public $n; function __construct($n) { $this->n = $n; echo "make $n\n"; } function __destruct() { echo "destroy {$this->n}\n"; } }
function scope() { $x = new D(1); echo "in scope\n"; }
scope();
$y = new D(2);
$y = null;
new D(3);
$z = new D(4);
$w = new D(5);
echo "end\n";
