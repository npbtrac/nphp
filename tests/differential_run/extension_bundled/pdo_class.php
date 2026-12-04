<?php
// PDO's classes and constants, and connecting with a driver that isn't
// there (nphp has no PDO driver yet).
var_dump(extension_loaded('pdo'), function_exists('pdo_drivers'));
var_dump(PDO::FETCH_OBJ, PDO::FETCH_ASSOC, PDO::ATTR_ERRMODE, PDO::ERRMODE_EXCEPTION);
var_dump(PDO::PARAM_INT, PDO::PARAM_STR, PDO::ATTR_CASE, PDO::CASE_NATURAL);
var_dump(PDO::PARAM_INPUT_OUTPUT, PDO::ATTR_DEFAULT_FETCH_MODE, PDO::FETCH_DEFAULT);
var_dump(class_exists('PDOStatement'), class_exists('PDORow'));
var_dump(class_parents('PDOException'), class_implements('PDOStatement'));
foreach (['nodriver:memory', 'no colon'] as $sourceName) {
    try {
        new PDO($sourceName);
    } catch (PDOException $caughtError) {
        echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
        var_dump($caughtError->getCode(), $caughtError->errorInfo);
    }
}
