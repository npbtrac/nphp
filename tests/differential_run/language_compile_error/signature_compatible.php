<?php
interface Shape { public function area(): float; public function scale(int|float $by): static; }
abstract class Base implements Shape { abstract public function name(?string $prefix = null): string; }
final class Square extends Base {
    public function __construct(private float $side) {}
    public function area(): float { return $this->side ** 2; }
    public function scale(int|float|string $by): self { return new self($this->side * (float) $by); }
    public function name(?string $prefix = null, string ...$extra): string { return ($prefix ?? '') . "square"; }
}
class Dbg { public $hidden = 1; public function __debugInfo() { return ['shown' => 2, 0 => 'zero']; } }
$s = new Square(2);
var_dump($s->scale(2)->area(), $s->name("a "), new Dbg);
