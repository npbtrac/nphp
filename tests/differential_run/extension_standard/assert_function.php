<?php
// assert(): an AssertionError with the assertion's text, a description
// or a Throwable of one's own; skipped (arguments too) when zend.assertions
// is 0.
namespace App;

function makeValue($valueText)
{
    echo "evaluated $valueText\n";
    return $valueText;
}

var_dump(assert(true), assert(1 === 1));
try {
    assert(makeValue('first') === null);
} catch (\AssertionError $caughtError) {
    var_dump($caughtError->getMessage(), $caughtError->getCode());
}
try {
    \assert(false, 'custom description');
} catch (\AssertionError $caughtError) {
    var_dump($caughtError->getMessage());
}
try {
    assert(false, new \RuntimeException('my own exception'));
} catch (\RuntimeException $caughtError) {
    var_dump(get_class($caughtError), $caughtError->getMessage());
}
try {
    assert(assertion: false);
} catch (\AssertionError $caughtError) {
    var_dump($caughtError->getMessage());
}

ini_set('zend.assertions', '0');
var_dump(assert(makeValue('second') === null));
ini_set('zend.assertions', '1');
echo "done\n";
