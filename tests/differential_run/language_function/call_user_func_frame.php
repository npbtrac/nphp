<?php
// call_user_func() written in a namespace is resolved when it runs, so
// PHP runs it as a function with a stack frame of its own; written at the
// top level or as \\call_user_func() it is compiled away.
namespace App;

function throwError($errorValue)
{
    throw new \Exception("thrown $errorValue");
}

function printTrace(\Throwable $caughtError)
{
    echo preg_replace("/[^ ]*differential_run/", "", $caughtError->getTraceAsString()), "\n";
}

try {
    call_user_func("App\\throwError", 1);
} catch (\Exception $caughtError) {
    printTrace($caughtError);
}
try {
    \call_user_func("App\\throwError", 2);
} catch (\Exception $caughtError) {
    printTrace($caughtError);
}
try {
    call_user_func_array(fn () => throwError(3), []);
} catch (\Exception $caughtError) {
    printTrace($caughtError);
}
try {
    call_user_func("missing_function");
} catch (\TypeError $caughtError) {
    echo $caughtError->getMessage(), "\n";
    printTrace($caughtError);
}
