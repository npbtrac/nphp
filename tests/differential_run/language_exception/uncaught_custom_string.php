<?php
class E2 extends Exception { function __toString() { return "custom!"; } }
function f() { throw new E2("x"); }
f();
