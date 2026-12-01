<?php
function thr($m) { throw new RuntimeException($m); }
try { $x = [1, 2, thr("in args")]; } catch (Exception $e) { echo $e->getMessage(), "\n"; }
$v = null;
try { echo $v ?? throw new Exception("coalesce"); } catch (Exception $e) { echo $e->getMessage(), "\n"; }
function gen() { try { echo "t\n"; return; } catch (Exception $e) {} finally { echo "f\n"; } }
gen();
try { throw new Exception("a"); } catch (Exception $e) { echo "c\n"; } finally { echo "fin\n"; }
var_dump(new Exception("x") instanceof Throwable, new Error instanceof Stringable);
echo (new Exception("msg"))->getLine(), "\n";
throw new Exception("final", 0, new Error("cause"));
