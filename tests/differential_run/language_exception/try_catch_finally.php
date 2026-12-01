<?php
function f() { try { return "try"; } finally { echo "f-finally\n"; } }
echo f(), "\n";
function g() { try { throw new Exception("e"); } finally { return "finally wins"; } }
echo g(), "\n";
function h() { try { try { return 1; } finally { echo "inner\n"; } } finally { echo "outer\n"; } }
echo h(), "\n";
for ($i = 0; $i < 3; $i++) {
    try { if ($i == 1) continue; if ($i == 2) break; echo "body $i\n"; } finally { echo "fin $i\n"; }
}
foreach ([1, 2] as $v) { try { try { if ($v == 2) break; } finally { echo "a$v\n"; } } finally { echo "b$v\n"; } }
try { try { throw new LogicException("l"); } catch (RuntimeException $e) { echo "wrong\n"; } } catch (LogicException | TypeError $e) { echo "right ", $e->getMessage(), "\n"; }
try { throw new DomainException("d"); } catch (Exception) { echo "no var\n"; }
try { try { throw new Exception("first"); } catch (Exception $e) { throw new RuntimeException("second", 3, $e); } } catch (Exception $e) { echo $e->getMessage(), " ", $e->getCode(), " ", $e->getPrevious()->getMessage(), "\n"; }
try { undefined_fn(); } catch (Error $e) { echo $e->getMessage(), " line ", $e->getLine(), "\n"; }
try { echo 1 % 0; } catch (DivisionByZeroError $e) { echo $e->getMessage(), "\n"; }
try { throw new Exception("x"); } catch (NoSuchClass $e) { echo "no\n"; } catch (Exception $e) { echo "yes\n"; }
function k() { try { throw new Exception("k"); } finally { echo "k finally\n"; } }
try { k(); } catch (Exception $e) { echo "caught ", $e->getMessage(), "\n"; }
try { try { throw new Exception("a"); } finally { throw new Exception("b"); } } catch (Exception $e) { echo $e->getMessage(), " prev=", ($e->getPrevious() === null ? "null" : "set"), "\n"; }
$r = (function () { foreach ([1,2,3] as $x) { try { if ($x == 2) return $x; } finally { echo "loopfin $x\n"; } } })();
echo $r, "\n";
