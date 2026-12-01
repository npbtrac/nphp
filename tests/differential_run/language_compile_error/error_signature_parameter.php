<?php
class A { public function f(int $a, $b = 1): string { return ""; } }
class B extends A { public function f(string $a): string { return ""; } }
