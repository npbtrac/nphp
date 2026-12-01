<?php
$a = 1;
$r = eval('$b = $a + 1; return $b * 10;');
var_dump($r, $b);
var_dump(eval('echo "x\n";'));
function f() { $local = 5; eval('$local++; function inside() { return "inside"; }'); return $local; }
var_dump(f(), inside());
function get_class_ok($e) { return $e::class; }
eval('class Ev { }'); var_dump(new Ev);
try { eval('throw new Exception("from eval");'); } catch (Exception $e) { echo $e->getMessage(), " ", $e->getFile(), ":", $e->getLine(), "\n"; }
eval('echo $undefined_in_eval;');
echo "\n";
eval('echo __FILE__, " ", __LINE__, "\n";');
$name = 'dyn'; $$name = 'value'; var_dump($dyn, $$name);
$arr = 'list'; ${$arr}[] = 1; ${$arr}[] = 2; var_dump($list);
$k = 'count'; $$k = 0; $$k++; $$k += 5; var_dump($count);
var_dump(isset($$name), isset($$nope), $$nope ?? 'default');
unset($$name); var_dump(isset($dyn));
echo $$missing;
$obj = 'o'; $$obj = new stdClass; $$obj->p = 1; var_dump($o);
function g() { $x = 'y'; $$x = 3; return $y; } var_dump(g());
var_dump(compact('a', 'b', 'nothere'));
var_dump(extract(['e1' => 1, 'e2' => 2])); var_dump($e1, $e2);
eval('trigger_error("warn from eval", E_USER_WARNING);');
