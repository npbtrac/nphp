<?php
// The type of what a function that returns by reference gives is checked before
// PHP says it is no variable (Zend/tests/return_types/010.phpt).
$item = '5';
$list = ['7', 'x'];
function &give_int(&$x): int { return $x; }
function &give_null(array &$in) : ?array { return null; }
function &give_text(): int { return '12'; }
function &give_call(): int { return give_value(); }
function give_value() { return '34'; }
function &give_same(&$x): int { return give_ref($x); }
function &give_ref(&$x) { return $x; }
function &give_float(&$x): float { return $x[0]; }
function &end_early(): ?int { return null; }
$a =& give_int($item); var_dump($item, $a); $a = 9; var_dump($item);
var_dump(give_null($list));
var_dump(give_text());
var_dump(give_call());
$item = '77';
$b =& give_same($item); var_dump($item); $b = 3; var_dump($item);
$c =& give_float($list); var_dump($list);
var_dump(end_early());
$f = function &(): int { return '1' . '2'; };
var_dump($f());
$g = fn &(): int => '1' . '3';
var_dump($g());
$h = fn &($x): int => $x;
var_dump($h('14'));
function &no_end(): int { if (rand(1,2) > 5) { return 1; } }
set_error_handler(function ($l, $m) { echo "[$m]\n"; return true; });
var_dump(give_text());
function &give_list(): int { return []; }
give_list();
