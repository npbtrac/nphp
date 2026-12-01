<?php
class A { public $a = 1; protected $b = 2; private $c = 3; public int $u; }
var_dump((array) new A, (array) null, (array) 1.5, (array) "s", (array) [1]);
$o = (object) ['x' => 1, 5 => 'five']; var_dump($o, $o->{'5'});
var_dump((object) 'str', (object) null);
$x = new stdClass; $x->{'7'} = 'seven'; var_dump((array) $x);
$add = fn($n) => fn($m) => $n + $m;
var_dump(10 |> $add(5));
var_dump([3, 1, 2] |> (function ($a) { return count($a); }));
class M { public function __invoke($v) { return "inv:$v"; } public static function st($v) { return "st:$v"; } }
var_dump("a" |> new M, "b" |> M::st(...), "c" |> [new M, '__invoke']);
