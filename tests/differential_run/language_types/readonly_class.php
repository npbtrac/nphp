<?php
readonly class Point {
    public function __construct(public int $x, public int $y) {}
    public function withX(int $x): static { return new static($x, $this->y); }
}
$p = new Point(1, 2);
var_dump($p, $p->withX(5));
try { $p->x = 3; } catch (Error $e) { echo $e->getMessage(), "\n"; }
try { $p->z = 3; } catch (Error $e) { echo $e->getMessage(), "\n"; }
class Typed { const int LIMIT = 10; const string NAME = "n"; }
var_dump(Typed::LIMIT, Typed::NAME);
const NOPE = "nope"; class Bad { const int X = NOPE; }
try { var_dump(Bad::X); } catch (TypeError $e) { echo $e->getMessage(), "\n"; }
class S { public static int $count = 0; public static ?string $label; }
S::$count = "7"; var_dump(S::$count);
try { S::$count = []; } catch (TypeError $e) { echo $e->getMessage(), "\n"; }
try { var_dump(S::$label); } catch (Error $e) { echo $e->getMessage(), "\n"; }
