<?php
// ReflectionGenerator, ReflectionFiber, ReflectionReference,
// ReflectionConstant, ReflectionExtension, property hooks and trait
// aliases.
namespace App\Runtime;

#[\Deprecated('use NEW_LIMIT')]
const OLD_LIMIT = 10;
const NEW_LIMIT = 20;
define('App\Runtime\DEFINED_LIMIT', 30);

function describeTrace(array $traceItems): void
{
    foreach ($traceItems as $traceIndex => $traceEntry) {
        $fileText = isset($traceEntry['file']) ? basename($traceEntry['file']) . ':' . $traceEntry['line'] : '-';
        $functionText = preg_replace('/\{closure:.*\}/', '{closure}', $traceEntry['function']);
        echo "  #$traceIndex $fileText ", $traceEntry['class'] ?? '', $traceEntry['type'] ?? '', $functionText,
            ' object=', isset($traceEntry['object']) ? get_class($traceEntry['object']) : 'none',
            ' args=', isset($traceEntry['args']) ? json_encode($traceEntry['args']) : 'none', "\n";
    }
}

function innerItems() {
    yield 1;
    yield 2;
}

function middleItems(int $startValue) {
    yield $startValue;
    yield from innerItems();
}

class Producer
{
    public function produceItems() {
        yield from middleItems(5);
    }
}

echo "--- generators\n";
$producer = new Producer();
$generator = $producer->produceItems();
$reflection = new \ReflectionGenerator($generator);
var_dump(basename($reflection->getExecutingFile()), $reflection->getExecutingLine());
var_dump($reflection->getFunction()->getName(), $reflection->getThis() === $producer, $reflection->isClosed());
$generator->next();
describeTrace($reflection->getTrace());
describeTrace($reflection->getTrace(DEBUG_BACKTRACE_IGNORE_ARGS));
var_dump($reflection->getExecutingGenerator() === $generator, $reflection->getExecutingLine());
$generator->next();
describeTrace($reflection->getTrace(0));
var_dump((new \ReflectionGenerator($reflection->getExecutingGenerator()))->getFunction()->getName());
while ($generator->valid()) {
    $generator->next();
}
var_dump($reflection->isClosed(), $reflection->getFunction()->getName());
foreach (['getExecutingLine', 'getExecutingFile', 'getTrace', 'getThis', 'getExecutingGenerator'] as $methodName) {
    try {
        $reflection->$methodName();
    } catch (\ReflectionException $error) {
        echo "$methodName: ", $error->getMessage(), "\n";
    }
}
$closureGenerator = (function () {
    $selfReflection = new \ReflectionGenerator(yield);
    describeTrace($selfReflection->getTrace());
    var_dump($selfReflection->getExecutingLine());
    yield;
})();
$closureGenerator->current();
$closureGenerator->send($closureGenerator);
var_dump(get_class((new \ReflectionGenerator($closureGenerator))->getFunction()));

echo "--- fibers\n";
function suspendHere(string $label): void
{
    \Fiber::suspend($label);
}
$fiber = new \Fiber(function (int $countValue): void {
    $fiberReflection = new \ReflectionFiber(\Fiber::getCurrent());
    var_dump($fiberReflection->getExecutingLine());
    describeTrace($fiberReflection->getTrace());
    suspendHere('first');
});
$fiberReflection = new \ReflectionFiber($fiber);
var_dump($fiberReflection->getFiber() === $fiber, is_callable($fiberReflection->getCallable()));
foreach (['getTrace', 'getExecutingFile', 'getExecutingLine'] as $methodName) {
    try {
        $fiberReflection->$methodName();
    } catch (\Error $error) {
        echo "$methodName: ", $error->getMessage(), "\n";
    }
}
$fiber->start(3);
var_dump(basename($fiberReflection->getExecutingFile()), $fiberReflection->getExecutingLine());
describeTrace($fiberReflection->getTrace());
describeTrace($fiberReflection->getTrace(DEBUG_BACKTRACE_IGNORE_ARGS));
$fiber->resume();
foreach (['getTrace', 'getCallable'] as $methodName) {
    try {
        $fiberReflection->$methodName();
    } catch (\Error $error) {
        echo "$methodName: ", $error->getMessage(), "\n";
    }
}

echo "--- references\n";
$valueItems = [1, 2, 3, 'key' => 4];
$boundValue = &$valueItems[1];
$otherBound = &$valueItems['key'];
$firstReference = \ReflectionReference::fromArrayElement($valueItems, 1);
var_dump(\ReflectionReference::fromArrayElement($valueItems, 0), get_class($firstReference));
var_dump(strlen($firstReference->getId()), $firstReference->getId() === \ReflectionReference::fromArrayElement($valueItems, 1)->getId());
var_dump($firstReference->getId() === \ReflectionReference::fromArrayElement($valueItems, 'key')->getId());
unset($otherBound);
var_dump(\ReflectionReference::fromArrayElement($valueItems, 'key'));
foreach ([
    fn () => \ReflectionReference::fromArrayElement($valueItems, 9),
    fn () => serialize($firstReference),
    fn () => serialize(new \ReflectionClass(Producer::class)),
] as $failingCall) {
    try {
        $failingCall();
    } catch (\Exception $error) {
        echo get_class($error), ': ', $error->getMessage(), "\n";
    }
}

echo "--- constants\n";
foreach (['App\Runtime\OLD_LIMIT', '\App\Runtime\NEW_LIMIT', 'App\Runtime\DEFINED_LIMIT', 'PHP_INT_SIZE', 'E_ALL', 'JSON_ERROR_NONE', 'E_STRICT'] as $constantName) {
    $constant = new \ReflectionConstant($constantName);
    echo $constant->name, ' ', $constant->getName(), ' ns=', $constant->getNamespaceName(), ' short=', $constant->getShortName(),
        ' value=', var_export($constant->getValue(), true), ' deprecated=', var_export($constant->isDeprecated(), true),
        ' file=', var_export($constant->getFileName() === false ? false : basename($constant->getFileName()), true),
        ' ext=', var_export($constant->getExtensionName(), true), ' ', $constant->getExtension()?->getName() ?? 'none',
        ' attributes=', implode(',', array_map(fn ($attribute) => $attribute->getName(), $constant->getAttributes())), "\n";
}
try {
    new \ReflectionConstant('App\Runtime\MISSING');
} catch (\ReflectionException $error) {
    echo $error->getMessage(), "\n";
}

echo "--- extensions\n";
$jsonExtension = new \ReflectionExtension('JSON');
var_dump($jsonExtension->name, $jsonExtension->getName(), is_string($jsonExtension->getVersion()));
var_dump(array_keys($jsonExtension->getFunctions()), get_class($jsonExtension->getFunctions()['json_encode']));
var_dump($jsonExtension->getClassNames(), array_keys($jsonExtension->getClasses()));
var_dump($jsonExtension->getConstants()['JSON_PRETTY_PRINT'], $jsonExtension->getINIEntries());
var_dump($jsonExtension->isPersistent(), $jsonExtension->isTemporary());
var_dump(array_key_exists('precision', (new \ReflectionExtension('standard'))->getINIEntries()));
var_dump((new \ReflectionFunction('strlen'))->getExtension()->getName(), (new \ReflectionFunction('json_encode'))->getExtension()->name);
var_dump((new \ReflectionClass(\ArrayObject::class))->getExtension()->getName(), (new \ReflectionClass(Producer::class))->getExtension());
var_dump((new \ReflectionFunction('App\Runtime\innerItems'))->getExtension());
foreach ([fn () => new \ReflectionExtension('missing'), fn () => new \ReflectionZendExtension('Missing Zend')] as $failingCall) {
    try {
        $failingCall();
    } catch (\ReflectionException $error) {
        echo $error->getMessage(), "\n";
    }
}

echo "--- hooks\n";
class Account
{
    public string $ownerName {
        get => strtoupper($this->ownerName);
        set => $this->ownerName = trim($value);
    }
    public int $plainCount = 0;
    public string $fullLabel {
        get => 'label:' . $this->ownerName;
    }
    public static int $sharedCount = 0;
}
$account = new Account();
$account->ownerName = '  ada ';
$ownerProperty = new \ReflectionProperty(Account::class, 'ownerName');
var_dump($ownerProperty->hasHooks(), array_keys($ownerProperty->getHooks()));
var_dump($ownerProperty->hasHook(\PropertyHookType::Get), $ownerProperty->hasHook(\PropertyHookType::Set));
$getHook = $ownerProperty->getHook(\PropertyHookType::Get);
var_dump(get_class($getHook), $getHook->name, $getHook->class, $getHook->invoke($account));
$ownerProperty->getHook(\PropertyHookType::Set)->invoke($account, ' grace ');
var_dump($account->ownerName, $ownerProperty->getValue($account), $ownerProperty->getRawValue($account));
$ownerProperty->setRawValue($account, '  raw  ');
var_dump($ownerProperty->getRawValue($account), $account->ownerName);
$plainProperty = new \ReflectionProperty(Account::class, 'plainCount');
var_dump($plainProperty->hasHooks(), $plainProperty->getHooks(), $plainProperty->getHook(\PropertyHookType::Get));
$plainProperty->setRawValue($account, 7);
var_dump($plainProperty->getRawValue($account));
$labelProperty = new \ReflectionProperty(Account::class, 'fullLabel');
var_dump(array_keys($labelProperty->getHooks()), $labelProperty->isInitialized($account));
foreach ([
    fn () => $labelProperty->getRawValue($account),
    fn () => $labelProperty->setRawValue($account, 'x'),
    fn () => (new \ReflectionProperty(Account::class, 'sharedCount'))->getRawValue($account),
    fn () => (new \ReflectionProperty(Account::class, 'sharedCount'))->setRawValue($account, 1),
] as $failingCall) {
    try {
        $failingCall();
    } catch (\Error $error) {
        echo get_class($error), ': ', $error->getMessage(), "\n";
    }
}

echo "--- trait aliases\n";
trait Greeting
{
    public function sayHello() { return 'hello'; }
    public function sayBye() { return 'bye'; }
}
trait Farewell
{
    public function sayBye() { return 'farewell'; }
}
class Greeter
{
    use Greeting, Farewell {
        Greeting::sayBye insteadof Farewell;
        Farewell::sayBye as sayFarewell;
        sayHello as protected greetPolitely;
        sayHello as private;
    }
}
var_dump((new \ReflectionClass(Greeter::class))->getTraitAliases(), (new \ReflectionClass(Producer::class))->getTraitAliases());
