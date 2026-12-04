<?php
// A built-in function's `callable` parameter says why the value can't be
// called, as php-src's Z_PARAM_FUNC does.
$numberItems = [3, 1, 2];
foreach (['missing_function', null, 42, [1, 2, 3]] as $callbackValue) {
    try {
        usort($numberItems, $callbackValue);
    } catch (TypeError $caughtError) {
        echo $caughtError->getMessage(), "\n";
    }
}
try {
    array_walk($numberItems, 'missing_function');
} catch (TypeError $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
try {
    register_shutdown_function('missing_function');
} catch (TypeError $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
