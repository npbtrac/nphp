<?php
// The engine's and SPL's interfaces declare their methods, with PHP 8.1+'s
// tentative return types: an override without a compatible return type
// gets a deprecation (none with #[\ReturnTypeWillChange]).
echo "start\n";
class TypedList extends ArrayIterator {
    function current() { return parent::current(); }
    #[\ReturnTypeWillChange]
    function key() { return parent::key(); }
}
class CountedList extends ArrayIterator implements Countable {
    function count() { return 1; }
}
class Seeker implements SeekableIterator {
    private $position = 0;
    function seek(int $offset): void { $this->position = $offset; }
    function current(): mixed { return $this->position; }
    function key(): mixed { return $this->position; }
    function next(): void { $this->position++; }
    function rewind(): void { $this->position = 0; }
    function valid(): bool { return $this->position < 3; }
}
class Watcher implements SplObserver {
    function update(SplSubject $subject): void {}
}
class Encoded implements JsonSerializable {
    function jsonSerialize() { return [1]; }
}
class Counted implements Countable {
    function count(): string { return "1"; }
}
abstract class BaseAggregate implements IteratorAggregate {}
class ChildAggregate extends BaseAggregate {
    function getIterator(): Iterator { return new ArrayIterator([1, 2]); }
}
class OldSerial implements Serializable {
    function serialize() { return ''; }
    function unserialize($data) {}
}
class InheritsSerial extends OldSerial {}
class NewSerial implements Serializable {
    function serialize() { return ''; }
    function unserialize($data) {}
    function __serialize(): array { return []; }
    function __unserialize(array $data): void {}
}
class Text { function __toString() { return 'text'; } }
interface Named { function __toString(): string; }
class DateLike implements IteratorAggregate {
    function getIterator(): Traversable { yield 1; }
}
var_dump(new Text instanceof Stringable, class_implements('Named'));
var_dump(json_encode(new Encoded), count(new Counted), iterator_to_array(new ChildAggregate));
var_dump(iterator_to_array(new Seeker), iterator_to_array(new DateLike));
var_dump((new ReflectionMethod('Countable', 'count'))->hasTentativeReturnType());
var_dump((string) (new ReflectionMethod('Iterator', 'current'))->getTentativeReturnType());
var_dump((new ReflectionMethod('Iterator', 'current'))->getReturnType());
var_dump((new ReflectionMethod('Stringable', '__toString'))->hasReturnType());
var_dump((new ReflectionMethod('ArrayIterator', 'count'))->hasTentativeReturnType());
var_dump(array_map(fn ($method) => $method->name, (new ReflectionClass('SeekableIterator'))->getMethods()));
var_dump(array_map(fn ($method) => $method->class . '::' . $method->name, (new ReflectionClass('ArrayAccess'))->getMethods()));
var_dump((new ReflectionClass('ArrayAccess'))->isInternal(), (new ReflectionClass('Iterator'))->getExtensionName());
var_dump(class_implements('Stringable'), class_implements('BackedEnum'));
echo new ReflectionMethod('Iterator', 'key');
foreach (new TypedList([1]) as $item) { var_dump($item); }
echo "end\n";
