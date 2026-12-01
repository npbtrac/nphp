<?php
spl_autoload_register(function ($c) { echo "autoload($c)\n"; if ($c === 'Auto') { eval('class Auto { const X = 1; static function m() { return "m"; } }'); } });
var_dump(class_exists('Nope'), class_exists('Nope2', false));
var_dump(Auto::X, Auto::m());
try { new Missing(); } catch (Error $e) { echo $e->getMessage(), "\n"; }
function f($a, $b = 2) { var_dump(func_num_args(), func_get_args(), func_get_arg(0)); }
f(1); f(1, 2, 3);
var_dump(call_user_func('strrev_ok', 'abc'), call_user_func_array(fn($x, $y) => $x . $y, ['y' => 'Y', 'x' => 'X']));
function strrev_ok($s) { return "<$s>"; }
var_dump(is_callable('f'), is_callable('nope'), function_exists('F'), function_exists('var_dump'));
class P { public $pub = 1; protected $pro = 2; private $pri = 3; function m() {} static function s() {} private function hidden() {} function vars() { return get_object_vars($this); } }
class C extends P { function who() { return get_called_class(); } }
$c = new C;
var_dump(get_class($c), get_parent_class($c), get_parent_class('P'), $c->who(), is_a($c, 'P'), is_a('C', 'P'), is_a('C', 'P', true), is_subclass_of($c, 'C'), is_subclass_of('C', 'P'));
var_dump(method_exists($c, 'M'), method_exists('C', 'hidden'), property_exists('C', 'pri'), property_exists($c, 'pub'), get_object_vars($c), $c->vars(), get_class_methods('C'));
var_dump(define('MYCONST', 5), MYCONST, defined('MYCONST'), constant('MYCONST'), constant('Auto::X'));
var_dump(define('MYCONST', 6));
class_alias('C', 'Alias'); var_dump(new Alias instanceof C, get_class(new Alias));
var_dump(gettype(1.5), gettype(null), get_debug_type(1.5), get_debug_type($c), gc_collect_cycles());
var_dump(spl_autoload_functions());
var_dump(interface_exists('Iterator'), trait_exists('C'), enum_exists('C'), class_exists('Iterator'));
