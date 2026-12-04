<?php
// An object whose constructor threw is freed at once, without its
// destructor, and its id is reused.
class FailingItem
{
    public function __construct(public string $itemName, bool $shouldFail)
    {
        if ($shouldFail) {
            throw new RuntimeException("no $itemName");
        }
    }

    public function __destruct()
    {
        echo "destruct {$this->itemName}\n";
    }
}

function throwArgument(): string
{
    throw new LogicException('argument failed');
}

try {
    $firstItem = new FailingItem('first', true);
} catch (RuntimeException $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
var_dump(new stdClass());

// The exception comes from an argument: the object was made already.
try {
    $secondItem = new FailingItem(throwArgument(), false);
} catch (LogicException $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
var_dump(spl_object_id(new stdClass()));

// The constructor kept $this: the object lives on, still without its
// destructor.
class KeepingItem
{
    public static array $keptItems = [];

    public function __construct()
    {
        self::$keptItems[] = $this;
        throw new Exception('kept');
    }

    public function __destruct()
    {
        echo "destruct kept\n";
    }
}

try {
    new KeepingItem();
} catch (Exception $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
var_dump(count(KeepingItem::$keptItems));
KeepingItem::$keptItems = [];
echo "cleared\n";

// Through a function frame: the exception passes the caller.
function makeItem(): FailingItem
{
    return new FailingItem('inner', true);
}

try {
    makeItem();
} catch (RuntimeException $caughtError) {
    echo $caughtError->getMessage(), "\n";
}

// Arguments of an unfinished call are released before the catch runs.
function takeTwo(FailingItem $firstArgument, string $secondArgument): void
{
}

try {
    takeTwo(new FailingItem('argument', false), throwArgument());
} catch (LogicException $caughtError) {
    echo "caught after the argument went\n";
}

// ReflectionClass::newInstance() frees the object the same way.
try {
    (new ReflectionClass('FailingItem'))->newInstance('reflected', true);
} catch (RuntimeException $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
var_dump(new stdClass());
echo "done\n";
