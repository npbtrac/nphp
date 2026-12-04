<?php
// defined() with a class constant or an enum case (Monolog's Logger does
// `defined(Level::class.'::'.$name)`), and the autoloader it runs.
namespace App;

enum LogLevel: int
{
    case Error = 400;
    public const DEFAULT_LEVEL = self::Error;
    private const HIDDEN_LEVEL = 1;

    public static function checkHidden(): bool
    {
        return \defined(self::class . '::HIDDEN_LEVEL');
    }
}

spl_autoload_register(function ($className) {
    echo "autoload $className\n";
    if ($className === 'App\LazyClass') {
        eval('namespace App; class LazyClass { const LAZY_VALUE = 1; }');
    }
});

var_dump(
    \defined(LogLevel::class . '::Error'),
    \defined(LogLevel::class . '::DEFAULT_LEVEL'),
    \defined(LogLevel::class . '::Missing'),
    \defined(LogLevel::class . '::HIDDEN_LEVEL'),
    LogLevel::checkHidden(),
    \defined('App\LazyClass::LAZY_VALUE'),
    \defined('App\MissingClass::VALUE'),
    \defined('PHP_VERSION'),
    \constant(LogLevel::class . '::Error'),
);
