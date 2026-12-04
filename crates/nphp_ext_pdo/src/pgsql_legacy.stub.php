<?php

// The methods pdo_pgsql adds to a PDO object connected with it (php-src's
// ext/pdo_pgsql/pgsql_driver.stub.php, `PDO_PGSql_Ext`), with the
// deprecation PHP 8.5 gives them. The engine finds them through the
// object (php-src's pdo_hash_methods()): `PDO` here isn't declared.

class PDO
{
    /** @tentative-return-type */ #[\Deprecated(since: '8.5', message: 'use Pdo\Pgsql::copyFromArray() instead')] public function pgsqlCopyFromArray(string $tableName, array|\Traversable $rows, string $separator = "\t", string $nullAs = "\\\\N", ?string $fields = null): bool {}
    /** @tentative-return-type */ #[\Deprecated(since: '8.5', message: 'use Pdo\Pgsql::copyFromFile() instead')] public function pgsqlCopyFromFile(string $tableName, string $filename, string $separator = "\t", string $nullAs = "\\\\N", ?string $fields = null): bool {}
    /** @tentative-return-type */ #[\Deprecated(since: '8.5', message: 'use Pdo\Pgsql::copyToArray() instead')] public function pgsqlCopyToArray(string $tableName, string $separator = "\t", string $nullAs = "\\\\N", ?string $fields = null): array|false {}
    /** @tentative-return-type */ #[\Deprecated(since: '8.5', message: 'use Pdo\Pgsql::copyToFile() instead')] public function pgsqlCopyToFile(string $tableName, string $filename, string $separator = "\t", string $nullAs = "\\\\N", ?string $fields = null): bool {}
    /** @tentative-return-type */ #[\Deprecated(since: '8.5', message: 'use Pdo\Pgsql::lobCreate() instead')] public function pgsqlLOBCreate(): string|false {}
    #[\Deprecated(since: '8.5', message: 'use Pdo\Pgsql::lobOpen() instead')] public function pgsqlLOBOpen(string $oid, string $mode = "rb") {}
    /** @tentative-return-type */ #[\Deprecated(since: '8.5', message: 'use Pdo\Pgsql::lobUnlink() instead')] public function pgsqlLOBUnlink(string $oid): bool {}
    /** @tentative-return-type */ #[\Deprecated(since: '8.5', message: 'use Pdo\Pgsql::getNotify() instead')] public function pgsqlGetNotify(int $fetchMode = \PDO::FETCH_DEFAULT, int $timeoutMilliseconds = 0): array|false {}
    /** @tentative-return-type */ #[\Deprecated(since: '8.5', message: 'use Pdo\Pgsql::getPid() instead')] public function pgsqlGetPid(): int {}
}
