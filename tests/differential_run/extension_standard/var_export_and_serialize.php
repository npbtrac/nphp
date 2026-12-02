<?php
class A { public $a = 1; protected $b = [1, "x"]; private $c = null; public int $typed; }
enum E { case X; }
enum B: string { case Y = "y"; }
class S { public $keep = 1; public $drop = 2; protected $p = 3; private $q = 4; function __sleep() { return ["keep", "p", "q", "nope"]; } function __wakeup() { echo "wakeup\n"; } }
class M { public $data = []; function __serialize(): array { return ["d" => $this->data, 5]; } function __unserialize(array $d): void { echo "unserialize\n"; $this->data = $d; } }
class Ser implements Serializable { public $v = 3; function serialize() { return "v=" . $this->v; } function unserialize($s) { $this->v = substr($s, 2); } function __serialize(): array { return []; } function __unserialize(array $a): void {} }
class Dbg { public $x = 1; function __debugInfo() { return ["shown" => 2]; } }
$o = new stdClass; $o->p = 1.0; $o->q = new A;
var_export([1, "k" => [2, ["x'y\\"]], 1.0, -0.0, 1e100, "a\0b", $o, E::X, null, false, INF, NAN, 0.1, B::Y, [], new stdClass]); echo "\n";
echo var_export("x", true), "|", var_export(1.5, true), "\n";
$rec = new stdClass; $rec->self = $rec; var_export($rec); echo "\n";
print_r([1, "k" => [2, true, null, 1.5], new A, E::X, B::Y, [], new Dbg, 0.1 + 0.2]); echo "\n";
echo print_r("str", true), print_r(1.0, true), "\n";
$a = [1]; $a[] = &$a; print_r($a); echo "\n";
$cases = [1, 1.5, "x", true, null, ["a" => new A], E::X, B::Y, -0.0, 0.1, INF, -INF, new S, new M, PHP_INT_MIN, "ü"];
echo $ser = serialize($cases), "\n";
var_dump(unserialize($ser));
$obj = new stdClass; $obj->name = "o"; $arr = [$obj, $obj]; $ref = 5; $arr[] = &$ref; $arr[] = &$ref;
echo $s2 = serialize($arr), "\n"; $u = unserialize($s2); var_dump($u); $u[2] = 9; var_dump($u[3]); var_dump($u[0] === $u[1]);
foreach (['a:1:{i:0;i:1;', 'x', 'i:5', 's:5:"abc";', 'O:3:"Foo":1:{s:1:"a";i:1;}', 'b:2;', 'i:1;junk', 'a:1:{i:0;R:5;}', 'E:3:"E:Z";', 'E:3:"A:X";', ''] as $bad) { echo var_export($bad, true), ": "; var_dump(unserialize($bad)); }
var_dump(unserialize('O:1:"A":1:{s:1:"a";i:9;}', ['allowed_classes' => false]));
var_dump(unserialize(serialize(new Ser)));
var_dump(unserialize('a:1:{i:0;a:1:{i:0;a:0:{}}}', ['max_depth' => 2]));
try { serialize(function () {}); } catch (Exception $e) { echo $e->getMessage(), "\n"; }
var_dump(unserialize('S:3:"a\62c";'), unserialize('d:1.5e3;'), unserialize('i:-0;'));
