<?php
// Enum cases are created when first used, each one (a backed enum's all
// at its first constant read), so object ids follow PHP's.
enum Suit {
    case Hearts;
    case Spades;
    case Clubs;
}
enum Level: int {
    case Low = 1;
    case High = 10;
}
enum Broken: int {
    case First = 1;
    case Second = 1;
}
$first = new stdClass;
var_dump(spl_object_id($first));
var_dump(spl_object_id(Suit::Clubs));
$second = new stdClass;
var_dump(spl_object_id($second));
var_dump(spl_object_id(Suit::Hearts));
var_dump(array_map('spl_object_id', Suit::cases()));
var_dump(spl_object_id(Level::High), spl_object_id(Level::Low));
var_dump(Level::from(10) === Level::High, Level::tryFrom(3));
var_dump(Suit::Spades, Level::Low);
var_dump(new stdClass);
try {
    var_dump(Broken::tryFrom('text'));
} catch (TypeError $e) {
    echo get_class($e), ': ', $e->getMessage(), "\n";
}
for ($attempt = 0; $attempt < 2; $attempt++) {
    try {
        var_dump(Broken::First);
    } catch (Error $e) {
        echo $e->getMessage(), "\n";
    }
}
try {
    Broken::from(5);
} catch (Error $e) {
    echo $e->getMessage(), ' at line ', $e->getLine(), "\n";
}
var_dump(spl_object_id(new stdClass));
