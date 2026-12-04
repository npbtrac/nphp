<?php
// mysqli against the MySQL server named by NPHP_TEST_MYSQL_DSN (with
// NPHP_TEST_MYSQL_USER and NPHP_TEST_MYSQL_PASSWORD), for example
// "mysql:host=127.0.0.1;port=3306;dbname=test": connecting the ways
// WordPress and others do, queries with buffered and unbuffered results,
// every fetch function, field metadata, escaping, charsets, several result
// sets, transactions, warnings, the report modes and the computed
// properties. Without a server it only checks what needs none.
var_dump(extension_loaded('mysqli'), MYSQLI_REPORT_OFF, MYSQLI_ASSOC, MYSQLI_TYPE_VAR_STRING);
var_dump(mysqli_get_client_info(), mysqli_get_client_version(), mysqli_thread_safe());
$mysqliDriver = new mysqli_driver();
var_dump($mysqliDriver);
var_dump($mysqliDriver->report_mode);
$mysqliDriver->report_mode = MYSQLI_REPORT_OFF;
var_dump(mysqli_report(MYSQLI_REPORT_OFF), $mysqliDriver->report_mode);
try {
    $mysqliDriver->client_version = 1;
} catch (Error $writeError) {
    echo get_class($writeError), ': ', $writeError->getMessage(), "\n";
}
$unconnectedLink = mysqli_init();
var_dump($unconnectedLink);
try {
    $unconnectedLink->query('SELECT 1');
} catch (Error $stateError) {
    echo $stateError->getMessage(), "\n";
}
var_dump(@mysqli_real_connect($unconnectedLink, '127.0.0.1', 'nobody', 'nothing', 'none', 1));
var_dump(mysqli_connect_errno(), mysqli_connect_error() !== null, $unconnectedLink->errno !== 0);
var_dump(@mysqli_connect('127.0.0.1', 'nobody', 'nothing', 'none', 1));
mysqli_report(MYSQLI_REPORT_ERROR | MYSQLI_REPORT_STRICT);
try {
    new mysqli('127.0.0.1', 'nobody', 'nothing', 'none', 1);
} catch (mysqli_sql_exception $connectError) {
    var_dump(get_class($connectError), $connectError->getCode(), $connectError->getSqlState());
}
mysqli_report(MYSQLI_REPORT_OFF);

$serverDsn = getenv('NPHP_TEST_MYSQL_DSN');
if ($serverDsn === false || $serverDsn === '') {
    echo "no server\n";
    return;
}
$dsnPartMap = [];
foreach (explode(';', substr($serverDsn, strlen('mysql:'))) as $dsnPart) {
    [$partName, $partValue] = explode('=', $dsnPart, 2) + [1 => ''];
    $dsnPartMap[$partName] = $partValue;
}
$hostName = $dsnPartMap['host'] ?? '127.0.0.1';
$portNumber = (int) ($dsnPartMap['port'] ?? 3306);
$databaseName = $dsnPartMap['dbname'] ?? 'test';
$userName = (string) getenv('NPHP_TEST_MYSQL_USER');
$passwordText = (string) getenv('NPHP_TEST_MYSQL_PASSWORD');

// WordPress's way: mysqli_init(), then mysqli_real_connect() with flags.
$mysqlLink = mysqli_init();
if (!@mysqli_real_connect($mysqlLink, $hostName, $userName, $passwordText, null, $portNumber, null, 0)) {
    echo "no server\n";
    return;
}
var_dump(mysqli_select_db($mysqlLink, $databaseName), mysqli_set_charset($mysqlLink, 'utf8mb4'));
var_dump(mysqli_character_set_name($mysqlLink), $mysqlLink->get_charset()->collation);
var_dump(mysqli_get_server_version($mysqlLink) > 50000, is_string(mysqli_get_server_info($mysqlLink)));
var_dump(str_contains(mysqli_get_host_info($mysqlLink), 'TCP/IP'), $mysqlLink->protocol_version);
var_dump(mysqli_select_db($mysqlLink, 'no_such_database_here'), mysqli_errno($mysqlLink), mysqli_sqlstate($mysqlLink));
mysqli_select_db($mysqlLink, $databaseName);

var_dump(mysqli_query($mysqlLink, 'DROP TABLE IF EXISTS nphp_mysqli_link'));
var_dump(mysqli_query($mysqlLink, 'CREATE TABLE nphp_mysqli_link (id INT AUTO_INCREMENT PRIMARY KEY, label VARCHAR(40) NOT NULL, amount DECIMAL(8,2), ratio DOUBLE, created DATE, note TEXT, flag TINYINT UNSIGNED) ENGINE=InnoDB'));
var_dump(mysqli_query($mysqlLink, "INSERT INTO nphp_mysqli_link (label, amount, ratio, created, note, flag) VALUES ('first', 12.5, 0.25, '2026-01-02', NULL, 1), ('sec''ond', NULL, -1.5, NULL, 'x', 255), ('third', 0, 1e20, '1999-12-31', '', 0)"));
var_dump(mysqli_affected_rows($mysqlLink), mysqli_insert_id($mysqlLink), mysqli_info($mysqlLink), $mysqlLink->warning_count);
var_dump($mysqlLink->affected_rows, $mysqlLink->insert_id, $mysqlLink->info, $mysqlLink->field_count);

$queryResult = mysqli_query($mysqlLink, 'SELECT * FROM nphp_mysqli_link ORDER BY id');
var_dump(get_class($queryResult), mysqli_num_rows($queryResult), mysqli_num_fields($queryResult), $queryResult->type);
var_dump($queryResult->lengths, mysqli_fetch_lengths($queryResult));
var_dump(mysqli_fetch_assoc($queryResult), $queryResult->lengths, $queryResult->current_field);
var_dump(mysqli_fetch_row($queryResult));
var_dump(mysqli_fetch_array($queryResult));
var_dump(mysqli_fetch_array($queryResult), mysqli_fetch_lengths($queryResult));
var_dump(mysqli_data_seek($queryResult, 1), mysqli_fetch_object($queryResult));
var_dump(mysqli_data_seek($queryResult, 7), mysqli_field_tell($queryResult));
var_dump(mysqli_fetch_field($queryResult));
var_dump(mysqli_field_seek($queryResult, 5), mysqli_fetch_field($queryResult)->name, mysqli_field_tell($queryResult));
var_dump(mysqli_fetch_field_direct($queryResult, 2));
var_dump(array_column(array_map('get_object_vars', mysqli_fetch_fields($queryResult)), 'type', 'name'));
try {
    mysqli_fetch_field_direct($queryResult, 99);
} catch (ValueError $indexError) {
    echo $indexError->getMessage(), "\n";
}
try {
    $queryResult->fetch_array(7);
} catch (ValueError $modeError) {
    echo $modeError->getMessage(), "\n";
}
mysqli_data_seek($queryResult, 0);
var_dump($queryResult->fetch_all(MYSQLI_BOTH));
mysqli_data_seek($queryResult, 0);
var_dump($queryResult->fetch_column(1), $queryResult->fetch_column(), $queryResult->fetch_column());
foreach ($queryResult as $rowKey => $rowValue) {
    echo $rowKey, ' => ', json_encode($rowValue), "\n";
}
var_dump($queryResult);
mysqli_free_result($queryResult);
try {
    mysqli_num_rows($queryResult);
} catch (Error $closedError) {
    echo $closedError->getMessage(), "\n";
}

// Objects of a class, with constructor arguments.
class LinkRow
{
    public $id;
    public $label = 'default';

    public function __construct(public string $source = 'none')
    {
    }
}
$objectResult = $mysqlLink->query('SELECT id, label FROM nphp_mysqli_link ORDER BY id LIMIT 2');
var_dump($objectResult->fetch_object('LinkRow', ['query']), $objectResult->fetch_object('stdClass'));
var_dump($objectResult->fetch_object('LinkRow'));

// An unbuffered result: rows come off the line as they are read.
$lineResult = mysqli_query($mysqlLink, 'SELECT id, label FROM nphp_mysqli_link ORDER BY id', MYSQLI_USE_RESULT);
var_dump($lineResult->type, mysqli_fetch_row($lineResult));
try {
    mysqli_num_rows($lineResult);
} catch (Error $modeError) {
    echo $modeError->getMessage(), "\n";
}
try {
    mysqli_data_seek($lineResult, 0);
} catch (Error $seekError) {
    echo $seekError->getMessage(), "\n";
}
var_dump(mysqli_query($mysqlLink, 'SELECT 1'), mysqli_errno($mysqlLink), mysqli_error($mysqlLink));
while ($lineRow = mysqli_fetch_assoc($lineResult)) {
    var_dump($lineRow);
}
var_dump(mysqli_num_rows($lineResult), $lineResult->lengths);
mysqli_free_result($lineResult);

// Errors and the report modes.
var_dump(mysqli_query($mysqlLink, 'SELECT nothing FROM nowhere_table'), mysqli_errno($mysqlLink), mysqli_error($mysqlLink), mysqli_sqlstate($mysqlLink));
var_dump(mysqli_error_list($mysqlLink), $mysqlLink->error_list);
mysqli_report(MYSQLI_REPORT_ERROR);
var_dump(mysqli_query($mysqlLink, 'SELEC 1'));
mysqli_report(MYSQLI_REPORT_ERROR | MYSQLI_REPORT_STRICT);
try {
    $mysqlLink->query('SELEC 2');
} catch (mysqli_sql_exception $queryError) {
    var_dump($queryError->getMessage(), $queryError->getCode(), $queryError->getSqlState());
}
mysqli_report(MYSQLI_REPORT_OFF);
try {
    mysqli_query($mysqlLink, '');
} catch (ValueError $emptyError) {
    echo $emptyError->getMessage(), "\n";
}

// Escaping, warnings, several result sets.
var_dump(mysqli_real_escape_string($mysqlLink, "it's \"quoted\"\\\n\r\x00\x1a end"), $mysqlLink->escape_string("é'"));
var_dump(mysqli_query($mysqlLink, "SELECT CAST('12abc' AS SIGNED) AS casted")->fetch_row(), mysqli_warning_count($mysqlLink));
$linkWarning = mysqli_get_warnings($mysqlLink);
var_dump(get_class($linkWarning), $linkWarning->errno, $linkWarning->sqlstate, $linkWarning->message, $linkWarning->next());
var_dump(mysqli_multi_query($mysqlLink, "SELECT 1 AS one; UPDATE nphp_mysqli_link SET flag = 2 WHERE id = 1; SELECT 'two' AS two, 3 AS three"));
do {
    $setResult = mysqli_store_result($mysqlLink);
    if ($setResult) {
        var_dump(mysqli_fetch_all($setResult, MYSQLI_ASSOC));
        mysqli_free_result($setResult);
    } else {
        var_dump(mysqli_errno($mysqlLink), mysqli_affected_rows($mysqlLink));
    }
} while (mysqli_more_results($mysqlLink) && mysqli_next_result($mysqlLink));
var_dump(mysqli_more_results($mysqlLink), mysqli_next_result($mysqlLink));
var_dump(mysqli_real_query($mysqlLink, 'SELECT label FROM nphp_mysqli_link WHERE id = 3'));
$storedResult = mysqli_store_result($mysqlLink);
var_dump(mysqli_fetch_row($storedResult), mysqli_store_result($mysqlLink), mysqli_errno($mysqlLink));

// Transactions and savepoints.
var_dump(mysqli_autocommit($mysqlLink, false), mysqli_begin_transaction($mysqlLink));
var_dump(mysqli_query($mysqlLink, "UPDATE nphp_mysqli_link SET label = 'changed' WHERE id = 1"), mysqli_savepoint($mysqlLink, 'nphp_point'));
var_dump(mysqli_query($mysqlLink, 'DELETE FROM nphp_mysqli_link'), mysqli_release_savepoint($mysqlLink, 'nphp_point'));
var_dump(mysqli_rollback($mysqlLink), mysqli_autocommit($mysqlLink, true));
var_dump(mysqli_query($mysqlLink, 'SELECT label FROM nphp_mysqli_link ORDER BY id')->fetch_all());
var_dump(mysqli_commit($mysqlLink), @mysqli_begin_transaction($mysqlLink, 0, 'bad name!'), mysqli_commit($mysqlLink));

// A connection made with new mysqli(), and its properties.
$objectLink = new mysqli($hostName, $userName, $passwordText, $databaseName, $portNumber);
var_dump($objectLink->connect_errno, $objectLink->connect_error, $objectLink->errno, $objectLink->error, $objectLink->sqlstate);
var_dump(isset($objectLink->affected_rows), empty($objectLink->info), $objectLink->thread_id > 0);
var_dump($objectLink->stat() !== false, $objectLink->query('DO 1'), $objectLink->field_count);
var_dump(mysqli_close($objectLink));
try {
    $objectLink->thread_id;
} catch (Error $closedError) {
    echo $closedError->getMessage(), "\n";
}
var_dump(mysqli_query($mysqlLink, 'DROP TABLE nphp_mysqli_link'));

// An asynchronous query: sent, polled, then reaped.
var_dump(mysqli_query($mysqlLink, 'SELECT 7 AS seven', MYSQLI_ASYNC));
$readLinks = $errorLinks = $rejectLinks = [$mysqlLink];
var_dump(mysqli_poll($readLinks, $errorLinks, $rejectLinks, 5), count($readLinks), count($rejectLinks));
var_dump(mysqli_reap_async_query($mysqlLink)->fetch_assoc());
$readLinks = $errorLinks = $rejectLinks = [$mysqlLink];
var_dump(@mysqli_poll($readLinks, $errorLinks, $rejectLinks, 0), count($rejectLinks));

// COM_CHANGE_USER resets the session; a wrong password ends it.
mysqli_query($mysqlLink, 'SET @nphp_marker = 5');
var_dump(mysqli_change_user($mysqlLink, $userName, $passwordText, $databaseName));
var_dump(mysqli_query($mysqlLink, 'SELECT @nphp_marker, DATABASE() = ' . "'" . $mysqlLink->real_escape_string($databaseName) . "'")->fetch_row());
var_dump(@mysqli_change_user($mysqlLink, $userName, $passwordText . '-wrong', null), mysqli_errno($mysqlLink));
var_dump(@mysqli_query($mysqlLink, 'SELECT 1'), mysqli_errno($mysqlLink), mysqli_close($mysqlLink));
