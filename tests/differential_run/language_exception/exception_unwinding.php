<?php
try { include __DIR__ . '/included/throwing_top_level.inc'; } catch (Exception $e) { echo $e->getMessage(), " ", $local, "\n"; echo $e->getTraceAsString(), "\n"; }
class M { function __get($n) { throw new Exception("get $n"); } }
try { $m = new M; echo $m->foo; } catch (Exception $e) { echo $e->getMessage(), "\n"; }
class S { function __toString() { return "custom!"; } }
class E2 extends Exception { function __toString() { return "custom!"; } }
function deep($n) { if ($n == 0) throw new E2("x"); deep($n - 1); }
try { deep(2); } catch (E2 $e) { echo count($e->getTrace()), "\n"; }
$arr = [new M, '__get'];
try { $arr('zz'); } catch (Exception $e) { echo $e->getMessage(), "\n"; }
function outer() { try { inner(); } finally { echo "outer finally\n"; } }
function inner() { throw new Error("err"); }
try { outer(); } catch (Error $e) { echo "caught ", $e->getMessage(), "\n"; }
function g() { include __DIR__ . "/included/throwing_function.inc"; }
try { g(); } catch (Exception $e) { var_dump($e->getTrace()); }
class D { function __destruct() { throw new Exception("from dtor"); } }
function leave() { $d = new D; }
try { leave(); } catch (Exception $e) { echo "caught ", $e->getMessage(), "\n"; }
outer();
