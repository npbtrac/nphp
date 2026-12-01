<?php
class D { function __destruct() { throw new Exception("from dtor"); } }
function f() { $d = new D; }
try { f(); } catch (Exception $e) { echo "caught ", $e->getMessage(), "\n"; }
class S { function __toString() { throw new Exception("tostr"); } }
try { echo new S; } catch (Exception $e) { echo "caught ", $e->getMessage(), "\n"; }
try { new Exception(1, 2, 3); } catch (TypeError $e) { echo $e->getMessage(), "\n"; }
try { new Exception([]); } catch (TypeError $e) { echo $e->getMessage(), "\n"; }
try { new Exception(code: "x"); } catch (TypeError $e) { echo $e->getMessage(), "\n"; }
$e = new Exception(previous: new Error("p"), message: "m");
echo $e->getPrevious()->getMessage(), $e->getMessage(), "\n";
try { (new Exception)->getMessage(1); } catch (ArgumentCountError $e) { echo $e->getMessage(), "\n"; }
echo 1;
