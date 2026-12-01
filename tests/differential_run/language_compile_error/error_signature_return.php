<?php
interface I { public function m(): int; }
class C implements I { public function m(): string { return ""; } }
