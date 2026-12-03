<?php
// zend.exception_ignore_args leaves the arguments out of exception traces
// (the official Docker image's php.ini turns it on).
function throwWithArgument($argumentValue)
{
    throw new Exception("thrown");
}

foreach (["0", "1"] as $settingValue) {
    ini_set("zend.exception_ignore_args", $settingValue);
    try {
        throwWithArgument(["an", "array"]);
    } catch (Exception $caughtError) {
        echo preg_replace("/[^ ]*differential_run/", "", $caughtError->getTraceAsString()), "\n";
        var_dump(array_keys($caughtError->getTrace()[0]));
    }
}
