<?php
// mysqli's prepared statements against the MySQL server named by
// NPHP_TEST_MYSQL_DSN (see mysqli_link.php): bind_param() with every type
// letter, bind-in-execute, bind_result() with unbuffered and stored
// results, get_result(), send_long_data(), reset, the statement's
// properties and errors, and mysqli_execute_query().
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
mysqli_report(MYSQLI_REPORT_OFF);
$mysqlLink = @mysqli_connect(
    $dsnPartMap['host'] ?? '127.0.0.1',
    (string) getenv('NPHP_TEST_MYSQL_USER'),
    (string) getenv('NPHP_TEST_MYSQL_PASSWORD'),
    $dsnPartMap['dbname'] ?? 'test',
    (int) ($dsnPartMap['port'] ?? 3306)
);
if (!$mysqlLink) {
    echo "no server\n";
    return;
}
$mysqlLink->query('DROP TABLE IF EXISTS nphp_mysqli_statement');
$mysqlLink->query('CREATE TABLE nphp_mysqli_statement (id INT AUTO_INCREMENT PRIMARY KEY, label VARCHAR(40), amount DOUBLE, big BIGINT, payload BLOB, created DATETIME, price DECIMAL(10,3))');

$insertStatement = mysqli_prepare($mysqlLink, 'INSERT INTO nphp_mysqli_statement (label, amount, big, payload, created, price) VALUES (?, ?, ?, ?, ?, ?)');
var_dump(get_class($insertStatement), $insertStatement->param_count, $insertStatement->field_count, $insertStatement->id > 0);
$labelValue = 'alpha';
$amountValue = 1.25;
$bigValue = 9007199254740993;
$payloadValue = null;
$createdValue = '2026-02-03 04:05:06';
$priceValue = '12.345';
var_dump(mysqli_stmt_bind_param($insertStatement, 'sdibss', $labelValue, $amountValue, $bigValue, $payloadValue, $createdValue, $priceValue));
var_dump(mysqli_stmt_send_long_data($insertStatement, 3, 'long '), $insertStatement->send_long_data(3, 'data'));
var_dump(mysqli_stmt_execute($insertStatement), $insertStatement->affected_rows, $insertStatement->insert_id, mysqli_stmt_insert_id($insertStatement));
$labelValue = null;
$amountValue = '2.5';
$bigValue = '18446744073709551615';
$priceValue = 7;
var_dump($insertStatement->execute(), mysqli_stmt_affected_rows($insertStatement), mysqli_stmt_errno($insertStatement), mysqli_stmt_sqlstate($insertStatement));
var_dump($insertStatement->errno, $insertStatement->error, $insertStatement->sqlstate, $insertStatement->error_list);
var_dump($insertStatement->execute(['gamma', '-3', '42', 'bytes', '2000-01-01 00:00:00', '0.5']));
try {
    $insertStatement->execute(['too', 'few']);
} catch (ValueError $countError) {
    echo $countError->getMessage(), "\n";
}
try {
    $insertStatement->execute(['a' => 1, 'b' => 2, 'c' => 3, 'd' => 4, 'e' => 5, 'f' => 6]);
} catch (ValueError $listError) {
    echo $listError->getMessage(), "\n";
}
try {
    mysqli_stmt_bind_param($insertStatement, 'sd', $labelValue, $amountValue);
} catch (ArgumentCountError $bindError) {
    echo $bindError->getMessage(), "\n";
}
try {
    mysqli_stmt_bind_param($insertStatement, 'sdibsx', $labelValue, $amountValue, $bigValue, $payloadValue, $createdValue, $priceValue);
} catch (ValueError $typeError) {
    echo $typeError->getMessage(), "\n";
}
var_dump(mysqli_stmt_send_long_data($insertStatement, 9, 'x'), $insertStatement->errno, $insertStatement->error);
var_dump(mysqli_stmt_close($insertStatement));

// bind_result() with an unbuffered result, then a stored one.
$selectStatement = $mysqlLink->prepare('SELECT id, label, amount, big, payload, created, price FROM nphp_mysqli_statement WHERE id >= ? ORDER BY id');
$firstId = 1;
$selectStatement->bind_param('i', $firstId);
var_dump($selectStatement->execute(), $selectStatement->field_count, $selectStatement->num_rows);
var_dump($selectStatement->bind_result($rowId, $rowLabel, $rowAmount, $rowBig, $rowPayload, $rowCreated, $rowPrice));
while (($fetchState = $selectStatement->fetch()) === true) {
    var_dump([$rowId, $rowLabel, $rowAmount, $rowBig, $rowPayload, $rowCreated, $rowPrice]);
}
var_dump($fetchState, $selectStatement->num_rows, $selectStatement->fetch());
$firstId = 2;
var_dump($selectStatement->execute(), $selectStatement->store_result(), $selectStatement->num_rows, $selectStatement->affected_rows);
var_dump($selectStatement->fetch(), $rowId, $selectStatement->data_seek(0), $selectStatement->fetch(), $rowId);
$metadataResult = $selectStatement->result_metadata();
var_dump(get_class($metadataResult), $metadataResult->field_count, $metadataResult->fetch_field()->name, $metadataResult->fetch_row());
$selectStatement->free_result();
var_dump($selectStatement->fetch(), $selectStatement->errno, $selectStatement->error);
var_dump($selectStatement->reset(), $selectStatement->attr_get(MYSQLI_STMT_ATTR_UPDATE_MAX_LENGTH), $selectStatement->attr_set(MYSQLI_STMT_ATTR_UPDATE_MAX_LENGTH, 1), $selectStatement->attr_get(MYSQLI_STMT_ATTR_UPDATE_MAX_LENGTH));
try {
    $selectStatement->attr_set(99, 1);
} catch (ValueError $attributeError) {
    echo $attributeError->getMessage(), "\n";
}

// get_result(): a mysqli_result over the statement's rows.
$firstId = 1;
$selectStatement->execute();
$statementResult = $selectStatement->get_result();
var_dump(get_class($statementResult), $statementResult->num_rows, $statementResult->fetch_all(MYSQLI_ASSOC));
var_dump($selectStatement->get_result(), $selectStatement->errno, $selectStatement->error);
var_dump($selectStatement);
var_dump(mysqli_stmt_close($selectStatement));
try {
    $selectStatement->execute();
} catch (Error $closedError) {
    echo $closedError->getMessage(), "\n";
}

// A statement made with stmt_init() and prepared later, and errors.
$laterStatement = mysqli_stmt_init($mysqlLink);
var_dump($laterStatement->errno, $laterStatement->error);
try {
    $laterStatement->execute();
} catch (Error $stateError) {
    echo $stateError->getMessage(), "\n";
}
var_dump(mysqli_stmt_prepare($laterStatement, 'SELECT nothing FROM nowhere_table'), $laterStatement->errno, $laterStatement->sqlstate);
var_dump(mysqli_stmt_prepare($laterStatement, 'SELECT COUNT(*) FROM nphp_mysqli_statement WHERE label = ?'));
var_dump($laterStatement->execute(), $laterStatement->errno, $laterStatement->error);
var_dump(mysqli_prepare($mysqlLink, 'SELEC 1'), mysqli_errno($mysqlLink), mysqli_error($mysqlLink));
$constructedStatement = new mysqli_stmt($mysqlLink, 'SELECT ? + 1 AS answer');
$constructedStatement->execute([41]);
var_dump($constructedStatement->get_result()->fetch_assoc());

// mysqli_execute_query().
var_dump(mysqli_execute_query($mysqlLink, 'SELECT label, big FROM nphp_mysqli_statement WHERE id = ?', [3])->fetch_row());
var_dump($mysqlLink->execute_query('UPDATE nphp_mysqli_statement SET label = ? WHERE id > ?', ['updated', 1]), $mysqlLink->affected_rows);
var_dump(mysqli_execute_query($mysqlLink, 'SELECT nope FROM nphp_mysqli_statement'), mysqli_errno($mysqlLink), mysqli_error($mysqlLink));
mysqli_report(MYSQLI_REPORT_ERROR | MYSQLI_REPORT_STRICT);
try {
    $mysqlLink->prepare('SELECT nope FROM nphp_mysqli_statement');
} catch (mysqli_sql_exception $prepareError) {
    var_dump($prepareError->getMessage(), $prepareError->getCode());
}
mysqli_report(MYSQLI_REPORT_OFF);
$mysqlLink->query('DROP TABLE nphp_mysqli_statement');
var_dump($mysqlLink->close());
