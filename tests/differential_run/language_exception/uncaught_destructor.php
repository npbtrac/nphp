<?php
class D { function __destruct() { echo "dtor $this->n\n"; } function __construct(public $n) {} }
$x = new D(1);
function f() { $y = new D(2); throw new Exception("e"); }
f();
