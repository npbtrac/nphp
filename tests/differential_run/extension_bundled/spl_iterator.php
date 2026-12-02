<?php
// SPL's iterator classes: the dual iterators' caching and call order,
// RecursiveIteratorIterator's modes and hooks, RecursiveTreeIterator,
// RegexIterator and MultipleIterator.

/** An iterator that says which of its methods are called. */
class LoudIterator implements Iterator
{
    private int $cursorPosition = 0;

    public function __construct(private array $valueItems, private string $iteratorLabel = 'in') {}

    public function rewind(): void
    {
        echo "  {$this->iteratorLabel}->rewind\n";
        $this->cursorPosition = 0;
    }

    public function valid(): bool
    {
        echo "  {$this->iteratorLabel}->valid\n";
        return $this->cursorPosition < count($this->valueItems);
    }

    public function current(): mixed
    {
        echo "  {$this->iteratorLabel}->current\n";
        return $this->valueItems[$this->cursorPosition];
    }

    public function key(): mixed
    {
        echo "  {$this->iteratorLabel}->key\n";
        return $this->cursorPosition;
    }

    public function next(): void
    {
        echo "  {$this->iteratorLabel}->next\n";
        $this->cursorPosition++;
    }
}

function showIteration(string $title, iterable $iterableValue): void
{
    echo "$title:";
    foreach ($iterableValue as $keyValue => $currentValue) {
        echo ' ', json_encode($keyValue), '=>', json_encode($currentValue);
    }
    echo "\n";
}

function showError(Throwable $caughtError): void
{
    echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
}

echo "== IteratorIterator caches the element ==\n";
$wrapIterator = new IteratorIterator(new LoudIterator([10, 20]));
$wrapIterator->rewind();
echo "current twice:\n";
var_dump($wrapIterator->current(), $wrapIterator->current(), $wrapIterator->key());
echo "next:\n";
$wrapIterator->next();
var_dump($wrapIterator->valid());
$wrapIterator->next();
var_dump($wrapIterator->valid(), $wrapIterator->current(), $wrapIterator->key());
var_dump($wrapIterator->getInnerIterator() instanceof LoudIterator);
showIteration('aggregate', new IteratorIterator(new ArrayObject(['a' => 1, 'b' => 2])));

echo "== NoRewindIterator ==\n";
$noRewind = new NoRewindIterator(new LoudIterator([1, 2]));
var_dump($noRewind->current(), $noRewind->current());
$noRewind->next();
$noRewind->rewind();
var_dump($noRewind->valid(), $noRewind->key());

echo "== FilterIterator and CallbackFilterIterator ==\n";
class OddFilter extends FilterIterator
{
    public function accept(): bool
    {
        echo "  accept(", $this->current(), ")\n";
        return $this->current() % 2 === 1;
    }
}
showIteration('odd', new OddFilter(new ArrayIterator([1, 2, 3, 4, 5])));
$callbackFilter = new CallbackFilterIterator(
    new ArrayIterator(['a' => 1, 'b' => 2, 'c' => 3]),
    function ($currentValue, $keyValue, $innerIterator) {
        echo "  callback($currentValue, $keyValue, ", get_class($innerIterator), ")\n";
        return $keyValue !== 'b';
    }
);
showIteration('callback', $callbackFilter);
showIteration('parent', new RecursiveIteratorIterator(
    new ParentIterator(new RecursiveArrayIterator([1, [2, [3]], 4, [5]])),
    RecursiveIteratorIterator::SELF_FIRST
));

echo "== LimitIterator ==\n";
showIteration('limit 1,2', new LimitIterator(new ArrayIterator([1, 2, 3, 4]), 1, 2));
$limitIterator = new LimitIterator(new LoudIterator([1, 2, 3, 4]), 1, 2);
$limitIterator->rewind();
var_dump($limitIterator->getPosition(), $limitIterator->current());
try {
    $limitIterator->seek(5);
} catch (OutOfBoundsException $caughtError) {
    showError($caughtError);
}
try {
    $limitIterator->seek(0);
} catch (OutOfBoundsException $caughtError) {
    showError($caughtError);
}
try {
    new LimitIterator(new ArrayIterator([]), -1);
} catch (ValueError $caughtError) {
    showError($caughtError);
}
$seekLimit = new LimitIterator(new ArrayIterator(range(0, 9)), 2, 5);
var_dump($seekLimit->seek(4), $seekLimit->current());

echo "== CachingIterator ==\n";
$cachingIterator = new CachingIterator(new ArrayIterator(['x' => 'a', 'y' => 'b', 'z' => 'c']));
foreach ($cachingIterator as $keyValue => $currentValue) {
    echo "$keyValue=$currentValue hasNext=", var_export($cachingIterator->hasNext(), true),
        " string=", (string) $cachingIterator, "\n";
}
var_dump($cachingIterator->getFlags());
$keyCaching = new CachingIterator(new ArrayIterator(['k1' => 'v1']), CachingIterator::TOSTRING_USE_KEY);
$keyCaching->rewind();
echo (string) $keyCaching, "\n";
$currentCaching = new CachingIterator(new ArrayIterator([5]), CachingIterator::TOSTRING_USE_CURRENT);
$currentCaching->rewind();
echo (string) $currentCaching, "\n";
$innerCaching = new CachingIterator(new class ([1]) extends ArrayIterator {
    public function __toString(): string
    {
        return 'inner';
    }
}, CachingIterator::TOSTRING_USE_INNER);
$innerCaching->rewind();
echo (string) $innerCaching, "\n";
$plainCaching = new CachingIterator(new ArrayIterator([1]), 0);
try {
    echo (string) $plainCaching;
} catch (BadMethodCallException $caughtError) {
    showError($caughtError);
}
try {
    $plainCaching->getCache();
} catch (BadMethodCallException $caughtError) {
    showError($caughtError);
}
try {
    new CachingIterator(new ArrayIterator([]), CachingIterator::TOSTRING_USE_KEY | CachingIterator::TOSTRING_USE_CURRENT);
} catch (ValueError $caughtError) {
    showError($caughtError);
}
try {
    $cachingIterator->setFlags(0);
} catch (InvalidArgumentException $caughtError) {
    showError($caughtError);
}
$fullCache = new CachingIterator(new ArrayIterator(['a' => 1, 'b' => 2]), CachingIterator::FULL_CACHE);
foreach ($fullCache as $unusedValue) {
}
var_dump($fullCache->getCache(), count($fullCache), isset($fullCache['a']), $fullCache['b']);
$fullCache['c'] = 3;
unset($fullCache['a']);
var_dump($fullCache->getCache());
$missingValue = $fullCache['zz'];

echo "== RecursiveCachingIterator ==\n";
$recursiveCaching = new RecursiveCachingIterator(new RecursiveArrayIterator([1, [2, 3]]));
foreach ($recursiveCaching as $keyValue => $currentValue) {
    echo "$keyValue hasChildren=", var_export($recursiveCaching->hasChildren(), true), "\n";
    if ($recursiveCaching->hasChildren()) {
        showIteration('  children', $recursiveCaching->getChildren());
    }
}

echo "== AppendIterator ==\n";
$appendIterator = new AppendIterator();
$appendIterator->append(new ArrayIterator([1, 2]));
$appendIterator->append(new ArrayIterator([]));
$appendIterator->append(new ArrayIterator(['a' => 3]));
foreach ($appendIterator as $keyValue => $currentValue) {
    echo "$keyValue=>$currentValue (iterator ", $appendIterator->getIteratorIndex(), ")\n";
}
var_dump(count($appendIterator->getArrayIterator()));

echo "== InfiniteIterator ==\n";
$infiniteIterator = new InfiniteIterator(new ArrayIterator([1, 2, 3]));
$takenItems = [];
foreach (new LimitIterator($infiniteIterator, 0, 7) as $currentValue) {
    $takenItems[] = $currentValue;
}
echo implode(',', $takenItems), "\n";

echo "== EmptyIterator ==\n";
$emptyIterator = new EmptyIterator();
var_dump($emptyIterator->valid());
try {
    $emptyIterator->current();
} catch (BadMethodCallException $caughtError) {
    showError($caughtError);
}
try {
    $emptyIterator->key();
} catch (BadMethodCallException $caughtError) {
    showError($caughtError);
}

echo "== Errors of the dual iterators ==\n";
class NoParentIterator extends IteratorIterator
{
    public function __construct() {}
}
try {
    (new NoParentIterator())->valid();
} catch (Error $caughtError) {
    showError($caughtError);
}
try {
    $twiceIterator = new IteratorIterator(new ArrayIterator([]));
    $twiceIterator->__construct(new ArrayIterator([]));
} catch (BadMethodCallException $caughtError) {
    showError($caughtError);
}
try {
    clone new IteratorIterator(new ArrayIterator([]));
} catch (Error $caughtError) {
    showError($caughtError);
}
$forwardIterator = new IteratorIterator(new ArrayIterator([3, 1, 2]));
var_dump($forwardIterator->count());
try {
    $forwardIterator->noSuchMethod();
} catch (Error $caughtError) {
    showError($caughtError);
}
$throwingIterator = new IteratorIterator(new class implements Iterator {
    public function rewind(): void {}
    public function valid(): bool
    {
        return true;
    }
    public function current(): mixed
    {
        throw new RuntimeException('current failed');
    }
    public function key(): mixed
    {
        return 0;
    }
    public function next(): void {}
});
try {
    $throwingIterator->rewind();
} catch (RuntimeException $caughtError) {
    showError($caughtError);
}
var_dump($throwingIterator->valid());

echo "== RecursiveIteratorIterator modes ==\n";
$treeArray = ['a' => 1, 'b' => ['c' => 2, 'd' => ['e' => 3]], 'f' => 4];
foreach ([
    'LEAVES_ONLY' => RecursiveIteratorIterator::LEAVES_ONLY,
    'SELF_FIRST' => RecursiveIteratorIterator::SELF_FIRST,
    'CHILD_FIRST' => RecursiveIteratorIterator::CHILD_FIRST,
] as $modeName => $modeValue) {
    $recursiveIterator = new RecursiveIteratorIterator(new RecursiveArrayIterator($treeArray), $modeValue);
    echo "$modeName:";
    foreach ($recursiveIterator as $keyValue => $currentValue) {
        echo " $keyValue@", $recursiveIterator->getDepth(), is_array($currentValue) ? '[]' : "=$currentValue";
    }
    echo "\n";
}
$depthIterator = new RecursiveIteratorIterator(new RecursiveArrayIterator($treeArray), RecursiveIteratorIterator::SELF_FIRST);
$depthIterator->setMaxDepth(1);
var_dump($depthIterator->getMaxDepth());
showIteration('max depth 1', $depthIterator);
$depthIterator->setMaxDepth();
var_dump($depthIterator->getMaxDepth());
try {
    $depthIterator->setMaxDepth(-5);
} catch (ValueError $caughtError) {
    showError($caughtError);
}
try {
    new RecursiveIteratorIterator(new ArrayIterator([]));
} catch (InvalidArgumentException $caughtError) {
    showError($caughtError);
}

echo "== RecursiveIteratorIterator hooks ==\n";
class HookedIterator extends RecursiveIteratorIterator
{
    public function beginIteration(): void
    {
        echo "  beginIteration\n";
    }
    public function endIteration(): void
    {
        echo "  endIteration\n";
    }
    public function callHasChildren(): bool
    {
        $hasChildren = parent::callHasChildren();
        echo "  callHasChildren(", $this->key(), ") = ", var_export($hasChildren, true), "\n";
        return $hasChildren;
    }
    public function callGetChildren(): RecursiveIterator
    {
        echo "  callGetChildren(", $this->key(), ")\n";
        return parent::callGetChildren();
    }
    public function beginChildren(): void
    {
        echo "  beginChildren at depth ", $this->getDepth(), "\n";
    }
    public function endChildren(): void
    {
        echo "  endChildren at depth ", $this->getDepth(), "\n";
    }
    public function nextElement(): void
    {
        echo "  nextElement ", $this->key(), "\n";
    }
}
$hookedIterator = new HookedIterator(new RecursiveArrayIterator([1, [2, 3], 4]), RecursiveIteratorIterator::SELF_FIRST);
foreach ($hookedIterator as $keyValue => $currentValue) {
    echo "visit $keyValue\n";
}
var_dump($hookedIterator->getSubIterator() instanceof RecursiveArrayIterator, $hookedIterator->getSubIterator(5));

echo "== CATCH_GET_CHILD ==\n";
class FailingChildIterator extends RecursiveArrayIterator
{
    public function getChildren(): ?RecursiveArrayIterator
    {
        throw new RuntimeException('no children for ' . $this->key());
    }
}
showIteration('caught', new RecursiveIteratorIterator(
    new FailingChildIterator([1, [2], 3]),
    RecursiveIteratorIterator::LEAVES_ONLY,
    RecursiveIteratorIterator::CATCH_GET_CHILD
));
try {
    showIteration('thrown', new RecursiveIteratorIterator(new FailingChildIterator([1, [2], 3])));
} catch (RuntimeException $caughtError) {
    echo "\n";
    showError($caughtError);
}

echo "== RecursiveTreeIterator ==\n";
$treeIterator = new RecursiveTreeIterator(new RecursiveArrayIterator(['a' => 1, 'b' => ['c' => 2, 'd' => [3]], 'e' => 4]));
foreach ($treeIterator as $keyValue => $currentValue) {
    echo "[$keyValue] $currentValue\n";
}
$keyTree = new RecursiveTreeIterator(new RecursiveArrayIterator([1, [2]]), 0);
$keyTree->setPrefixPart(RecursiveTreeIterator::PREFIX_LEFT, '>');
$keyTree->setPostfix('<');
foreach ($keyTree as $keyValue => $currentValue) {
    echo "$keyValue | $currentValue | ", $keyTree->getEntry(), " | ", $keyTree->getPrefix(), "\n";
}
try {
    $keyTree->setPrefixPart(9, 'x');
} catch (ValueError $caughtError) {
    showError($caughtError);
}
$bypassTree = new RecursiveTreeIterator(new RecursiveArrayIterator([1, [2]]), RecursiveTreeIterator::BYPASS_CURRENT);
foreach ($bypassTree as $keyValue => $currentValue) {
    echo json_encode($keyValue), ' ', json_encode($currentValue), "\n";
}

echo "== RegexIterator ==\n";
$wordItems = ['apple' => 'a1', 'banana' => 'b22', 'cherry' => 'c', 'date' => 'd333'];
showIteration('match', new RegexIterator(new ArrayIterator($wordItems), '/\d+/'));
showIteration('get match', new RegexIterator(new ArrayIterator($wordItems), '/(\w)(\d+)/', RegexIterator::GET_MATCH));
showIteration('all matches', new RegexIterator(new ArrayIterator(['x1y2', 'z']), '/\d/', RegexIterator::ALL_MATCHES));
showIteration('split', new RegexIterator(new ArrayIterator(['a,b', 'c']), '/,/', RegexIterator::SPLIT));
$replaceIterator = new RegexIterator(new ArrayIterator($wordItems), '/\d/', RegexIterator::REPLACE);
$replaceIterator->replacement = '#';
showIteration('replace', $replaceIterator);
showIteration('use key', new RegexIterator(new ArrayIterator($wordItems), '/an/', RegexIterator::MATCH, RegexIterator::USE_KEY));
showIteration('invert', new RegexIterator(new ArrayIterator($wordItems), '/\d/', RegexIterator::MATCH, RegexIterator::INVERT_MATCH));
$settingIterator = new RegexIterator(new ArrayIterator([]), '/x/i', RegexIterator::SPLIT, 0, PREG_SPLIT_NO_EMPTY);
var_dump($settingIterator->getRegex(), $settingIterator->getMode(), $settingIterator->getFlags(), $settingIterator->getPregFlags());
try {
    $settingIterator->setMode(9);
} catch (ValueError $caughtError) {
    showError($caughtError);
}
try {
    new RegexIterator(new ArrayIterator([]), '/(/');
} catch (InvalidArgumentException $caughtError) {
    showError($caughtError);
}
showIteration('recursive', new RecursiveIteratorIterator(
    new RecursiveRegexIterator(new RecursiveArrayIterator(['ab', ['ac', 'bc'], 'ad']), '/^a/')
));

echo "== MultipleIterator ==\n";
$multipleIterator = new MultipleIterator(MultipleIterator::MIT_NEED_ANY | MultipleIterator::MIT_KEYS_ASSOC);
$multipleIterator->attachIterator(new ArrayIterator([1, 2, 3]), 'first');
$multipleIterator->attachIterator(new ArrayIterator(['a', 'b']), 'second');
foreach ($multipleIterator as $keyItems => $valueItems) {
    echo json_encode($keyItems), ' ', json_encode($valueItems), "\n";
}
var_dump($multipleIterator->countIterators(), $multipleIterator->getFlags());
try {
    $multipleIterator->attachIterator(new ArrayIterator([]), 'first');
} catch (InvalidArgumentException $caughtError) {
    showError($caughtError);
}
$allIterator = new MultipleIterator();
$shortIterator = new ArrayIterator([1]);
$allIterator->attachIterator($shortIterator);
$allIterator->attachIterator(new ArrayIterator([1, 2]));
showIteration('need all', $allIterator);
$allIterator->next();
try {
    $allIterator->current();
} catch (RuntimeException $caughtError) {
    showError($caughtError);
}
$allIterator->detachIterator($shortIterator);
var_dump($allIterator->containsIterator($shortIterator), $allIterator->countIterators());
try {
    (new MultipleIterator())->key();
} catch (RuntimeException $caughtError) {
    showError($caughtError);
}
