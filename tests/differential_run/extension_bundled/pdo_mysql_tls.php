<?php
// pdo_mysql over TLS (mysqlnd's SSL request, then ext/openssl's stream
// transport) against the server of NPHP_TEST_MYSQL_DSN, NPHP_TEST_MYSQL_USER
// and NPHP_TEST_MYSQL_PASSWORD (see pdo_mysql_driver.php): the TLS options,
// peer verification on and off, and the errors. With
// NPHP_TEST_MYSQL_SSL_CA naming the server's CA file, the cases that load it
// run too. Whatever the server supports, PHP and nphp must answer the same.
$serverDsn = getenv('NPHP_TEST_MYSQL_DSN');
if ($serverDsn === false || $serverDsn === '') {
    echo "no server\n";
    return;
}
$userName = (string) getenv('NPHP_TEST_MYSQL_USER');
$passwordText = (string) getenv('NPHP_TEST_MYSQL_PASSWORD');
try {
    new PDO($serverDsn, $userName, $passwordText);
} catch (PDOException $serverError) {
    echo "no server\n";
    return;
}

$caFilePath = (string) getenv('NPHP_TEST_MYSQL_SSL_CA');
$missingPath = __DIR__ . '/no-such-file.pem';
$caseItems = [
    'missing ca' => [Pdo\Mysql::ATTR_SSL_CA => $missingPath],
    'missing ca, verify off' => [
        Pdo\Mysql::ATTR_SSL_CA => $missingPath,
        Pdo\Mysql::ATTR_SSL_VERIFY_SERVER_CERT => false,
    ],
    'not a ca, verify on' => [
        Pdo\Mysql::ATTR_SSL_CA => __FILE__,
        Pdo\Mysql::ATTR_SSL_VERIFY_SERVER_CERT => true,
    ],
    'unknown cipher' => [
        Pdo\Mysql::ATTR_SSL_CIPHER => 'NO-SUCH-CIPHER',
        Pdo\Mysql::ATTR_SSL_VERIFY_SERVER_CERT => false,
    ],
    'cipher' => [
        Pdo\Mysql::ATTR_SSL_CIPHER => 'ECDHE-RSA-AES256-GCM-SHA384:ECDHE-RSA-AES128-GCM-SHA256',
        Pdo\Mysql::ATTR_SSL_VERIFY_SERVER_CERT => false,
    ],
    'missing cert' => [
        Pdo\Mysql::ATTR_SSL_CERT => $missingPath,
        Pdo\Mysql::ATTR_SSL_VERIFY_SERVER_CERT => false,
    ],
    'missing key only' => [
        Pdo\Mysql::ATTR_SSL_KEY => $missingPath,
        Pdo\Mysql::ATTR_SSL_VERIFY_SERVER_CERT => false,
    ],
    'verify flag only' => [Pdo\Mysql::ATTR_SSL_VERIFY_SERVER_CERT => true],
    'legacy constants' => [
        PDO::MYSQL_ATTR_SSL_CIPHER => 'HIGH',
        PDO::MYSQL_ATTR_SSL_VERIFY_SERVER_CERT => 0,
    ],
];
if ($caFilePath !== '') {
    $caseItems['server ca, verify off'] = [
        Pdo\Mysql::ATTR_SSL_CA => $caFilePath,
        Pdo\Mysql::ATTR_SSL_VERIFY_SERVER_CERT => false,
    ];
    $caseItems['server ca folder, verify off'] = [
        Pdo\Mysql::ATTR_SSL_CAPATH => dirname($caFilePath),
        Pdo\Mysql::ATTR_SSL_VERIFY_SERVER_CERT => false,
    ];
}
foreach ($caseItems as $caseName => $optionMap) {
    echo "$caseName: ";
    try {
        $tlsHandle = new PDO($serverDsn, $userName, $passwordText, $optionMap);
        $cipherRow = $tlsHandle->query("SHOW SESSION STATUS LIKE 'Ssl_cipher'")->fetch(PDO::FETCH_NUM);
        var_dump($cipherRow[1] !== '');
        var_dump($tlsHandle->query('SELECT 6 * 7')->fetchColumn());
        $statementHandle = $tlsHandle->prepare('SELECT ? AS echo_text');
        $statementHandle->execute([str_repeat('tls', 6000)]);
        var_dump(strlen($statementHandle->fetchColumn()));
    } catch (PDOException $tlsError) {
        echo str_replace([$missingPath, __FILE__], ['<missing>', '<not a ca>'], $tlsError->getMessage()), ' ', $tlsError->getCode(), "\n";
    }
}
