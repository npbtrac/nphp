<?php
// The Reflection `__toString()` exports of user code (paths shortened to
// the file name).
namespace App\Export;

const LIMIT_VALUE = 5;

interface Shape
{
    const SIDE_COUNT = 0;

    public function computeArea(): float;
}

/**
 * A base class.
 */
abstract class BaseShape implements Shape
{
    protected static int $createdCount = 0;
    private $secretValue = 'hidden';

    public function computeArea(): float
    {
        return 0.0;
    }

    abstract protected function describeShape(string $prefix = 'shape', int ...$extraItems): string;

    private function hideThis() {}

    public static function countShapes(): int
    {
        return static::$createdCount;
    }
}

final class Square extends BaseShape
{
    const SIDE_COUNT = 4;
    final public const string UNIT_NAME = 'cm';
    protected const ITEM_LIST = [1, 2];

    /** The side's length. */
    public float $sideLength = 1.5;
    public readonly array $tagItems;
    public ?Square $parentSquare = null;
    public private(set) string $labelText = "a\nb";
    public $plainValue;
    public static $sharedValue = 5;

    public function __construct(float $sideLength, public int $colorCode = 0xff)
    {
        $this->sideLength = $sideLength;
        $this->tagItems = [];
    }

    public function computeArea(): float
    {
        return $this->sideLength ** 2;
    }

    protected function describeShape(string $prefix = 'shape', int ...$extraItems): string
    {
        return $prefix;
    }

    public function count(): int
    {
        return 4;
    }

    public function findValue(array $optionItems = ['a' => 1, 'b' => [true, null]], $unitName = self::UNIT_NAME, ?\Closure $callback = null, $modeValue = LIMIT_VALUE, float $ratioValue = 2.0) {}
}

enum Suit: string
{
    case Hearts = 'H';
    case Spades = 'S';
    const Wild = self::Spades;

    public function describeColor(): string
    {
        return 'red';
    }
}

enum Direction
{
    case Up;
}

trait Greeting
{
    public $greetingText = 'hi';

    public function sayHello() {}
}

#[\Attribute(\Attribute::TARGET_ALL)]
class Tag
{
    public function __construct(public $labelValue = null, public $extraValue = null) {}
}

#[Tag('first', extraValue: [1, 'two' => 2.5])]
#[Tag]
function helperFunction(int $countValue, string &$textValue = 'x', \Countable|array $itemList = []): ?string
{
    static $callCount = 0;
    return null;
}

function printExport(string $exportText): void
{
    echo str_replace(__FILE__, basename(__FILE__), $exportText), "\n";
}

printExport(new \ReflectionClass(Shape::class));
printExport(new \ReflectionClass(BaseShape::class));
printExport(new \ReflectionClass(Square::class));
// An enum's own methods and properties (`cases()`, `$name`) aren't built
// in yet: only its constants are shown.
foreach ((new \ReflectionEnum(Suit::class))->getReflectionConstants() as $constant) {
    printExport($constant);
}
printExport(new \ReflectionClass(Greeting::class));
$square = new Square(2.0);
$square->dynamicValue = 1;
printExport(@new \ReflectionObject($square));
printExport(new \ReflectionFunction('App\Export\helperFunction'));
printExport(new \ReflectionMethod(Square::class, 'findValue'));
printExport(new \ReflectionMethod(Square::class, 'countShapes'));
printExport(new \ReflectionMethod(Square::class, '__construct'));
foreach ((new \ReflectionMethod(Square::class, 'findValue'))->getParameters() as $parameter) {
    printExport($parameter);
}
foreach ((new \ReflectionClass(Square::class))->getProperties() as $property) {
    printExport($property);
}
foreach ((new \ReflectionClass(Square::class))->getReflectionConstants() as $constant) {
    printExport($constant);
}
foreach ((new \ReflectionFunction('App\Export\helperFunction'))->getAttributes() as $attribute) {
    printExport($attribute);
}
$offset = 3;
$closure = function (int $value) use ($offset): int {
    static $calls = 0;
    return $value + $offset;
};
printExport(new \ReflectionFunction($closure));
printExport(new \ReflectionFunction(fn () => 1));
printExport(new \ReflectionConstant('App\Export\LIMIT_VALUE'));
printExport(new \ReflectionConstant('E_ALL'));
printExport(new \ReflectionFunction('strlen'));
