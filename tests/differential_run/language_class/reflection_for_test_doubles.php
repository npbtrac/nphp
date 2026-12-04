<?php
// What PHPUnit's test double generator reads through reflection: default
// values written back as source (`new \Foo(1)`), abstract property hooks
// (not methods; `set;` takes the property's type), `Exception`'s own
// methods (a private `__clone()`), anonymous class names, and callables
// a scope can't see.

namespace Space\Inner;

const LOCAL_LIMIT = 3;

class Foo
{
    const BAR = 1;

    public function __construct(...$argumentItems)
    {
    }
}

function sample_defaults(
    $newDefault = new Foo(1, 'x'),
    $globalNew = new \ArrayObject([]),
    $arrayDefault = [1, 'a' => PHP_EOL, Foo::BAR],
    $sumDefault = LOCAL_LIMIT + 1,
    $negatedDefault = -Foo::BAR,
    $literalDefault = [true, null, 1.5, "it's"],
    $classDefault = Foo::class,
    $qualifiedDefault = \PHP_INT_MAX - 1,
    $namedDefault = new Foo(name: 2),
    $coalesceDefault = UNDEFINED_ONE ?? 2,
    $mixedDefault = Foo::BAR * 2 . 'x',
    $foldedDefault = 1 + 2,
    $constantDefault = PHP_EOL,
    $bareNew = new Foo,
    $maskDefault = E_ALL & ~E_NOTICE,
    $groupedDefault = (LOCAL_LIMIT + 1) * 2,
    $ternaryDefault = LOCAL_LIMIT ? 'yes' : 'no',
    $backslashDefault = 'a\\b',
) {
}

foreach ((new \ReflectionFunction(__NAMESPACE__ . '\sample_defaults'))->getParameters() as $reflectedParameter) {
    echo $reflectedParameter, "\n";
}

interface HookedFace
{
    public ?string $bar { get; set; }
}

abstract class HookedBase
{
    abstract public string $baz { set; }
}

foreach ([HookedFace::class, HookedBase::class] as $className) {
    $reflectedClass = new \ReflectionClass($className);
    var_dump(array_map(fn ($reflectedMethod) => $reflectedMethod->getName(), $reflectedClass->getMethods()));
    foreach ($reflectedClass->getProperties() as $reflectedProperty) {
        foreach ($reflectedProperty->getHooks() as $hookName => $hookMethod) {
            foreach ($hookMethod->getParameters() as $hookParameter) {
                var_dump($hookName, (string) $hookParameter->getType());
            }
        }
    }
}

foreach (['Exception', 'Error', 'ErrorException'] as $className) {
    $reflectedClass = new \ReflectionClass($className);
    echo implode(',', array_map(fn ($reflectedMethod) => $reflectedMethod->name, $reflectedClass->getMethods())), "\n";
    if ($reflectedClass->hasMethod('__clone')) {
        $cloneMethod = $reflectedClass->getMethod('__clone');
        var_dump($cloneMethod->isPrivate(), $cloneMethod->isFinal());
    }
}

$countableObject = new class implements \Countable {
    public function count(): int
    {
        return 0;
    }
};
echo strstr(get_class($countableObject), "\0", true), "\n";
$childObject = new class extends \ArrayObject {
};
echo strstr(get_class($childObject), "\0", true), "\n";
$plainObject = new class {
};
echo strstr(get_class($plainObject), "\0", true), "\n";

class VisibilityOwner
{
    private function privateMethod()
    {
    }

    protected function protectedMethod()
    {
    }

    private static function privateStatic()
    {
    }

    public function checkInside(): void
    {
        var_dump(is_callable([$this, 'privateMethod']), is_callable(VisibilityOwner::class . '::privateStatic'));
    }
}

class VisibilityChild extends VisibilityOwner
{
    public function checkChild(): void
    {
        var_dump(is_callable([$this, 'privateMethod']), is_callable([$this, 'protectedMethod']));
    }
}

$visibilityOwner = new VisibilityOwner();
var_dump(is_callable([$visibilityOwner, 'privateMethod']), is_callable([$visibilityOwner, 'protectedMethod']));
var_dump(is_callable(VisibilityOwner::class . '::privateStatic'));
$visibilityOwner->checkInside();
(new VisibilityChild())->checkChild();
try {
    set_error_handler([$visibilityOwner, 'privateMethod']);
} catch (\TypeError $caughtError) {
    echo $caughtError->getMessage(), "\n";
}

final class TypedValue
{
    public function __construct(public readonly ?Foo $dependency = null, public int $count = 0)
    {
    }
}

foreach ([
    'O:22:"Space\Inner\TypedValue":1:{s:10:"dependency";O:7:"Missing":0:{}}',
    'O:22:"Space\Inner\TypedValue":1:{s:5:"count";s:2:"12";}',
    'O:22:"Space\Inner\TypedValue":1:{s:5:"count";d:1.5;}',
    'O:22:"Space\Inner\TypedValue":1:{s:5:"count";i:7;}',
] as $serializedText) {
    try {
        var_dump(unserialize($serializedText)->count);
    } catch (\Throwable $caughtError) {
        echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
    }
}

var_dump(@mkdir('', 0777, true), error_get_last()['message']);
