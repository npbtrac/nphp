<?php
// pdo_pgsql against a PostgreSQL server named by NPHP_TEST_PGSQL_DSN (with
// NPHP_TEST_PGSQL_USER and NPHP_TEST_PGSQL_PASSWORD), for example
// "pgsql:host=127.0.0.1;port=5432;dbname=test": emulated and native
// prepares, the typed values, errors in each error mode, transactions,
// scrollable cursors, unbuffered queries, large objects, COPY and column
// metadata. Without a server it only checks what needs none.
var_dump(in_array('pgsql', PDO::getAvailableDrivers()));
var_dump(Pdo\Pgsql::ATTR_DISABLE_PREPARES, Pdo\Pgsql::ATTR_RESULT_MEMORY_SIZE);
try {
    new PDO('pgsql:host=127.0.0.1;port=1;dbname=none', 'nobody', 'nothing');
} catch (PDOException $connectError) {
    var_dump($connectError->getMessage(), $connectError->getCode(), $connectError->errorInfo);
}

$serverDsn = getenv('NPHP_TEST_PGSQL_DSN');
if ($serverDsn === false || $serverDsn === '') {
    echo "no server\n";
    return;
}
$userName = (string) getenv('NPHP_TEST_PGSQL_USER');
$passwordText = (string) getenv('NPHP_TEST_PGSQL_PASSWORD');
try {
    $pgsqlHandle = new PDO($serverDsn, $userName, $passwordText);
} catch (PDOException $serverError) {
    echo "no server\n";
    return;
}

var_dump(get_class($pgsqlHandle), $pgsqlHandle->getAttribute(PDO::ATTR_DRIVER_NAME));
var_dump(is_string($pgsqlHandle->getAttribute(PDO::ATTR_CLIENT_VERSION)));
var_dump(is_string($pgsqlHandle->getAttribute(PDO::ATTR_SERVER_VERSION)));
var_dump(str_starts_with($pgsqlHandle->getAttribute(PDO::ATTR_SERVER_INFO), 'PID: '));
var_dump($pgsqlHandle->getAttribute(PDO::ATTR_CONNECTION_STATUS));
var_dump($pgsqlHandle->errorInfo());
foreach ([PDO::ATTR_EMULATE_PREPARES, Pdo\Pgsql::ATTR_DISABLE_PREPARES] as $attributeId) {
    var_dump($pgsqlHandle->getAttribute($attributeId));
}
var_dump($pgsqlHandle->quote("a'b\\c"), $pgsqlHandle->quote("x\0y", PDO::PARAM_LOB));

$pgsqlHandle->exec('create temporary table value_table (
    id serial primary key, small_value smallint, big_value bigint, real_value real,
    double_value double precision, numeric_value numeric(10,2), bool_value boolean,
    text_value varchar(20) not null default \'\' unique, bytea_value bytea, date_value date,
    stamp_value timestamp, json_value jsonb)');
var_dump($pgsqlHandle->exec("insert into value_table (small_value, big_value, real_value, double_value,
    numeric_value, bool_value, text_value, bytea_value, date_value, stamp_value, json_value) values
    (-5, 9223372036854775807, 0.5, 'Infinity', 3.25, true, 'first', '\\x00ff', '2020-01-02',
    '2020-01-02 03:04:05.678', '[1, 2]'),
    (null, 7, null, 'NaN', null, false, 'second', null, null, null, null)"));
var_dump($pgsqlHandle->lastInsertId(), $pgsqlHandle->lastInsertId('value_table_id_seq'));

foreach ([true, false] as $isEmulated) {
    $pgsqlHandle->setAttribute(PDO::ATTR_EMULATE_PREPARES, $isEmulated);
    echo $isEmulated ? "emulated\n" : "native\n";
    $selectStatement = $pgsqlHandle->prepare('select * from value_table where id >= ? order by id');
    var_dump($selectStatement->execute([1]), $selectStatement->rowCount(), $selectStatement->columnCount());
    foreach ($selectStatement->fetchAll(PDO::FETCH_ASSOC) as $rowValue) {
        if (is_resource($rowValue['bytea_value'])) {
            $rowValue['bytea_value'] = bin2hex(stream_get_contents($rowValue['bytea_value']));
        }
        var_dump($rowValue);
    }
    $namedStatement = $pgsqlHandle->prepare('select text_value, :plus::int + 1 as plus_value, :flag::boolean as flag_value from value_table where text_value = :name');
    $namedStatement->bindValue(':name', 'first');
    $namedStatement->bindValue(':plus', 41, PDO::PARAM_INT);
    $namedStatement->bindValue(':flag', false, PDO::PARAM_BOOL);
    $namedStatement->execute();
    var_dump($namedStatement->fetch(PDO::FETCH_NUM));
    $metaStatement = $pgsqlHandle->query('select id, text_value, numeric_value, bytea_value, bool_value from value_table');
    for ($columnIndex = 0; $columnIndex < 5; $columnIndex++) {
        $columnMeta = $metaStatement->getColumnMeta($columnIndex);
        unset($columnMeta['pgsql:table_oid']);
        var_dump($columnMeta);
    }
    $metaStatement->closeCursor();
}
$pgsqlHandle->setAttribute(PDO::ATTR_EMULATE_PREPARES, false);

$pgsqlHandle->setAttribute(PDO::ATTR_STRINGIFY_FETCHES, true);
var_dump($pgsqlHandle->query('select id, real_value, bool_value from value_table order by id limit 1')->fetch(PDO::FETCH_NUM));
$pgsqlHandle->setAttribute(PDO::ATTR_STRINGIFY_FETCHES, false);

foreach ([PDO::ERRMODE_SILENT, PDO::ERRMODE_WARNING, PDO::ERRMODE_EXCEPTION] as $errorMode) {
    $pgsqlHandle->setAttribute(PDO::ATTR_ERRMODE, $errorMode);
    try {
        var_dump($pgsqlHandle->query('select * from missing_table'));
        var_dump($pgsqlHandle->errorCode(), $pgsqlHandle->errorInfo());
        var_dump($pgsqlHandle->exec('insert into value_table (text_value) values (\'first\')'));
        var_dump($pgsqlHandle->errorInfo());
    } catch (PDOException $queryError) {
        var_dump($queryError->getMessage(), $queryError->getCode(), $queryError->errorInfo);
    }
    try {
        var_dump($pgsqlHandle->prepare('select ?, :named'));
        var_dump($pgsqlHandle->errorInfo());
        $shortStatement = $pgsqlHandle->prepare('select ?::int, ?::int');
        var_dump($shortStatement->execute([1]), $shortStatement->errorInfo());
    } catch (PDOException $prepareError) {
        var_dump($prepareError->getMessage(), $prepareError->errorInfo);
    }
}
$pgsqlHandle->setAttribute(PDO::ATTR_ERRMODE, PDO::ERRMODE_EXCEPTION);

var_dump($pgsqlHandle->beginTransaction(), $pgsqlHandle->inTransaction());
$pgsqlHandle->exec("insert into value_table (text_value) values ('third')");
var_dump($pgsqlHandle->rollBack(), $pgsqlHandle->inTransaction());
var_dump($pgsqlHandle->query('select count(*) from value_table')->fetchColumn());

$scrollStatement = $pgsqlHandle->prepare('select id from value_table order by id', [PDO::ATTR_CURSOR => PDO::CURSOR_SCROLL]);
$scrollStatement->execute();
var_dump($scrollStatement->fetch(PDO::FETCH_NUM, PDO::FETCH_ORI_LAST));
var_dump($scrollStatement->fetch(PDO::FETCH_NUM, PDO::FETCH_ORI_FIRST));
var_dump($scrollStatement->fetch(PDO::FETCH_NUM, PDO::FETCH_ORI_ABS, 2));
var_dump($scrollStatement->fetch(PDO::FETCH_NUM, PDO::FETCH_ORI_NEXT));

$pgsqlHandle->setAttribute(PDO::ATTR_PREFETCH, false);
$unbufferedStatement = $pgsqlHandle->query('select generate_series(1, 3)');
var_dump($unbufferedStatement->fetch(PDO::FETCH_NUM), $pgsqlHandle->query('select 5')->fetchColumn());
var_dump($unbufferedStatement->fetchAll(PDO::FETCH_NUM));
$pgsqlHandle->setAttribute(PDO::ATTR_PREFETCH, true);

$connectedHandle = PDO::connect($serverDsn, $userName, $passwordText);
var_dump(get_class($connectedHandle), $connectedHandle->escapeIdentifier('odd "name"'));
var_dump($connectedHandle->getPid() > 0);
$connectedHandle->exec('create temporary table copy_table (a int, b text)');
var_dump($connectedHandle->copyFromArray('copy_table', ["1\tone", "2\t\\N", "3\tthree\n"]));
var_dump($connectedHandle->copyToArray('copy_table'));
var_dump($connectedHandle->copyToArray('copy_table', ';', 'NULL', 'b'));
$noticeItems = [];
$connectedHandle->setNoticeCallback(function (string $noticeText) use (&$noticeItems) {
    $noticeItems[] = trim($noticeText);
});
$connectedHandle->exec("do \$\$ begin raise notice 'hello %', 42; end \$\$");
var_dump($noticeItems);
$connectedHandle->exec('listen nphp_channel');
$connectedHandle->exec("notify nphp_channel, 'payload'");
$notifyItem = $connectedHandle->getNotify(PDO::FETCH_ASSOC);
var_dump($notifyItem['message'], $notifyItem['payload'], $connectedHandle->getNotify());
$connectedHandle->beginTransaction();
$objectId = $connectedHandle->lobCreate();
$lobStream = $connectedHandle->lobOpen($objectId, 'w');
var_dump(fwrite($lobStream, 'large object'));
fclose($lobStream);
$lobStream = $connectedHandle->lobOpen($objectId);
var_dump(stream_get_contents($lobStream));
fclose($lobStream);
var_dump($connectedHandle->lobUnlink($objectId));
$connectedHandle->commit();
try {
    $connectedHandle->getNotify(PDO::FETCH_CLASS);
} catch (ValueError $modeError) {
    var_dump($modeError->getMessage());
}
