<?php
// A class implementing a built-in interface must implement its methods.
echo "declared at run time\n";
class Store implements ArrayAccess, Countable
{
    public function count(): int { return 0; }
}
