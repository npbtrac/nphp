<?php
// An error handler that throws on the "Passing null to parameter"
// deprecation stops the built-in call: the exception reaches the caller
// (PHPUnit's convertDeprecationsToExceptions relies on it).
set_error_handler(function (int $errorLevel, string $errorMessage): bool {
    throw new ErrorException($errorMessage, 0, $errorLevel);
});

function trimLeft($value)
{
    return ltrim($value, '/');
}

try {
    $result = trimLeft(null);
    echo "not reached: ", var_export($result, true), "\n";
} catch (ErrorException $caughtError) {
    echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
}

try {
    echo strlen(null), "\n";
} catch (ErrorException $caughtError) {
    echo $caughtError->getMessage(), "\n";
}

$callbackResults = [];
try {
    $callbackResults = array_map('trim', ['a ', null, ' c']);
} catch (ErrorException $caughtError) {
    echo 'array_map: ', $caughtError->getMessage(), "\n";
}
var_dump($callbackResults);

restore_error_handler();
var_dump(ltrim(null));
