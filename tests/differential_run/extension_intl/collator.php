<?php
// Collator and the collator_*() functions on root collation of ASCII and
// Latin letters.
$collator = new Collator('en_US');
foreach ([['a', 'b'], ['b', 'a'], ['a', 'A'], ['a', 'a'], ['abc', 'abd'], ['e', "\u{e9}"], ['', 'a'], ['10', '9']] as [$left, $right]) {
    var_dump($collator->compare($left, $right), collator_compare($collator, $right, $left));
}
var_dump($collator->compare("\xff", 'a'), $collator->getErrorCode(), $collator->getErrorMessage(), intl_get_error_code());
var_dump($collator->compare('a', "\xc3"), intl_get_error_message());
var_dump($collator->getStrength(), $collator->setStrength(Collator::PRIMARY), $collator->getStrength(), $collator->compare('a', 'A'), $collator->compare('e', "\u{e9}"));
$collator->setStrength(Collator::DEFAULT_STRENGTH);
var_dump($collator->getAttribute(Collator::CASE_FIRST), $collator->setAttribute(Collator::CASE_FIRST, Collator::UPPER_FIRST), $collator->getAttribute(Collator::CASE_FIRST), $collator->compare('a', 'A'));
var_dump($collator->setAttribute(Collator::NUMERIC_COLLATION, Collator::ON), $collator->compare('10', '9'));
$collator->setAttribute(Collator::NUMERIC_COLLATION, Collator::OFF);
var_dump($collator->setAttribute(999, 1), $collator->getErrorCode(), $collator->getErrorMessage());
var_dump($collator->getAttribute(999), intl_get_error_message());
var_dump($collator->setAttribute(Collator::STRENGTH, 77), $collator->getErrorMessage());
$collator->setAttribute(Collator::CASE_FIRST, Collator::OFF);

$words = ['pear', 'Apple', 'banana', 'apple', 'cherry', 'Banana', 'äpfel', 'zebra', ''];
$sorted = $words;
var_dump($collator->sort($sorted), $sorted);
$sorted = $words;
var_dump(collator_sort_with_sort_keys($collator, $sorted), $sorted);
$assoc = ['x' => 'pear', 'y' => 'Apple', 5 => 'apple', 'z' => 'Zoo'];
var_dump($collator->asort($assoc), $assoc);
$mixed = ['10', '9', '2', 'b', 'a', 1.5, 3, '1e1', ' 7', 'x10', null, true];
$sorted = $mixed;
$collator->sort($sorted);
var_dump($sorted);
$sorted = $mixed;
$collator->sort($sorted, Collator::SORT_NUMERIC);
var_dump($sorted);
$sorted = ['10', '9', '2', 'b', 'a', 1.5, 3];
$collator->sort($sorted, Collator::SORT_STRING);
var_dump($sorted);
$sorted = ['b', 'a', ['nested'], 2];
var_dump($collator->sortWithSortKeys($sorted), $sorted);
$broken = ['a', "\xff"];
var_dump($collator->sort($broken), $broken, $collator->getErrorMessage());
var_dump($collator->sortWithSortKeys($broken), $collator->getErrorMessage());
$empty = [];
var_dump($collator->sort($empty), $collator->sortWithSortKeys($empty), $empty);
class Name
{
    public function __construct(private string $text)
    {
    }

    public function __toString(): string
    {
        return $this->text;
    }
}
$objects = [new Name('b'), new Name('a'), 'c'];
$collator->asort($objects);
foreach ($objects as $key => $object) {
    echo $key, '=', $object, "\n";
}

var_dump(bin2hex($collator->getSortKey('abc')) === bin2hex($collator->getSortKey('abc')), $collator->getSortKey('a') < $collator->getSortKey('b'));
var_dump(strlen($collator->getSortKey('')) >= 0, $collator->getSortKey("\xff"), $collator->getErrorMessage());

var_dump((new Collator('de_DE'))->getLocale(Locale::VALID_LOCALE), $collator->getLocale(Locale::ACTUAL_LOCALE) !== false);
var_dump($collator->getLocale(9), $collator->getErrorMessage());

$root = collator_create('');
var_dump($root instanceof Collator, collator_get_error_code($root), collator_get_error_message($root));
var_dump(collator_create(str_repeat('x', 200)), intl_get_error_message());
try {
    new Collator(str_repeat('x', 200));
} catch (IntlException $e) {
    echo get_class($e), ': ', $e->getMessage(), "\n";
}
try {
    clone $collator;
} catch (Error $e) {
    echo get_class($e), ': ', $e->getMessage(), "\n";
}
try {
    $collator->__construct('en');
} catch (Error $e) {
    echo get_class($e), ': ', $e->getMessage(), "\n";
}
class LazyCollator extends Collator
{
    public function __construct()
    {
    }
}
$lazy = new LazyCollator();
foreach (['compare', 'getStrength'] as $method) {
    try {
        $method === 'compare' ? $lazy->compare('a', 'b') : $lazy->getStrength();
    } catch (Error $e) {
        echo get_class($e), ': ', $e->getMessage(), "\n";
    }
}
var_dump(Collator::SORT_NUMERIC, Collator::QUATERNARY, Collator::HIRAGANA_QUATERNARY_MODE);
