<?php
// Attributes through Reflection, PHP's own attribute classes, and the enum
// reflectors.
namespace App\Routing;

use Attribute;

#[Attribute(Attribute::TARGET_CLASS | Attribute::TARGET_METHOD)]
final class Route
{
    public function __construct(
        public string $path,
        public array $methodItems = ['GET'],
        public ?string $routeName = null,
    ) {}
}

#[Attribute(Attribute::TARGET_ALL | Attribute::IS_REPEATABLE)]
class Tag
{
    public function __construct(public string $label = 'none') {}
}

#[Attribute(Attribute::TARGET_PROPERTY)]
class Column
{
    public function __construct(public string $columnName, public int $columnSize = 255) {}
}

#[Attribute(Attribute::TARGET_PARAMETER)]
class Inject
{
    public function __construct(public string $serviceName) {}
}

#[Attribute]
class Marker {}

class Unmarked {}

interface Taggable {}

#[Attribute]
class SpecialTag extends Tag implements Taggable {}

#[Route('/users', routeName: 'users')]
#[Tag('first'), Tag(label: 'second')]
#[SpecialTag]
class UserController
{
    #[Column('user_name', columnSize: 80)]
    #[Tag]
    public string $userName = '';

    #[Tag('constant')]
    public const LIMIT = 10 * 2;

    #[Route('/users/{id}', ['GET', 'HEAD'])]
    #[Deprecated('use show() instead', since: '2.0')]
    public function legacyShow(#[Inject('db')] $connection, #[\SensitiveParameter] string $secretKey = '') {}

    #[Marker]
    #[Unmarked]
    #[Missing\Thing(1)]
    public function brokenAttributes() {}

    #[Column('wrong_target')]
    public function misplaced() {}

    #[Route('/a'), Route('/b')]
    public function repeated() {}

    public function __construct(
        #[Column('promoted')] #[Inject('cache')] public string $promotedValue = '',
    ) {}
}

#[Tag('function')]
function helperFunction(#[Tag('parameter')] int $countValue) {}

function describeAttributes(array $attributeItems): void
{
    foreach ($attributeItems as $attributeItem) {
        echo get_class($attributeItem), ' ', $attributeItem->name, ' target=', $attributeItem->getTarget(),
            ' repeated=', var_export($attributeItem->isRepeated(), true), ' args=', json_encode($attributeItem->getArguments()), "\n";
    }
}

echo "--- classes\n";
$controllerClass = new \ReflectionClass(UserController::class);
describeAttributes($controllerClass->getAttributes());
describeAttributes($controllerClass->getAttributes(Tag::class));
describeAttributes($controllerClass->getAttributes('app\routing\route'));
describeAttributes($controllerClass->getAttributes(Tag::class, \ReflectionAttribute::IS_INSTANCEOF));
describeAttributes($controllerClass->getAttributes(Taggable::class, \ReflectionAttribute::IS_INSTANCEOF));
var_dump($controllerClass->getAttributes('Nothing'), (new \ReflectionClass(Tag::class))->getAttributes()[0]->getArguments());
$routeObject = $controllerClass->getAttributes(Route::class)[0]->newInstance();
print_r($routeObject);
var_dump(array_map(fn ($tagAttribute) => $tagAttribute->newInstance()->label, $controllerClass->getAttributes(Tag::class)));
var_dump(get_class($controllerClass->getAttributes(SpecialTag::class)[0]->newInstance()));

echo "--- members\n";
$showMethod = $controllerClass->getMethod('legacyShow');
describeAttributes($showMethod->getAttributes());
print_r($showMethod->getAttributes(\Deprecated::class)[0]->newInstance());
var_dump($showMethod->isDeprecated());
foreach ($showMethod->getParameters() as $parameter) {
    describeAttributes($parameter->getAttributes());
}
var_dump($showMethod->getParameters()[0]->getAttributes()[0]->newInstance()->serviceName);
$nameProperty = $controllerClass->getProperty('userName');
describeAttributes($nameProperty->getAttributes());
print_r($nameProperty->getAttributes(Column::class)[0]->newInstance());
describeAttributes($controllerClass->getReflectionConstant('LIMIT')->getAttributes());
describeAttributes($controllerClass->getProperty('promotedValue')->getAttributes());
describeAttributes($controllerClass->getConstructor()->getParameters()[0]->getAttributes());
$helperFunction = new \ReflectionFunction('App\Routing\helperFunction');
describeAttributes($helperFunction->getAttributes());
describeAttributes($helperFunction->getParameters()[0]->getAttributes());
$closure = #[Tag('closure')] fn (#[Tag('closure parameter')] $value) => $value;
describeAttributes((new \ReflectionFunction($closure))->getAttributes());
describeAttributes((new \ReflectionFunction($closure))->getParameters()[0]->getAttributes());
describeAttributes((new \ReflectionClass(\Deprecated::class))->getAttributes());
describeAttributes((new \ReflectionMethod(\ArrayIterator::class, 'count'))->getAttributes());

echo "--- newInstance errors\n";
$brokenItems = $controllerClass->getMethod('brokenAttributes')->getAttributes();
$failingCalls = [
    fn () => $brokenItems[0]->newInstance(),
    fn () => $brokenItems[1]->newInstance(),
    fn () => $brokenItems[2]->newInstance(),
    fn () => $controllerClass->getMethod('misplaced')->getAttributes()[0]->newInstance(),
    fn () => $controllerClass->getMethod('repeated')->getAttributes()[0]->newInstance(),
    fn () => $controllerClass->getAttributes(flags: 5),
    fn () => $controllerClass->getAttributes('Missing\Base', \ReflectionAttribute::IS_INSTANCEOF),
];
foreach ($failingCalls as $failingCall) {
    try {
        var_dump($failingCall());
    } catch (\Throwable $error) {
        echo get_class($error), ': ', $error->getMessage(), "\n";
    }
}
var_dump(get_class($brokenItems[0]->newInstance()));

namespace App\Status;

enum Suit: string
{
    case Hearts = 'H';
    case Spades = 'S';
    const Wild = self::Spades;

    public function color(): string { return 'red'; }
}

enum Direction
{
    case Up;
    case Down;
}

echo "--- enums\n";
$suitEnum = new \ReflectionEnum(Suit::class);
var_dump($suitEnum->isBacked(), (string) $suitEnum->getBackingType(), $suitEnum->hasCase('Hearts'), $suitEnum->hasCase('Wild'), $suitEnum->isEnum(), $suitEnum->isFinal());
var_dump(array_map(fn ($case) => get_class($case) . ' ' . $case->name . '=' . $case->getBackingValue(), $suitEnum->getCases()));
$heartsCase = $suitEnum->getCase('Hearts');
var_dump($heartsCase->getValue() === Suit::Hearts, $heartsCase->getEnum()->getName(), $heartsCase->isEnumCase(), $heartsCase->class);
$directionEnum = new \ReflectionEnum(Direction::Up);
var_dump($directionEnum->isBacked(), $directionEnum->getBackingType(), array_map(fn ($case) => get_class($case) . ' ' . $case->name, $directionEnum->getCases()));
var_dump(get_class((new \ReflectionClass(Suit::class))), get_class(new \ReflectionEnumUnitCase(Direction::class, 'Down')), (new \ReflectionEnumBackedCase(Suit::class, 'Spades'))->getBackingValue());
var_dump(get_class((new \ReflectionClassConstant(Suit::class, 'Wild'))->getDeclaringClass()), array_keys($suitEnum->getConstants()));
foreach ([
    fn () => new \ReflectionEnum(\stdClass::class),
    fn () => $suitEnum->getCase('Wild'),
    fn () => $suitEnum->getCase('Nothing'),
    fn () => new \ReflectionEnumUnitCase(Suit::class, 'Wild'),
    fn () => new \ReflectionEnumBackedCase(Direction::class, 'Up'),
] as $failingCall) {
    try {
        var_dump($failingCall());
    } catch (\ReflectionException $error) {
        echo get_class($error), ' (', $error->getCode(), '): ', $error->getMessage(), "\n";
    }
}
