<?php
class K {
    private $log = [];
    function run($n) {
        foreach ([1, 2, 3] as $i) {
            try {
                try { if ($i == $n) throw new RangeException("r$i"); echo "ok $i\n"; }
                catch (RangeException $e) { echo "inner catch ", $e->getMessage(), "\n"; try { throw new LogicException("nested"); } catch (LogicException $e2) { echo "nested caught\n"; } continue; }
                finally { echo "inner fin $i\n"; }
            } finally { echo "outer fin $i\n"; }
        }
        return "done";
    }
}
echo (new K)->run(2), "\n";
function w() { while (true) { try { try { return "r"; } finally { echo "f1\n"; } } finally { echo "f2\n"; } } return "after break"; }
echo w(), "\n";
function z() { try { throw new Exception("lost"); } finally { echo "z\n"; } }
function y() { try { z(); } catch (Exception $e) { return $e->getLine(); } }
echo y(), "\n";
$e = new Exception("m");
$e2 = new Error("e", 5, $e);
echo $e2->getPrevious() === $e ? "same\n" : "diff\n";
echo $e->getFile() === __FILE__ ? "file ok\n" : "bad\n";
throw new ErrorException("ee");
