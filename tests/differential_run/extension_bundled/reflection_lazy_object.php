<?php
// Lazy objects (PHP 8.4): ghosts and proxies made through Reflection, and
// what initializes them.
namespace App\Lazy;

// `var_dump()` without object ids (nphp frees objects later than PHP).
function dumpValues(...$valueItems): void
{
    ob_start();
    var_dump(...$valueItems);
    echo preg_replace('/\)#\d+ /', ')#N ', ob_get_clean());
}

class Account
{
    public int $balance = 0;
    public string $ownerName;
    public $noteText = 'none';

    public function __construct(string $ownerName)
    {
        echo "constructing $ownerName\n";
        $this->ownerName = $ownerName;
        $this->balance = 100;
    }

    public function describeAccount(): string
    {
        return "$this->ownerName: $this->balance";
    }
}

class Magic
{
    public int $known = 1;

    public function __get($propertyName)
    {
        return "magic $propertyName";
    }
}

class Plain
{
}

class Destructed
{
    public $labelText = 'x';

    public function __destruct()
    {
        echo "destructing $this->labelText\n";
    }
}

$reflector = new \ReflectionClass(Account::class);

echo "--- ghost\n";
$ghost = $reflector->newLazyGhost(function (Account $account) {
    echo "ghost initializer\n";
    $account->__construct('ada');
});
dumpValues($ghost, $reflector->isUninitializedLazyObject($ghost), get_class($reflector->getLazyInitializer($ghost)));
dumpValues($ghost->balance);
dumpValues($ghost, $reflector->isUninitializedLazyObject($ghost), $reflector->getLazyInitializer($ghost));
echo $ghost->describeAccount(), "\n";

echo "--- proxy\n";
$proxy = $reflector->newLazyProxy(function (Account $account) {
    echo "proxy factory\n";
    return new Account('grace');
});
dumpValues($proxy);
$proxy->noteText = 'written';
dumpValues($proxy, $proxy->noteText, $reflector->initializeLazyObject($proxy) === $proxy);
dumpValues(get_class($reflector->initializeLazyObject($proxy)), $reflector->initializeLazyObject($proxy)->noteText);

echo "--- triggers\n";
$makeGhost = fn () => $reflector->newLazyGhost(function (Account $account) {
    echo "initializing\n";
    $account->__construct('linus');
});
foreach ([
    'isset' => fn ($object) => isset($object->balance),
    'write' => function ($object) { $object->balance = 5; return $object->balance; },
    'unset' => function ($object) { unset($object->noteText); return property_exists($object, 'noteText'); },
    'dynamic' => function ($object) { return @$object->missingValue; },
    'foreach' => function ($object) { $nameItems = []; foreach ($object as $propertyName => $propertyValue) { $nameItems[] = $propertyName; } return $nameItems; },
    'get_object_vars' => fn ($object) => array_keys(get_object_vars($object)),
    'json_encode' => fn ($object) => json_encode($object),
    'serialize' => fn ($object) => serialize($object),
    'var_export' => fn ($object) => var_export($object, true),
    'clone' => fn ($object) => (clone $object)->balance,
    'compare' => fn ($object) => $object == $makeGhost(),
    'array cast' => fn ($object) => (array) $object,
    'increment' => function ($object) { $object->balance++; return $object->balance; },
] as $triggerName => $triggerCall) {
    echo "$triggerName: ";
    $object = $makeGhost();
    echo json_encode($triggerCall($object)), ' lazy=', var_export($reflector->isUninitializedLazyObject($object), true), "\n";
}

echo "--- __get without initializing\n";
$magicReflector = new \ReflectionClass(Magic::class);
$magic = $magicReflector->newLazyGhost(function () {
    echo "magic initializer\n";
});
dumpValues($magic->other, $magicReflector->isUninitializedLazyObject($magic));
dumpValues($magic->known, $magicReflector->isUninitializedLazyObject($magic));

echo "--- skipping properties\n";
$partial = $makeGhost();
$noteProperty = $reflector->getProperty('noteText');
$balanceProperty = $reflector->getProperty('balance');
dumpValues($noteProperty->isLazy($partial), $balanceProperty->isLazy($partial));
$noteProperty->skipLazyInitialization($partial);
$balanceProperty->setRawValueWithoutLazyInitialization($partial, 42);
dumpValues($partial, $noteProperty->isLazy($partial), $partial->noteText, $partial->balance);
dumpValues($reflector->isUninitializedLazyObject($partial));
$reflector->getProperty('ownerName')->setRawValueWithoutLazyInitialization($partial, 'raw');
dumpValues($reflector->isUninitializedLazyObject($partial), $partial);
try {
    $balanceProperty->setRawValueWithoutLazyInitialization($makeGhost(), 'not a number');
} catch (\TypeError $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}

echo "--- mark as initialized\n";
$marked = $makeGhost();
dumpValues($reflector->markLazyObjectAsInitialized($marked) === $marked, $marked);

echo "--- reset\n";
$account = new Account('margaret');
$reflector->resetAsLazyGhost($account, function (Account $account) {
    echo "reset initializer\n";
    $account->__construct('margaret again');
});
dumpValues($account);
echo $account->describeAccount(), "\n";
$destructedReflector = new \ReflectionClass(Destructed::class);
$destructed = new Destructed();
$destructedReflector->resetAsLazyGhost($destructed, function ($object) {
    $object->labelText = 'after reset';
});
$skipped = new Destructed();
$skipped->labelText = 'skipped';
$destructedReflector->resetAsLazyProxy($skipped, fn () => new Destructed(), \ReflectionClass::SKIP_DESTRUCTOR);
dumpValues($destructed->labelText);
unset($destructed, $skipped);
dumpValues(get_class((new \ReflectionClass(Plain::class))->newLazyGhost(function () {})));
dumpValues((new \ReflectionClass(Plain::class))->isUninitializedLazyObject((new \ReflectionClass(Plain::class))->newLazyGhost(function () {})));

echo "--- errors\n";
foreach ([
    fn () => (new \ReflectionClass(\ArrayObject::class))->newLazyGhost(function () {}),
    fn () => $reflector->newLazyGhost(function () {}, -1),
    fn () => $reflector->newLazyGhost(function () {}, \ReflectionClass::SKIP_DESTRUCTOR),
    fn () => $reflector->resetAsLazyGhost($makeGhost(), function () {}),
    fn () => $reflector->initializeLazyObject($reflector->newLazyGhost(fn () => 1)),
    fn () => $reflector->initializeLazyObject($reflector->newLazyProxy(fn () => new \stdClass())),
    fn () => $reflector->initializeLazyObject($reflector->newLazyProxy(fn () => null)),
    fn () => $reflector->initializeLazyObject($reflector->newLazyGhost(function () { throw new \RuntimeException('initializer failed'); })),
    fn () => $reflector->isUninitializedLazyObject(new Plain()),
    fn () => (new \ReflectionProperty(Destructed::class, 'labelText'))->skipLazyInitialization(new \stdClass()),
    fn () => (new \ReflectionClass(\stdClass::class))->getProperty('dynamicName'),
] as $failingCall) {
    try {
        dumpValues($failingCall());
    } catch (\Throwable $error) {
        echo get_class($error), ': ', $error->getMessage(), "\n";
    }
}
$failing = $reflector->newLazyGhost(function (Account $account) {
    $account->balance = 999;
    throw new \RuntimeException('half done');
});
try {
    $failing->balance;
} catch (\RuntimeException $error) {
    echo $error->getMessage(), "\n";
}
dumpValues($failing, $reflector->isUninitializedLazyObject($failing));
echo "done\n";
