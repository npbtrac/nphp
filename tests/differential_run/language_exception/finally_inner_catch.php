<?php
// An exception caught inside a finally block keeps the exception that the
// finally block was running for: it is thrown on at the end of the block.
class Temp { function __destruct() { throw new RuntimeException('from destructor'); } }
function make_temp(): Temp { return new Temp; }
function run_plain() {
    try { throw new LogicException('outer'); }
    finally { try { throw new DomainException('inner'); } catch (DomainException) { echo "inner caught\n"; } }
}
try { run_plain(); } catch (Exception $e) { echo "1: ", get_class($e), " ", $e->getMessage(), "\n"; }
function run_destructor() {
    try { make_temp(); echo "after\n"; }
    finally { try { throw new DomainException('inner'); } catch (DomainException) { echo "inner caught\n"; } }
}
try { run_destructor(); } catch (Exception $e) { echo "2: ", get_class($e), " ", $e->getMessage(), "\n"; }
function run_destructor_plain_finally() {
    try { make_temp(); echo "after\n"; }
    finally { echo "finally only\n"; }
}
try { run_destructor_plain_finally(); } catch (Exception $e) { echo "3: ", get_class($e), " ", $e->getMessage(), "\n"; }
function run_destructor_call_in_finally() {
    try { make_temp(); }
    finally { strlen('x'); echo "called\n"; }
}
try { run_destructor_call_in_finally(); } catch (Exception $e) { echo "4: ", get_class($e), " ", $e->getMessage(), "\n"; }
