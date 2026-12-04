<?php
// A parameter mismatch with a built-in interface's method is an error,
// even when its return type is tentative.
echo "declared at run time\n";
class Counter implements Countable
{
    public function count($mode) { return 0; }
}
