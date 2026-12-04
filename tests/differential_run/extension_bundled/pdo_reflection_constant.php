<?php
// Reflection reads #[\Deprecated] class constants (PDO::MYSQL_ATTR_*, a
// user class's) without the deprecation code reading them gets, and
// fetchObject() names a class that doesn't exist as zpp does.
$constantMap = (new ReflectionClass('PDO'))->getConstants();
var_dump($constantMap['MYSQL_ATTR_SSL_CA'] ?? null);
var_dump((new ReflectionClassConstant('PDO', 'MYSQL_ATTR_SSL_KEY'))->getValue());
var_dump((new ReflectionClass('PDO'))->getConstant('MYSQL_ATTR_SSL_CERT'));
var_dump(constant('PDO::MYSQL_ATTR_SSL_CAPATH'));
var_dump(PDO::MYSQL_ATTR_SSL_CIPHER);

class HolderClass
{
    #[\Deprecated]
    const OLD_VALUE = 1;
    const NEW_VALUE = 2;
}
var_dump((new ReflectionClass(HolderClass::class))->getConstants());
var_dump((new ReflectionClassConstant(HolderClass::class, 'OLD_VALUE'))->getValue());
var_dump(HolderClass::OLD_VALUE);

$statementHandle = (new PDO('sqlite::memory:'))->query('SELECT 1 AS one_value');
try {
    $statementHandle->fetchObject('class_does_not_exist');
} catch (TypeError $typeError) {
    echo $typeError->getMessage(), "\n";
}
