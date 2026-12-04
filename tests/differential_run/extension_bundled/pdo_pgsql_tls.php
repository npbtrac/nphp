<?php
// pdo_pgsql over TLS (libpq built with OpenSSL) against the server of
// NPHP_TEST_PGSQL_DSN, NPHP_TEST_PGSQL_USER and NPHP_TEST_PGSQL_PASSWORD
// (see pdo_pgsql_driver.php): each sslmode, and certificate checks. With
// NPHP_TEST_PGSQL_SSL_ROOT_CERT naming the CA file of a server that has
// TLS on, verify-ca and verify-full connect too. Whatever the server
// supports, PHP and nphp must answer the same.
$serverDsn = getenv('NPHP_TEST_PGSQL_DSN');
if ($serverDsn === false || $serverDsn === '') {
    echo "no server\n";
    return;
}
$userName = (string) getenv('NPHP_TEST_PGSQL_USER');
$passwordText = (string) getenv('NPHP_TEST_PGSQL_PASSWORD');
try {
    new PDO($serverDsn, $userName, $passwordText);
} catch (PDOException $serverError) {
    echo "no server\n";
    return;
}

$rootCertPath = (string) getenv('NPHP_TEST_PGSQL_SSL_ROOT_CERT');
$missingCertPath = __DIR__ . '/no-such-root.crt';
$sslModeItems = [
    'sslmode=disable',
    'sslmode=allow',
    'sslmode=prefer',
    'sslmode=require',
    "sslmode=verify-ca;sslrootcert=$missingCertPath",
    "sslmode=verify-full;sslrootcert=$missingCertPath",
    'sslmode=verify-full;sslrootcert=' . __FILE__,
    'sslmode=nonsense',
];
if ($rootCertPath !== '') {
    $sslModeItems[] = "sslmode=verify-ca;sslrootcert=$rootCertPath";
    $sslModeItems[] = "sslmode=verify-full;sslrootcert=$rootCertPath";
}
foreach ($sslModeItems as $sslSetting) {
    echo str_replace([$missingCertPath, __FILE__, $rootCertPath], ['<missing>', '<not a cert>', '<root cert>'], $sslSetting), ': ';
    try {
        $tlsHandle = new PDO("$serverDsn;$sslSetting", $userName, $passwordText);
        $sslRow = $tlsHandle->query('select ssl, version from pg_stat_ssl where pid = pg_backend_pid()')
            ->fetch(PDO::FETCH_ASSOC);
        var_dump($sslRow['ssl'], $sslRow['ssl'] ? str_starts_with($sslRow['version'], 'TLSv1.') : $sslRow['version']);
        var_dump($tlsHandle->query('select 6 * 7')->fetchColumn());
    } catch (PDOException $tlsError) {
        echo str_replace([$missingCertPath, __FILE__, $rootCertPath], ['<missing>', '<not a cert>', '<root cert>'], $tlsError->getMessage()), "\n";
    }
}
