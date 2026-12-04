<?php
// The methods a driver adds to a PDO object connected with it (php-src's
// pdo_hash_methods()): pdo_sqlite's sqlite*() methods, deprecated in PHP
// 8.5, how the engine sees them (method_exists(), is_callable(),
// reflection, callables), and what other objects get.
$sqliteHandle = new PDO('sqlite::memory:');
var_dump($sqliteHandle->sqliteCreateFunction('twice_value', fn ($inputValue) => $inputValue * 2));
var_dump($sqliteHandle->query('SELECT twice_value(21)')->fetchColumn());
var_dump($sqliteHandle->sqliteCreateAggregate(
    'joined_text',
    fn ($contextValue, $rowNumber, $inputValue) => ($contextValue ?? '') . $inputValue,
    fn ($contextValue, $rowNumber) => strtoupper((string) $contextValue),
));
var_dump($sqliteHandle->query("SELECT joined_text(x) FROM (SELECT 'a' AS x UNION ALL SELECT 'b')")->fetchColumn());
var_dump($sqliteHandle->sqliteCreateCollation('reversed_order', fn ($leftText, $rightText) => strcmp($rightText, $leftText)));
var_dump($sqliteHandle->query("SELECT x FROM (SELECT 'a' AS x UNION ALL SELECT 'b') ORDER BY x COLLATE reversed_order")->fetchAll(PDO::FETCH_COLUMN));

var_dump(method_exists($sqliteHandle, 'sqliteCreateFunction'));
var_dump(method_exists($sqliteHandle, 'SQLITECREATEFUNCTION'));
var_dump(method_exists('PDO', 'sqliteCreateFunction'));
var_dump(method_exists($sqliteHandle, 'pgsqlGetPid'));
var_dump(is_callable([$sqliteHandle, 'sqliteCreateCollation']));
var_dump(is_callable([$sqliteHandle, 'pgsqlLOBCreate']));
var_dump(in_array('sqliteCreateFunction', get_class_methods($sqliteHandle), true));
var_dump((new ReflectionObject($sqliteHandle))->hasMethod('sqliteCreateFunction'));
try {
    new ReflectionMethod($sqliteHandle, 'sqliteCreateFunction');
} catch (ReflectionException $reflectionError) {
    echo get_class($reflectionError), ': ', $reflectionError->getMessage(), "\n";
}

$functionCallable = $sqliteHandle->sqliteCreateFunction(...);
var_dump($functionCallable('plus_one', fn ($inputValue) => $inputValue + 1));
var_dump($sqliteHandle->query('SELECT plus_one(1)')->fetchColumn());
var_dump(call_user_func([$sqliteHandle, 'sqliteCreateFunction'], 'minus_one', fn ($inputValue) => $inputValue - 1, 1));
var_dump($sqliteHandle->query('SELECT minus_one(1)')->fetchColumn());

foreach ([
    fn () => $sqliteHandle->sqliteCreateFunction(),
    fn () => $sqliteHandle->sqliteCreateFunction('bad_callback', 'no_such_function'),
    fn () => $sqliteHandle->pgsqlGetPid(),
    fn () => $sqliteHandle->noSuchMethod(),
] as $failingCall) {
    try {
        var_dump($failingCall());
    } catch (Throwable $callError) {
        echo get_class($callError), ': ', $callError->getMessage(), "\n";
    }
}

// The driver-specific class and a user subclass have them too.
$specificHandle = new Pdo\Sqlite('sqlite::memory:');
var_dump($specificHandle->sqliteCreateFunction('three_value', fn () => 3));
var_dump($specificHandle->query('SELECT three_value()')->fetchColumn());
class CallingPdo extends PDO
{
    public function __call($methodName, $argumentItems)
    {
        return "__call($methodName)";
    }
}
class PlainPdo extends PDO
{
}
var_dump((new PlainPdo('sqlite::memory:'))->sqliteCreateFunction('four_value', fn () => 4));
var_dump((new CallingPdo('sqlite::memory:'))->sqliteCreateFunction('five_value', fn () => 5));

// Without a connection there are none.
$uninitializedHandle = (new ReflectionClass('PDO'))->newInstanceWithoutConstructor();
var_dump(method_exists($uninitializedHandle, 'sqliteCreateFunction'));
try {
    $uninitializedHandle->sqliteCreateFunction('six_value', fn () => 6);
} catch (Error $callError) {
    echo get_class($callError), ': ', $callError->getMessage(), "\n";
}

// A driver-specific class refuses another driver.
try {
    new Pdo\Pgsql('sqlite::memory:');
} catch (PDOException $classError) {
    echo get_class($classError), ': ', $classError->getMessage(), "\n";
}
var_dump(get_class(PDO::connect('sqlite::memory:')));
