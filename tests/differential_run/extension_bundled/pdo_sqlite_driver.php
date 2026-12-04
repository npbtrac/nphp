<?php
// pdo_sqlite: prepared statements, the fetch modes, errors in each error
// mode, transactions, Pdo\Sqlite's user functions, aggregates and
// collations, and PDORow.
$sqliteHandle = new PDO('sqlite::memory:');
var_dump(get_class($sqliteHandle), $sqliteHandle->getAttribute(PDO::ATTR_DRIVER_NAME));
var_dump(in_array('sqlite', PDO::getAvailableDrivers()), in_array('sqlite', pdo_drivers()));
$sqliteHandle->exec('create table item_table (id integer primary key, name text, score real, data blob)');
$insertStatement = $sqliteHandle->prepare('insert into item_table (name, score, data) values (?, ?, ?)');
var_dump($insertStatement->execute(['a', 1.5, null]), $sqliteHandle->lastInsertId());
$insertStatement->execute(['b', 2, 'x']);
$namedStatement = $sqliteHandle->prepare('insert into item_table (name, score) values (:name, :score)');
$boundName = 'c';
$boundScore = '3';
$namedStatement->bindParam(':name', $boundName);
$namedStatement->bindValue(':score', $boundScore, PDO::PARAM_INT);
var_dump($namedStatement->execute(), $namedStatement->rowCount());
foreach ($sqliteHandle->query('select * from item_table') as $rowKey => $rowValue) {
    var_dump($rowKey, $rowValue);
}
var_dump($sqliteHandle->query('select name from item_table')->fetchAll(PDO::FETCH_COLUMN));
var_dump($sqliteHandle->query('select id, name from item_table')->fetchAll(PDO::FETCH_KEY_PAIR));
var_dump($sqliteHandle->query('select * from item_table')->fetchAll(PDO::FETCH_ASSOC));
var_dump($sqliteHandle->query('select name, id from item_table')->fetchAll(PDO::FETCH_GROUP | PDO::FETCH_ASSOC));
var_dump($sqliteHandle->query('select name, id from item_table')->fetchAll(PDO::FETCH_UNIQUE | PDO::FETCH_NUM));
var_dump($sqliteHandle->query('select id as a, name as a from item_table')->fetch(PDO::FETCH_NAMED));
var_dump($sqliteHandle->query('select * from item_table')->fetchObject());

class ItemRow
{
    public $id;
    public $name;

    public function __construct($constructorValue = 0)
    {
        echo "constructor $constructorValue, id {$this->id}\n";
    }
}

var_dump($sqliteHandle->query('select id, name from item_table')->fetchAll(PDO::FETCH_CLASS, 'ItemRow', [5]));
var_dump($sqliteHandle->query('select id, name from item_table')->fetchAll(PDO::FETCH_CLASS | PDO::FETCH_PROPS_LATE, 'ItemRow'));
var_dump($sqliteHandle->query('select id, name from item_table')->fetchAll(PDO::FETCH_FUNC, fn ($itemId, $itemName) => "$itemId:$itemName"));
$intoObject = new ItemRow(1);
$intoStatement = $sqliteHandle->query('select id, name from item_table', PDO::FETCH_INTO, $intoObject);
var_dump($intoStatement->fetch() === $intoObject, $intoObject);
$columnStatement = $sqliteHandle->query('select id, name from item_table');
$columnStatement->bindColumn(1, $boundId);
$columnStatement->bindColumn('name', $boundColumnName);
while ($columnStatement->fetch(PDO::FETCH_BOUND)) {
    var_dump($boundId, $boundColumnName);
}
var_dump($sqliteHandle->query('select count(*) from item_table')->fetchColumn());
try {
    $sqliteHandle->query('select 1')->fetchColumn(3);
} catch (ValueError $caughtError) {
    echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
}

// Errors, in each error mode.
try {
    $sqliteHandle->query('select * from missing_table');
} catch (PDOException $caughtError) {
    var_dump($caughtError->getMessage(), $caughtError->getCode(), $caughtError->errorInfo);
}
$sqliteHandle->setAttribute(PDO::ATTR_ERRMODE, PDO::ERRMODE_SILENT);
var_dump($sqliteHandle->query('select * from missing_table'), $sqliteHandle->errorCode(), $sqliteHandle->errorInfo());
$sqliteHandle->setAttribute(PDO::ATTR_ERRMODE, PDO::ERRMODE_WARNING);
var_dump($sqliteHandle->exec('insert into missing_table values (1)'));
$failingStatement = $sqliteHandle->prepare('select * from item_table where id = ?');
var_dump($failingStatement->execute([1, 2]), $failingStatement->errorCode());
var_dump($sqliteHandle->quote("it's"), $sqliteHandle->quote("nul\0byte"), $sqliteHandle->inTransaction());
$sqliteHandle->beginTransaction();
var_dump($sqliteHandle->inTransaction());
$sqliteHandle->rollBack();
var_dump($sqliteHandle->inTransaction());
$metaStatement = $sqliteHandle->query('select * from item_table where id = 1');
var_dump($metaStatement->getColumnMeta(0), $metaStatement->getColumnMeta(2), $metaStatement->columnCount());
$metaStatement->debugDumpParams();
$namedStatement->debugDumpParams();
$sqliteHandle->setAttribute(PDO::ATTR_ERRMODE, PDO::ERRMODE_EXCEPTION);
try {
    $sqliteHandle->exec('insert into item_table (id) values (1)');
} catch (PDOException $caughtError) {
    var_dump($caughtError->getMessage(), $caughtError->errorInfo);
}
try {
    new PDO('sqlite:/nonexistent-folder/database.db');
} catch (PDOException $caughtError) {
    var_dump($caughtError->getMessage(), $caughtError->getCode());
}
try {
    $sqliteHandle->query('select 1')->fetchAll(PDO::FETCH_LAZY);
} catch (ValueError $caughtError) {
    echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
}

// Pdo\Sqlite.
var_dump(PDO::connect('sqlite::memory:') instanceof Pdo\Sqlite);
$specificHandle = new Pdo\Sqlite('sqlite::memory:');
$specificHandle->createFunction('double_value', fn ($inputValue) => $inputValue * 2);
$specificHandle->createAggregate(
    'sum_text',
    fn ($contextValue, $rowNumber, $inputValue) => $contextValue + $inputValue,
    fn ($contextValue, $rowNumber) => "$contextValue/$rowNumber",
);
$specificHandle->createCollation('reverse_order', fn ($leftText, $rightText) => strcmp($rightText, $leftText));
$specificHandle->exec('create table value_table (x)');
$specificHandle->exec('insert into value_table values (1), (2), (3)');
var_dump($specificHandle->query('select double_value(x), x from value_table order by x collate reverse_order')->fetchAll(PDO::FETCH_NUM));
var_dump($specificHandle->query('select sum_text(x) from value_table')->fetchColumn());
$specificHandle->createFunction('throw_error', function () {
    throw new RuntimeException('from a user function');
});
try {
    $specificHandle->query('select throw_error()');
} catch (RuntimeException $caughtError) {
    echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
}
$lazyRow = $specificHandle->query('select x from value_table')->fetch(PDO::FETCH_LAZY);
var_dump($lazyRow->x, $lazyRow[0], isset($lazyRow->x), isset($lazyRow->y));
print_r($lazyRow);
// 9 is SQLite's SQLITE_DELETE action.
$specificHandle->setAuthorizer(fn ($actionCode, ...$argumentItems) => $actionCode === 9 ? Pdo\Sqlite::DENY : Pdo\Sqlite::OK);
try {
    $specificHandle->exec('delete from value_table');
} catch (PDOException $caughtError) {
    var_dump($caughtError->getMessage());
}
$specificHandle->setAuthorizer(fn () => 'not an int');
try {
    $specificHandle->query('select 1');
} catch (TypeError $caughtError) {
    echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
}
$specificHandle->setAuthorizer(null);
var_dump($specificHandle->query('select count(*) from value_table')->fetchColumn());

