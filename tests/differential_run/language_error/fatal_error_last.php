<?php
// A fatal error while a class is autoloaded: the shutdown function sees
// it with error_get_last() (Laravel renders fatal errors this way).
register_shutdown_function(function () {
    $lastError = error_get_last();
    unset($lastError["trace"]);
    var_dump($lastError);
});
ini_set("display_errors", "0");
@file_get_contents(__DIR__ . "/missing_file.txt");
spl_autoload_register(function ($className) {
    require __DIR__ . "/fatal_error_last_include/broken_class.inc";
});
function makeBroken()
{
    return new BrokenClass();
}
makeBroken();
echo "not reached\n";
