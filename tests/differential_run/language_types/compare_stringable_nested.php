<?php
// An object with __toString() compared with a string is its string, also
// inside arrays and objects, and in the built-ins that compare loosely
// (php-src's zend_compare() casts it).
class Stamp
{
    public function __construct(public string $text) {}
    public function __toString(): string { return $this->text; }
}
class Holder
{
    public function __construct(public $value) {}
}
class Thrower
{
    public function __toString(): string { throw new Exception('boom'); }
}
$stamp = new Stamp('2026-12-04 13:36:23');
var_dump('2026-12-04 13:36:23' == $stamp, $stamp == '2026-12-04 13:36:23');
var_dump(['a' => '2026-12-04 13:36:23'] == ['a' => $stamp]);
var_dump(['a' => 1, 'b' => '2026-12-04 13:36:23'] == ['b' => $stamp, 'a' => 1]);
var_dump([[$stamp]] != [['nope']], [$stamp] <=> ['2026-12-04 13:36:24'], [$stamp] < ['z']);
var_dump(new Holder($stamp) == new Holder('2026-12-04 13:36:23'));
var_dump([new stdClass()] == ['x'], [new DateTime('2026-12-04')] == ['2026-12-04']);
try {
    var_dump([new Thrower()] == ['x']);
} catch (Exception $exception) {
    echo 'caught ', $exception->getMessage(), "\n";
}
switch ([$stamp]) {
    case ['2026-12-04 13:36:23']:
        echo "switch matched\n";
        break;
    default:
        echo "switch default\n";
}
var_dump(in_array('b', [new Stamp('a'), new Stamp('b')]));
var_dump(array_search('b', [new Stamp('a'), new Stamp('b')]));
var_dump(in_array(['b'], [[new Stamp('b')]]));
$sorted_items = [new Stamp('c'), 'b', new Stamp('a')];
sort($sorted_items);
var_dump(array_map('strval', $sorted_items));
var_dump(array_keys([new Stamp('x'), 'x', 1], 'x'));
try {
    var_dump(in_array('x', [new Thrower()]));
} catch (Exception $exception) {
    echo 'caught ', $exception->getMessage(), "\n";
}
