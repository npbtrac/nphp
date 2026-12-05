<?php
// The ftp extension over IPv6 (EPSV and EPRT data connections) and over
// explicit TLS (ftp_ssl_connect(): AUTH TLS, PBSZ, PROT P, the data
// connections in TLS with the control connection's session), against
// ftp_server.inc.

require __DIR__ . '/ftp_helper.inc';

function runSession(string $hostName, int $portNumber, bool $usesTls, string $rootDir): void
{
    $ftpConnection = $usesTls ? ftp_ssl_connect($hostName, $portNumber, 10) : ftp_connect($hostName, $portNumber, 10);
    var_dump(ftp_login($ftpConnection, 'user', 'secret'));
    var_dump(ftp_pwd($ftpConnection), ftp_systype($ftpConnection));
    foreach ([true, false] as $isPassive) {
        echo '-- ', $isPassive ? 'passive' : 'active', "\n";
        var_dump(ftp_pasv($ftpConnection, $isPassive));
        $nameItems = ftp_nlist($ftpConnection, 'folder');
        var_dump($nameItems);
        $memoryStream = fopen('php://memory', 'w+');
        var_dump(ftp_fget($ftpConnection, $memoryStream, 'lines.txt', FTP_ASCII));
        var_dump(stream_get_contents($memoryStream, -1, 0));
        rewind($memoryStream);
        var_dump(ftp_fput($ftpConnection, 'stored.txt', $memoryStream, FTP_ASCII));
        var_dump(file_get_contents("$rootDir/stored.txt"));
        var_dump(ftp_mlsd($ftpConnection, 'folder/empty'));
        var_dump(ftp_get($ftpConnection, "$rootDir/local.txt", 'missing.txt'));
    }
    var_dump(ftp_raw($ftpConnection, 'NOOP'));
    var_dump(ftp_close($ftpConnection));
}

$rootDir = makeRootDir('ipv6_tls');

echo "== IPv4 TLS\n";
$serverItems = startServer($rootDir);
$serverAddress = $serverItems[2];
runSession('127.0.0.1', $serverItems[3], true, $rootDir);
echo "-- login refused over TLS\n";
$ftpConnection = ftp_ssl_connect('127.0.0.1', $serverItems[3]);
var_dump(ftp_login($ftpConnection, 'nobody', 'x'));
unset($ftpConnection);
stopServer($serverItems);

echo "== IPv6\n";
$serverItems = startServer($rootDir, '[::1]');
$serverAddress = $serverItems[2];
runSession('::1', $serverItems[3], false, $rootDir);
echo "== IPv6 TLS\n";
runSession('::1', $serverItems[3], true, $rootDir);
stopServer($serverItems);

removeTree($rootDir);
echo "done\n";
