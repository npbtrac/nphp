<?php
// The Reflection extension: classes, methods, functions, parameters,
// types, properties and class constants.
namespace App\Model;

interface HasLabel
{
    const SEPARATOR = ': ';
    public function describeLabel(): string;
}

trait CountsUses
{
    private int $useCount = 0;
    public function countUse(): int { return ++$this->useCount; }
}

/**
 * A base record.
 */
abstract class BaseRecord implements HasLabel
{
    public const KIND = 'record';
    protected const LIMIT = 10;
    private const SECRET = 'hidden';
    public static int $createdCount = 0;
    protected ?string $label = null;
    private array $hiddenItems = [];

    abstract protected function makeLabel(): string;

    public function describeLabel(): string
    {
        return static::KIND . self::SEPARATOR . $this->makeLabel();
    }

    private function keepSecret(): string { return self::SECRET; }
}

final class UserRecord extends BaseRecord implements \Countable
{
    use CountsUses;

    public const KIND = 'user';
    public int|string $userId;
    public readonly string $email;
    /** The user's tags. */
    public array $tagItems = ['new'];
    public $looseValue;
    public static ?self $lastRecord = null;

    public function __construct(
        int|string $userId,
        public string $displayName = 'anonymous',
        string $email = 'none@example.com',
        protected ?\DateTimeInterface $joinedAt = null,
        int ...$scoreItems,
    ) {
        $this->userId = $userId;
        $this->email = $email;
        self::$createdCount++;
        static::$lastRecord = $this;
    }

    protected function makeLabel(): string { return $this->displayName; }

    public function count(): int { return 1; }

    public static function makeGuest(string $displayName = self::KIND, int $limit = PHP_INT_SIZE, ?array $optionItems = null, bool $isActive = true): static
    {
        return new static('guest', $displayName);
    }

    private function changeEmail(string &$email, callable|\Closure|null $callback = null): void {}

    public function findTags(\Iterator&\Countable $tagItems, (\Countable&\Traversable)|null $otherItems, mixed $anyValue = [1, 2]): array|\Traversable|false { return []; }
}

/** Formats a name. */
function formatName(string $firstName, ?string $lastName = null, string $separator = \PHP_EOL, float $weight = 1.5): string
{
    return $firstName . $separator . $lastName;
}

namespace Main;

use App\Model\BaseRecord;
use App\Model\UserRecord;
use ReflectionClass;
use ReflectionException;
use ReflectionFunction;
use ReflectionMethod;
use ReflectionNamedType;
use ReflectionParameter;
use ReflectionProperty;
use ReflectionClassConstant;

function describeType(?\ReflectionType $reflectedType): string
{
    if ($reflectedType === null) {
        return 'none';
    }
    $typeText = get_class($reflectedType) . '(' . $reflectedType . ', ' . var_export($reflectedType->allowsNull(), true);
    if ($reflectedType instanceof ReflectionNamedType) {
        $typeText .= ', ' . $reflectedType->getName() . ', ' . var_export($reflectedType->isBuiltin(), true);
    } else {
        $typeText .= ', [' . implode(' ', array_map(fn ($partType) => describeType($partType), $reflectedType->getTypes())) . ']';
    }
    return $typeText . ')';
}

echo "--- classes\n";
$userClass = new ReflectionClass(UserRecord::class);
$baseClass = new ReflectionClass('app\model\BASERECORD');
var_dump($userClass->name, $baseClass->getName(), $userClass->getShortName(), $userClass->getNamespaceName(), $userClass->inNamespace());
var_dump($userClass->isFinal(), $userClass->isAbstract(), $baseClass->isAbstract(), $userClass->isInstantiable(), $baseClass->isInstantiable(), $userClass->isCloneable());
var_dump($userClass->isInterface(), (new ReflectionClass('App\Model\HasLabel'))->isInterface(), (new ReflectionClass('App\Model\CountsUses'))->isTrait());
var_dump($userClass->getModifiers(), $baseClass->getModifiers(), \Reflection::getModifierNames($userClass->getModifiers()));
var_dump($userClass->isUserDefined(), $userClass->isInternal(), basename($userClass->getFileName()), $userClass->getStartLine(), $userClass->getEndLine());
var_dump($baseClass->getDocComment(), $userClass->getDocComment(), $userClass->getParentClass()->getName(), $baseClass->getParentClass());
var_dump($userClass->getInterfaceNames(), array_keys($userClass->getInterfaces()), $userClass->getTraitNames(), array_keys($userClass->getTraits()));
var_dump($userClass->isSubclassOf(BaseRecord::class), $userClass->isSubclassOf($userClass), $userClass->implementsInterface('Countable'), $baseClass->isSubclassOf('App\Model\HasLabel'));
var_dump($userClass->isIterable(), (new ReflectionClass('ArrayIterator'))->isIterable(), $userClass->isInstance(new UserRecord(1)), $baseClass->isInstance(new \stdClass()));
$internalClass = new ReflectionClass('ArrayObject');
var_dump($internalClass->isInternal(), $internalClass->getFileName(), $internalClass->getStartLine(), $internalClass->getExtensionName(), $userClass->getExtensionName());
var_dump((new ReflectionClass(new \stdClass()))->getName(), (new ReflectionClass('Exception'))->getExtensionName());

echo "--- methods\n";
var_dump(array_map(fn ($method) => $method->class . '::' . $method->name, $userClass->getMethods()));
var_dump(array_map(fn ($method) => $method->name, $userClass->getMethods(ReflectionMethod::IS_STATIC | ReflectionMethod::IS_PRIVATE)));
var_dump($userClass->hasMethod('MAKEGUEST'), $userClass->hasMethod('keepSecret'), $baseClass->hasMethod('keepSecret'));
$guestMethod = $userClass->getMethod('makeGuest');
var_dump($guestMethod->name, $guestMethod->class, $guestMethod->isStatic(), $guestMethod->isPublic(), $guestMethod->getModifiers(), \Reflection::getModifierNames($guestMethod->getModifiers()));
var_dump($guestMethod->getNumberOfParameters(), $guestMethod->getNumberOfRequiredParameters(), describeType($guestMethod->getReturnType()), $guestMethod->hasReturnType());
var_dump($guestMethod->invoke(null, 'visitor')->displayName, $guestMethod->invokeArgs(null, ['displayName' => 'named'])->displayName, $guestMethod->getStartLine(), $guestMethod->getEndLine());
$labelMethod = new ReflectionMethod(BaseRecord::class, 'makeLabel');
var_dump($labelMethod->isAbstract(), $labelMethod->isProtected(), $labelMethod->getDeclaringClass()->getName(), $labelMethod->getDocComment());
$constructor = $userClass->getConstructor();
var_dump($constructor->name, $constructor->isConstructor(), $constructor->isDestructor(), $constructor->isVariadic(), $userClass->getMethod('describeLabel')->class);
$describeMethod = new ReflectionMethod(UserRecord::class, 'describeLabel');
$someUser = new UserRecord(7, 'Ann');
var_dump($describeMethod->invoke($someUser), $describeMethod->getPrototype()->class, $describeMethod->hasPrototype(), (new ReflectionMethod($someUser, 'makeLabel'))->getPrototype()->class);
$secretMethod = new ReflectionMethod(BaseRecord::class, 'keepSecret');
var_dump($secretMethod->invoke($someUser), $secretMethod->getClosure($someUser)(), $userClass->getMethod('makeLabel')->getClosure($someUser)());
$guestClosure = $guestMethod->getClosure();
var_dump($guestClosure('closure')->displayName, ReflectionMethod::createFromMethodName('App\Model\UserRecord::count')->name);
var_dump((new ReflectionMethod('App\Model\HasLabel', 'describeLabel'))->isAbstract(), (new ReflectionMethod('ArrayObject::count'))->isInternal());

echo "--- functions\n";
$formatFunction = new ReflectionFunction('App\Model\formatName');
var_dump($formatFunction->name, $formatFunction->getShortName(), $formatFunction->getNamespaceName(), $formatFunction->inNamespace(), $formatFunction->getDocComment());
var_dump($formatFunction->invoke('Ann', 'Lee', ' '), $formatFunction->invokeArgs(['Bo', 'separator' => '-', 'lastName' => 'Yu']), $formatFunction->getStartLine(), $formatFunction->getEndLine());
var_dump($formatFunction->isUserDefined(), $formatFunction->isClosure(), $formatFunction->isGenerator(), $formatFunction->returnsReference(), $formatFunction->getStaticVariables() ?? null);
$counter = 3;
$adder = function (int $step = 1) use ($counter): int { return $counter + $step; };
$closureFunction = new ReflectionFunction($adder);
var_dump($closureFunction->isClosure(), $closureFunction->getNumberOfParameters(), $closureFunction->getClosureUsedVariables(), $closureFunction->invoke(4), $closureFunction->getClosureThis());
var_dump($closureFunction->getClosureScopeClass()?->getName(), $closureFunction->getShortName() === $closureFunction->getName(), $closureFunction->getNamespaceName(), $closureFunction->isAnonymous());
$strlenFunction = new ReflectionFunction('strlen');
var_dump($strlenFunction->isInternal(), $strlenFunction->getFileName(), $strlenFunction->getExtensionName(), $strlenFunction->getNumberOfParameters(), describeType($strlenFunction->getReturnType()));
var_dump((new ReflectionFunction(strlen(...)))->getName(), (new ReflectionFunction('\array_map'))->getParameters()[0]->getName());
$boundClosure = (fn () => $this->displayName)->bindTo($someUser, UserRecord::class);
$boundFunction = new ReflectionFunction($boundClosure);
var_dump($boundFunction->getClosureThis() === $someUser, $boundFunction->getClosureScopeClass()->name, $boundFunction->invoke(), get_class($boundFunction->getClosure()));

echo "--- parameters\n";
foreach ($constructor->getParameters() as $parameter) {
    var_dump($parameter->name, $parameter->getPosition(), $parameter->isOptional(), $parameter->isDefaultValueAvailable(), $parameter->isVariadic(), $parameter->isPromoted(), $parameter->allowsNull(), describeType($parameter->getType()));
    if ($parameter->isDefaultValueAvailable()) {
        var_dump($parameter->getDefaultValue(), $parameter->isDefaultValueConstant());
    }
}
foreach ($guestMethod->getParameters() as $parameter) {
    var_dump($parameter->getDefaultValue(), $parameter->isDefaultValueConstant(), $parameter->getDefaultValueConstantName(), $parameter->getDeclaringClass()->name, $parameter->getDeclaringFunction()->name);
}
foreach ($formatFunction->getParameters() as $parameter) {
    var_dump($parameter->name, $parameter->getDeclaringClass(), describeType($parameter->getType()));
    if ($parameter->isOptional()) {
        var_dump($parameter->getDefaultValue(), $parameter->getDefaultValueConstantName() ?? 'no constant');
    }
}
$changeMethod = new ReflectionMethod(UserRecord::class, 'changeEmail');
foreach ($changeMethod->getParameters() as $parameter) {
    var_dump($parameter->isPassedByReference(), $parameter->canBePassedByValue(), describeType($parameter->getType()));
}
foreach ($userClass->getMethod('findTags')->getParameters() as $parameter) {
    var_dump(describeType($parameter->getType()));
}
var_dump(describeType($userClass->getMethod('findTags')->getReturnType()));
$byName = new ReflectionParameter([UserRecord::class, '__construct'], 'email');
$byPosition = new ReflectionParameter('App\Model\formatName', 2);
$fromClosure = new ReflectionParameter($adder, 0);
var_dump($byName->getPosition(), $byPosition->name, $fromClosure->getDefaultValue(), $fromClosure->getDeclaringFunction()->isClosure());

echo "--- properties\n";
var_dump(array_map(fn ($property) => $property->class . '::$' . $property->name, $userClass->getProperties()));
var_dump(array_map(fn ($property) => $property->name, $baseClass->getProperties()));
var_dump(array_map(fn ($property) => $property->name, $userClass->getProperties(ReflectionProperty::IS_STATIC)));
var_dump($userClass->hasProperty('label'), $userClass->hasProperty('hiddenItems'), $baseClass->hasProperty('hiddenItems'), $userClass->hasProperty('useCount'));
$emailProperty = new ReflectionProperty(UserRecord::class, 'email');
var_dump($emailProperty->isReadOnly(), $emailProperty->isPublic(), $emailProperty->isPromoted(), $emailProperty->hasDefaultValue(), describeType($emailProperty->getType()));
var_dump($emailProperty->getValue($someUser), $emailProperty->isInitialized($someUser), $emailProperty->isInitialized($userClass->newInstanceWithoutConstructor()));
$labelProperty = $userClass->getProperty('label');
var_dump($labelProperty->class, $labelProperty->isProtected(), $labelProperty->getValue($someUser), $labelProperty->getDefaultValue(), $labelProperty->getModifiers());
$labelProperty->setValue($someUser, 'changed');
var_dump($labelProperty->getValue($someUser), $labelProperty->getMangledName() === "\0*\0label");
$hiddenProperty = $baseClass->getProperty('hiddenItems');
$hiddenProperty->setValue($someUser, ['a' => 1]);
var_dump($hiddenProperty->getValue($someUser), $hiddenProperty->getMangledName() === "\0App\Model\BaseRecord\0hiddenItems", $hiddenProperty->getDeclaringClass()->name);
$tagProperty = $userClass->getProperty('tagItems');
var_dump($tagProperty->getDocComment(), $tagProperty->getDefaultValue(), $tagProperty->hasDefaultValue(), $userClass->getProperty('looseValue')->hasDefaultValue(), $userClass->getProperty('userId')->hasDefaultValue());
$displayProperty = $userClass->getProperty('displayName');
var_dump($displayProperty->isPromoted(), $displayProperty->hasDefaultValue(), $displayProperty->isDefault(), $displayProperty->isDynamic());
$countProperty = new ReflectionProperty(BaseRecord::class, 'createdCount');
var_dump($countProperty->isStatic(), $countProperty->getValue(), $countProperty->getModifiers());
$countProperty->setValue(null, 100);
var_dump(BaseRecord::$createdCount, $userClass->getStaticPropertyValue('createdCount'), $userClass->getStaticPropertyValue('missing', 'fallback'));
$userClass->setStaticPropertyValue('createdCount', '5');
var_dump(UserRecord::$createdCount, array_keys($userClass->getStaticProperties()), $userClass->getDefaultProperties());
$dynamicObject = new \stdClass();
$dynamicObject->addedValue = 1;
$objectReflection = new \ReflectionObject($dynamicObject);
var_dump(array_map(fn ($property) => $property->name, $objectReflection->getProperties()), $objectReflection->hasProperty('addedValue'), $objectReflection->getProperty('addedValue')->isDynamic());
var_dump((new ReflectionProperty($dynamicObject, 'addedValue'))->getValue($dynamicObject), (new ReflectionClass($dynamicObject))->hasProperty('addedValue'));

echo "--- constants\n";
var_dump($userClass->getConstants(), $baseClass->getConstants(ReflectionClassConstant::IS_PUBLIC), $userClass->hasConstant('LIMIT'), $userClass->hasConstant('SECRET'));
var_dump($userClass->getConstant('KIND'), $baseClass->getConstant('SECRET'), $userClass->getReflectionConstant('missing'));
$limitConstant = new ReflectionClassConstant(UserRecord::class, 'LIMIT');
var_dump($limitConstant->name, $limitConstant->class, $limitConstant->getValue(), $limitConstant->isProtected(), $limitConstant->getModifiers(), $limitConstant->getDeclaringClass()->name);
var_dump(array_map(fn ($constant) => $constant->class . '::' . $constant->name, $userClass->getReflectionConstants()));
var_dump($limitConstant->isEnumCase(), $limitConstant->isFinal(), $limitConstant->hasType());

echo "--- instances\n";
$newUser = $userClass->newInstance(9, 'Kim', joinedAt: null);
var_dump($newUser->displayName, $userClass->newInstanceArgs(['userId' => 3, 'displayName' => 'Lu'])->displayName, get_class($userClass->newInstanceWithoutConstructor()));
var_dump((new ReflectionClass('stdClass'))->newInstance() instanceof \stdClass);

echo "--- errors\n";
foreach ([
    fn () => new ReflectionClass('Missing\Thing'),
    fn () => new ReflectionMethod(UserRecord::class, 'nothing'),
    fn () => new ReflectionMethod('noSeparator'),
    fn () => new ReflectionFunction('missing_function'),
    fn () => new ReflectionProperty(UserRecord::class, 'nothing'),
    fn () => new ReflectionProperty(UserRecord::class, 'hiddenItems'),
    fn () => new ReflectionClassConstant(UserRecord::class, 'NOTHING'),
    fn () => new ReflectionParameter('App\Model\formatName', 'nothing'),
    fn () => new ReflectionParameter('App\Model\formatName', 9),
    fn () => $userClass->getMethod('nothing'),
    fn () => $userClass->getProperty('nothing'),
    fn () => $labelMethod->invoke($someUser),
    fn () => $describeMethod->invoke(null),
    fn () => $describeMethod->invoke(new \stdClass()),
    fn () => $baseClass->newInstance(),
    fn () => (new ReflectionClass(\Countable::class))->newInstance(),
    fn () => (new ReflectionClass(\stdClass::class))->newInstance(1),
    fn () => $guestMethod->getParameters()[0]->getDeclaringClass()->getMethod('makeLabel')->getPrototype()->class,
    fn () => $byName->getDefaultValueConstantName(),
    fn () => $userClass->getStaticPropertyValue('nothing'),
    fn () => $userClass->setStaticPropertyValue('nothing', 1),
    fn () => $emailProperty->getValue(),
    fn () => $userClass->implementsInterface(BaseRecord::class),
    fn () => $userClass->isSubclassOf('Missing'),
    fn () => (new ReflectionMethod('App\Model\HasLabel', 'describeLabel'))->invoke($someUser),
    fn () => (new ReflectionClass('Closure'))->newInstanceWithoutConstructor(),
] as $failingCall) {
    try {
        var_dump($failingCall());
    } catch (ReflectionException $reflectionError) {
        echo get_class($reflectionError), " (", $reflectionError->getCode(), "): ", $reflectionError->getMessage(), "\n";
    } catch (\Error $otherError) {
        echo get_class($otherError), ": ", $otherError->getMessage(), "\n";
    }
}
var_dump($userClass->getConstant('NOTHING'), (new ReflectionMethod(UserRecord::class . '::count'))->name);
