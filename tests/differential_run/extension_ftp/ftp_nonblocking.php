<?php
// The ftp extension's "non-blocking" transfers (ftp_nb_get(),
// ftp_nb_fget(), ftp_nb_put(), ftp_nb_fput(), ftp_nb_continue()) against
// ftp_server.inc, one of them slow; how many times a transfer says
// FTP_MOREDATA depends on timing, so only the end is shown.

require __DIR__ . '/ftp_helper.inc';

function finishTransfer(FTP\Connection $ftpConnection, int|false $transferResult): int|false
{
    while ($transferResult === FTP_MOREDATA) {
        $transferResult = ftp_nb_continue($ftpConnection);
    }
    return $transferResult;
}

$rootDir = makeRootDir('nonblocking');
$serverItems = startServer($rootDir);
$serverAddress = $serverItems[2];
$localDir = "$rootDir/local";
mkdir($localDir);

foreach ([true, false] as $isPassive) {
    echo '== ', $isPassive ? 'passive' : 'active', "\n";
    $ftpConnection = ftp_connect('127.0.0.1', $serverItems[3]);
    ftp_login($ftpConnection, 'user', 'secret');
    ftp_pasv($ftpConnection, $isPassive);

    echo "-- nb_get\n";
    var_dump(finishTransfer($ftpConnection, ftp_nb_get($ftpConnection, "$localDir/slow.bin", 'slow.bin')));
    var_dump(md5_file("$localDir/slow.bin") === md5_file("$rootDir/slow.bin"));
    var_dump(finishTransfer($ftpConnection, ftp_nb_get($ftpConnection, "$localDir/lines.txt", 'lines.txt', FTP_ASCII)));
    var_dump(file_get_contents("$localDir/lines.txt"));
    var_dump(finishTransfer($ftpConnection, ftp_nb_get($ftpConnection, "$localDir/missing.txt", 'missing.txt')));
    var_dump(file_exists("$localDir/missing.txt"));
    var_dump(finishTransfer($ftpConnection, ftp_nb_get($ftpConnection, "$localDir/broken.bin", 'broken.bin')));
    file_put_contents("$localDir/resume.txt", 'HELLO');
    var_dump(finishTransfer($ftpConnection, ftp_nb_get($ftpConnection, "$localDir/resume.txt", 'hello.txt', FTP_BINARY, FTP_AUTORESUME)));
    var_dump(file_get_contents("$localDir/resume.txt"));
    var_dump(ftp_nb_get($ftpConnection, "$rootDir/no/dir/x.txt", 'hello.txt'));

    echo "-- nb_fget\n";
    $memoryStream = fopen('php://memory', 'w+');
    var_dump(finishTransfer($ftpConnection, ftp_nb_fget($ftpConnection, $memoryStream, 'slow.bin')));
    var_dump(strlen(stream_get_contents($memoryStream, -1, 0)));
    $memoryStream = fopen('php://memory', 'w+');
    var_dump(finishTransfer($ftpConnection, ftp_nb_fget($ftpConnection, $memoryStream, 'lines.txt', FTP_ASCII)));
    var_dump(stream_get_contents($memoryStream, -1, 0));
    var_dump(finishTransfer($ftpConnection, ftp_nb_fget($ftpConnection, $memoryStream, 'missing.txt')));

    echo "-- nb_put\n";
    file_put_contents("$localDir/up.txt", str_repeat("row\n", 3000));
    var_dump(finishTransfer($ftpConnection, ftp_nb_put($ftpConnection, 'up_ascii.txt', "$localDir/up.txt", FTP_ASCII)));
    var_dump(filesize("$rootDir/up_ascii.txt"));
    var_dump(finishTransfer($ftpConnection, ftp_nb_put($ftpConnection, 'up_binary.txt', "$localDir/up.txt")));
    var_dump(filesize("$rootDir/up_binary.txt"));
    var_dump(finishTransfer($ftpConnection, ftp_nb_put($ftpConnection, 'no/dir/x.txt', "$localDir/up.txt")));
    var_dump(ftp_nb_put($ftpConnection, 'x.txt', "$localDir/not-there.txt"));
    file_put_contents("$rootDir/partial.txt", 'row');
    var_dump(finishTransfer($ftpConnection, ftp_nb_put($ftpConnection, 'partial.txt', "$localDir/up.txt", FTP_BINARY, FTP_AUTORESUME)));
    var_dump(filesize("$rootDir/partial.txt"));

    echo "-- nb_fput\n";
    $inputStream = fopen('php://memory', 'w+');
    fwrite($inputStream, str_repeat('abc', 5000));
    rewind($inputStream);
    var_dump(finishTransfer($ftpConnection, ftp_nb_fput($ftpConnection, 'up_stream.bin', $inputStream)));
    var_dump(filesize("$rootDir/up_stream.bin"));
    rewind($inputStream);
    var_dump(finishTransfer($ftpConnection, ftp_nb_fput($ftpConnection, 'no/dir/x.bin', $inputStream)));

    echo "-- in use\n";
    $transferResult = ftp_nb_get($ftpConnection, "$localDir/slow2.bin", 'slow.bin');
    var_dump($transferResult);
    var_dump(finishTransfer($ftpConnection, $transferResult));
    var_dump(ftp_nb_continue($ftpConnection));
    var_dump(ftp_close($ftpConnection));
    foreach (['up_ascii.txt', 'up_binary.txt', 'partial.txt', 'up_stream.bin'] as $fileName) {
        @unlink("$rootDir/$fileName");
    }
}

echo "== close during a transfer\n";
$ftpConnection = ftp_connect('127.0.0.1', $serverItems[3]);
ftp_login($ftpConnection, 'user', 'secret');
ftp_pasv($ftpConnection, true);
var_dump(ftp_nb_get($ftpConnection, "$localDir/slow3.bin", 'slow.bin'));
var_dump(ftp_close($ftpConnection));
var_dump(is_file("$localDir/slow3.bin"));

stopServer($serverItems);
removeTree($rootDir);
echo "done\n";
