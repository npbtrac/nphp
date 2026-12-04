<?php

// The methods pdo_sqlite adds to a PDO object connected with it (php-src's
// ext/pdo_sqlite/sqlite_driver.stub.php, `PDO_SQLite_Ext`), with the
// deprecation PHP 8.5 gives them. The engine finds them through the
// object (php-src's pdo_hash_methods()): `PDO` here isn't declared.

class PDO
{
    /** @tentative-return-type */ #[\Deprecated(since: '8.5', message: 'use Pdo\Sqlite::createFunction() instead')] public function sqliteCreateFunction(string $name, callable $callback, int $numArgs = -1, int $flags = 0): bool {}
    /** @tentative-return-type */ #[\Deprecated(since: '8.5', message: 'use Pdo\Sqlite::createAggregate() instead')] public function sqliteCreateAggregate(string $name, callable $step, callable $finalize, int $numArgs = -1): bool {}
    /** @tentative-return-type */ #[\Deprecated(since: '8.5', message: 'use Pdo\Sqlite::createCollation() instead')] public function sqliteCreateCollation(string $name, callable $callback): bool {}
}
