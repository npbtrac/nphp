<?php
interface HasColor { public function color(); }
trait Describes { public function describe() { return $this->name . ' is ' . $this->color(); } }
enum Suit: string implements HasColor {
    use Describes;
    case Hearts = 'H';
    case Spades = 'S';
    const Wild = self::Spades;
    public function color() { return match ($this) { self::Hearts => 'Red', self::Spades => 'Black' }; }
    public static function fromChar($char) { return self::tryFrom($char) ?? self::Wild; }
}
enum Level: int { case Low = 1; case High = 10; }
enum Plain { case One; case Two; }
var_dump(Suit::Hearts->describe(), Suit::fromChar('X'), Suit::Wild->value);
var_dump(Level::from('10'), Level::tryFrom(5), Level::from(1.0), Plain::cases());
var_dump(Suit::Hearts instanceof HasColor, Suit::Hearts instanceof UnitEnum, Plain::One instanceof BackedEnum);
var_dump(Plain::One === Plain::One, Plain::One == Plain::Two, Plain::One < Plain::Two, Plain::One == 'One');
$map = [Plain::One->name => 1];
var_dump($map, Suit::Spades->name);
var_dump(Level::High);

