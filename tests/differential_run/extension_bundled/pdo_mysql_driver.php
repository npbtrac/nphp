<?php
// pdo_mysql against a MySQL server named by NPHP_TEST_MYSQL_DSN (with
// NPHP_TEST_MYSQL_USER and NPHP_TEST_MYSQL_PASSWORD), for example
// "mysql:host=127.0.0.1;port=3306;dbname=test": emulated and native
// prepares, the typed values, errors in each error mode, transactions,
// several result sets, unbuffered queries and column metadata. Without a
// server it only checks what needs none.
var_dump(in_array('mysql', PDO::getAvailableDrivers()), extension_loaded('mysqlnd'));
var_dump(Pdo\Mysql::ATTR_USE_BUFFERED_QUERY, Pdo\Mysql::ATTR_LOCAL_INFILE_DIRECTORY);
try {
    new PDO('mysql:host=127.0.0.1;port=1;dbname=none', 'nobody', 'nothing');
} catch (PDOException $connectError) {
    var_dump($connectError->getMessage(), $connectError->getCode(), $connectError->errorInfo);
}
try {
    new PDO('mysql:host=127.0.0.1;port=1;charset=nonsense');
} catch (PDOException $charsetError) {
    var_dump($charsetError->getMessage());
}

$serverDsn = getenv('NPHP_TEST_MYSQL_DSN');
if ($serverDsn === false || $serverDsn === '') {
    echo "no server\n";
    return;
}
$userName = (string) getenv('NPHP_TEST_MYSQL_USER');
$passwordText = (string) getenv('NPHP_TEST_MYSQL_PASSWORD');
try {
    $mysqlHandle = new PDO($serverDsn, $userName, $passwordText);
} catch (PDOException $serverError) {
    echo "no server\n";
    return;
}

var_dump(get_class($mysqlHandle), $mysqlHandle->getAttribute(PDO::ATTR_DRIVER_NAME));
var_dump($mysqlHandle->getAttribute(PDO::ATTR_CLIENT_VERSION));
var_dump(is_string($mysqlHandle->getAttribute(PDO::ATTR_SERVER_VERSION)));
var_dump(is_string($mysqlHandle->getAttribute(PDO::ATTR_SERVER_INFO)));
var_dump(str_contains($mysqlHandle->getAttribute(PDO::ATTR_CONNECTION_STATUS), ' via '));
foreach ([PDO::ATTR_AUTOCOMMIT, PDO::ATTR_EMULATE_PREPARES, Pdo\Mysql::ATTR_USE_BUFFERED_QUERY,
    Pdo\Mysql::ATTR_LOCAL_INFILE, Pdo\Mysql::ATTR_LOCAL_INFILE_DIRECTORY, PDO::ATTR_FETCH_TABLE_NAMES,
    PDO::ATTR_DEFAULT_STR_PARAM] as $attributeId) {
    var_dump($mysqlHandle->getAttribute($attributeId));
}
var_dump($mysqlHandle->quote("a'b\"c\\d\0e\n\r\x1a"), $mysqlHandle->quote('x', PDO::PARAM_LOB));
var_dump($mysqlHandle->quote('x', PDO::PARAM_STR | PDO::PARAM_STR_NATL));

$mysqlHandle->exec('create temporary table value_table (
    id int auto_increment primary key, tiny_value tinyint, big_value bigint unsigned,
    fill_value int(5) zerofill, float_value float, double_value double, decimal_value decimal(10,2),
    text_value varchar(20) not null default \'\', blob_value blob, bit_value bit(4), year_value year,
    date_value date, time_value time(2), stamp_value datetime(3), json_value json, unique key (text_value))');
var_dump($mysqlHandle->exec("insert into value_table (tiny_value, big_value, fill_value, float_value,
    double_value, decimal_value, text_value, blob_value, bit_value, year_value, date_value, time_value,
    stamp_value, json_value) values (-5, 18446744073709551615, 42, 0.1, 2.5, 3.25, 'first', 'blob',
    b'0101', 2024, '2020-01-02', '-10:11:12.5', '2020-01-02 03:04:05.678', '[1, 2]'),
    (null, 7, null, null, null, null, 'second', null, null, null, null, null, null, null)"));
var_dump($mysqlHandle->lastInsertId());

foreach ([true, false] as $isEmulated) {
    $mysqlHandle->setAttribute(PDO::ATTR_EMULATE_PREPARES, $isEmulated);
    echo $isEmulated ? "emulated\n" : "native\n";
    $selectStatement = $mysqlHandle->prepare('select * from value_table where id >= ? order by id');
    var_dump($selectStatement->execute([1]), $selectStatement->rowCount(), $selectStatement->columnCount());
    var_dump($selectStatement->fetchAll(PDO::FETCH_ASSOC));
    $namedStatement = $mysqlHandle->prepare('select text_value, :plus + 1 as plus_value from value_table where text_value = :name');
    $namedStatement->bindValue(':name', 'first');
    $namedStatement->bindValue(':plus', 41, PDO::PARAM_INT);
    $namedStatement->execute();
    var_dump($namedStatement->fetch(PDO::FETCH_NUM));
    $metaStatement = $mysqlHandle->query('select id, text_value, decimal_value, blob_value, bit_value from value_table');
    for ($columnIndex = 0; $columnIndex < 5; $columnIndex++) {
        var_dump($metaStatement->getColumnMeta($columnIndex));
    }
    $metaStatement->closeCursor();
}
$mysqlHandle->setAttribute(PDO::ATTR_EMULATE_PREPARES, true);

$mysqlHandle->setAttribute(PDO::ATTR_STRINGIFY_FETCHES, true);
var_dump($mysqlHandle->query('select id, float_value, bit_value from value_table order by id limit 1')->fetch(PDO::FETCH_NUM));
$mysqlHandle->setAttribute(PDO::ATTR_STRINGIFY_FETCHES, false);

foreach ([PDO::ERRMODE_SILENT, PDO::ERRMODE_WARNING, PDO::ERRMODE_EXCEPTION] as $errorMode) {
    $mysqlHandle->setAttribute(PDO::ATTR_ERRMODE, $errorMode);
    try {
        var_dump($mysqlHandle->query('select * from missing_table'));
        var_dump($mysqlHandle->errorCode(), $mysqlHandle->errorInfo());
        var_dump($mysqlHandle->exec('insert into value_table (text_value) values (\'first\')'));
        var_dump($mysqlHandle->errorInfo());
    } catch (PDOException $queryError) {
        var_dump($queryError->getMessage(), $queryError->getCode(), $queryError->errorInfo);
    }
    $mysqlHandle->setAttribute(PDO::ATTR_EMULATE_PREPARES, false);
    try {
        var_dump($mysqlHandle->prepare('select ?, :named'));
        var_dump($mysqlHandle->errorInfo());
        $shortStatement = $mysqlHandle->prepare('select ?, ?');
        var_dump($shortStatement->execute([1]), $shortStatement->errorInfo());
    } catch (PDOException $prepareError) {
        var_dump($prepareError->getMessage(), $prepareError->errorInfo);
    }
    $mysqlHandle->setAttribute(PDO::ATTR_EMULATE_PREPARES, true);
}

var_dump($mysqlHandle->beginTransaction(), $mysqlHandle->inTransaction());
$mysqlHandle->exec("insert into value_table (text_value) values ('third')");
var_dump($mysqlHandle->rollBack(), $mysqlHandle->inTransaction());
var_dump($mysqlHandle->query("select count(*) from value_table")->fetchColumn());

$rowsetStatement = $mysqlHandle->query('select 1 as one_value; select 2 as two_value, 3; update value_table set tiny_value = 1 where id = 0');
do {
    var_dump($rowsetStatement->columnCount(), $rowsetStatement->fetchAll(PDO::FETCH_NUM));
} while ($rowsetStatement->nextRowset());
var_dump($rowsetStatement->nextRowset());

$mysqlHandle->setAttribute(Pdo\Mysql::ATTR_USE_BUFFERED_QUERY, false);
$unbufferedStatement = $mysqlHandle->query('select id from value_table order by id');
var_dump($unbufferedStatement->rowCount(), $unbufferedStatement->fetch(PDO::FETCH_NUM));
try {
    $mysqlHandle->query('select 1');
} catch (PDOException $pendingError) {
    var_dump($pendingError->getMessage());
}
unset($unbufferedStatement);
var_dump($mysqlHandle->query('select 5')->fetchColumn());
$mysqlHandle->setAttribute(Pdo\Mysql::ATTR_USE_BUFFERED_QUERY, true);

$connectedHandle = PDO::connect($serverDsn, $userName, $passwordText, [PDO::ATTR_EMULATE_PREPARES => false]);
var_dump(get_class($connectedHandle), $connectedHandle->getAttribute(PDO::ATTR_EMULATE_PREPARES));
$connectedHandle->exec('do 1 + \'a\'');
var_dump($connectedHandle->getWarningCount());
var_dump($connectedHandle->query('select 1 + \'a\'')->fetchColumn(), $connectedHandle->getWarningCount());
$connectedHandle->exec('do 1');
var_dump($connectedHandle->getWarningCount());
try {
    new PDO($serverDsn, $userName, $passwordText, [Pdo\Mysql::ATTR_INIT_COMMAND => 'nonsense']);
} catch (PDOException $initError) {
    var_dump($initError->getCode());
}
