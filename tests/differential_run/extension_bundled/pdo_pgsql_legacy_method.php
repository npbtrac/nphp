<?php
// The methods pdo_pgsql adds to a PDO object connected with it (php-src's
// pdo_hash_methods()), deprecated in PHP 8.5, against the server of
// NPHP_TEST_PGSQL_DSN, NPHP_TEST_PGSQL_USER and NPHP_TEST_PGSQL_PASSWORD
// (see pdo_pgsql_driver.php). pgsqlCopyFromArray() takes any Traversable.
$serverDsn = getenv('NPHP_TEST_PGSQL_DSN');
if ($serverDsn === false || $serverDsn === '') {
    echo "no server\n";
    return;
}
try {
    $pgsqlHandle = new PDO(
        $serverDsn,
        (string) getenv('NPHP_TEST_PGSQL_USER'),
        (string) getenv('NPHP_TEST_PGSQL_PASSWORD'),
    );
} catch (PDOException $serverError) {
    echo "no server\n";
    return;
}
$pgsqlHandle->setAttribute(PDO::ATTR_ERRMODE, PDO::ERRMODE_EXCEPTION);
$pgsqlHandle->exec('CREATE TEMPORARY TABLE nphp_legacy_copy (row_id int, row_text text)');

var_dump(is_int($pgsqlHandle->pgsqlGetPid()));
var_dump(method_exists($pgsqlHandle, 'pgsqlCopyFromArray'), method_exists($pgsqlHandle, 'sqliteCreateFunction'));

class RowAggregate implements IteratorAggregate
{
    public function getIterator(): Iterator
    {
        return new ArrayIterator(["5\tfive", "6\tsix"]);
    }
}
function generate_row_items(): Generator
{
    yield "3\tthree";
    yield "4\t\\N";
}
var_dump($pgsqlHandle->pgsqlCopyFromArray('nphp_legacy_copy', ["1\tone", "2\ttwo\n"]));
var_dump($pgsqlHandle->pgsqlCopyFromArray('nphp_legacy_copy', generate_row_items()));
var_dump($pgsqlHandle->pgsqlCopyFromArray('nphp_legacy_copy', new RowAggregate()));
var_dump($pgsqlHandle->pgsqlCopyFromArray('nphp_legacy_copy', new ArrayIterator(['7;seven']), ';'));
var_dump($pgsqlHandle->pgsqlCopyToArray('nphp_legacy_copy'));
var_dump($pgsqlHandle->pgsqlCopyToArray('nphp_legacy_copy', ',', 'NULL', 'row_text'));

$copyPath = tempnam(sys_get_temp_dir(), 'nphp-copy');
var_dump($pgsqlHandle->pgsqlCopyToFile('nphp_legacy_copy', $copyPath));
var_dump(count(file($copyPath)));
var_dump($pgsqlHandle->pgsqlCopyFromFile('nphp_legacy_copy', $copyPath));
var_dump($pgsqlHandle->query('SELECT count(*) FROM nphp_legacy_copy')->fetchColumn());
unlink($copyPath);

$pgsqlHandle->beginTransaction();
$objectId = $pgsqlHandle->pgsqlLOBCreate();
var_dump(is_string($objectId));
$lobStream = $pgsqlHandle->pgsqlLOBOpen($objectId, 'w');
var_dump(fwrite($lobStream, 'large object'));
fclose($lobStream);
$lobStream = $pgsqlHandle->pgsqlLOBOpen($objectId);
var_dump(stream_get_contents($lobStream));
fclose($lobStream);
var_dump($pgsqlHandle->pgsqlLOBUnlink($objectId));
$pgsqlHandle->commit();

$pgsqlHandle->exec('LISTEN nphp_legacy_channel');
$pgsqlHandle->exec("NOTIFY nphp_legacy_channel, 'payload'");
$notifyRow = $pgsqlHandle->pgsqlGetNotify(PDO::FETCH_ASSOC, 100);
var_dump($notifyRow['message'], $notifyRow['payload']);
var_dump($pgsqlHandle->pgsqlGetNotify());

foreach ([
    fn () => $pgsqlHandle->pgsqlCopyFromArray('nphp_legacy_copy', 'not rows'),
    fn () => $pgsqlHandle->pgsqlCopyFromArray('nphp_no_such_table', ['1']),
    fn () => $pgsqlHandle->sqliteCreateFunction('f', 'strlen'),
] as $failingCall) {
    try {
        var_dump($failingCall());
    } catch (Throwable $callError) {
        echo get_class($callError), ': ', $callError->getMessage(), "\n";
    }
}
