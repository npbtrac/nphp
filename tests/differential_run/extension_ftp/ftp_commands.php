<?php
// The ftp extension against a small FTP server (ftp_server.inc): login,
// directories, listings, transfers in both modes with resume and append,
// renames, deletes, SITE, ALLO, raw commands and the server's failure
// replies as warnings; once over passive and once over active data
// connections.

require __DIR__ . '/ftp_helper.inc';

$rootDir = makeRootDir('commands');
$serverItems = startServer($rootDir);
$serverAddress = $serverItems[2];
$localDir = "$rootDir/local";
mkdir($localDir);

foreach ([true, false] as $isPassive) {
    echo '== ', $isPassive ? 'passive' : 'active', "\n";
    $ftpConnection = ftp_connect('127.0.0.1', $serverItems[3], 10);
    var_dump($ftpConnection instanceof FTP\Connection);
    var_dump(ftp_login($ftpConnection, 'user', 'wrong'));
    var_dump(ftp_login($ftpConnection, 'user', 'secret'));
    var_dump(ftp_pasv($ftpConnection, $isPassive));
    var_dump(ftp_systype($ftpConnection), ftp_pwd($ftpConnection));

    echo "-- directories\n";
    var_dump(ftp_chdir($ftpConnection, 'folder'), ftp_pwd($ftpConnection));
    var_dump(ftp_chdir($ftpConnection, 'missing'));
    var_dump(ftp_cdup($ftpConnection), ftp_pwd($ftpConnection));
    var_dump(ftp_mkdir($ftpConnection, 'made'), ftp_mkdir($ftpConnection, 'made'));
    var_dump(ftp_mkdir($ftpConnection, 'unquoted'));
    var_dump(ftp_rmdir($ftpConnection, 'made'), ftp_rmdir($ftpConnection, 'made'));
    var_dump(ftp_rmdir($ftpConnection, 'unquoted'));

    echo "-- listings\n";
    $nameItems = ftp_nlist($ftpConnection, '.');
    sort($nameItems);
    var_dump($nameItems);
    var_dump(ftp_nlist($ftpConnection, 'folder'));
    var_dump(ftp_nlist($ftpConnection, 'folder/empty'));
    var_dump(ftp_nlist($ftpConnection, 'nowhere'));
    var_dump(ftp_rawlist($ftpConnection, 'folder'));
    var_dump(ftp_rawlist($ftpConnection, 'folder', true));
    var_dump(ftp_mlsd($ftpConnection, 'folder'));
    var_dump(ftp_mlsd($ftpConnection, 'nowhere'));

    echo "-- retrieve\n";
    var_dump(ftp_get($ftpConnection, "$localDir/hello.txt", 'hello.txt'));
    var_dump(file_get_contents("$localDir/hello.txt"));
    var_dump(ftp_get($ftpConnection, "$localDir/lines.txt", 'lines.txt', FTP_ASCII));
    var_dump(file_get_contents("$localDir/lines.txt"));
    var_dump(ftp_get($ftpConnection, "$localDir/lines.bin", 'lines.txt', FTP_BINARY));
    var_dump(file_get_contents("$localDir/lines.bin"));
    var_dump(ftp_get($ftpConnection, "$localDir/missing.txt", 'missing.txt'));
    var_dump(file_exists("$localDir/missing.txt"));
    var_dump(ftp_get($ftpConnection, "$localDir/broken.bin", 'broken.bin'));
    var_dump(file_exists("$localDir/broken.bin"));
    var_dump(ftp_get($ftpConnection, "$rootDir/no/such/dir.txt", 'hello.txt'));
    file_put_contents("$localDir/resume.txt", 'HELLO');
    var_dump(ftp_get($ftpConnection, "$localDir/resume.txt", 'hello.txt', FTP_BINARY, FTP_AUTORESUME));
    var_dump(file_get_contents("$localDir/resume.txt"));
    file_put_contents("$localDir/resume.txt", 'XXXXXXXXXXXXXXXXXX');
    var_dump(ftp_get($ftpConnection, "$localDir/resume.txt", 'hello.txt', FTP_BINARY, 6));
    var_dump(file_get_contents("$localDir/resume.txt"));
    $memoryStream = fopen('php://memory', 'w+');
    var_dump(ftp_fget($ftpConnection, $memoryStream, 'lines.txt', FTP_ASCII));
    rewind($memoryStream);
    var_dump(stream_get_contents($memoryStream));
    fwrite($memoryStream, 'tail');
    var_dump(ftp_fget($ftpConnection, $memoryStream, 'hello.txt', FTP_BINARY, FTP_AUTORESUME));
    rewind($memoryStream);
    var_dump(stream_get_contents($memoryStream));
    var_dump(ftp_fget($ftpConnection, $memoryStream, 'missing.txt'));

    echo "-- store\n";
    file_put_contents("$localDir/up.txt", "first\nsecond\n");
    var_dump(ftp_put($ftpConnection, 'up_ascii.txt', "$localDir/up.txt", FTP_ASCII));
    var_dump(file_get_contents("$rootDir/up_ascii.txt"));
    var_dump(ftp_put($ftpConnection, 'up_binary.txt', "$localDir/up.txt"));
    var_dump(file_get_contents("$rootDir/up_binary.txt"));
    var_dump(ftp_append($ftpConnection, 'up_binary.txt', "$localDir/up.txt"));
    var_dump(file_get_contents("$rootDir/up_binary.txt"));
    var_dump(ftp_put($ftpConnection, 'no/such/dir.txt', "$localDir/up.txt"));
    var_dump(ftp_put($ftpConnection, 'up.txt', "$localDir/not-there.txt"));
    file_put_contents("$localDir/long.txt", "0123456789abcdef");
    file_put_contents("$rootDir/partial.txt", '0123');
    var_dump(ftp_put($ftpConnection, 'partial.txt', "$localDir/long.txt", FTP_BINARY, FTP_AUTORESUME));
    var_dump(file_get_contents("$rootDir/partial.txt"));
    $inputStream = fopen('php://memory', 'w+');
    fwrite($inputStream, str_repeat("line\n", 2000));
    rewind($inputStream);
    var_dump(ftp_fput($ftpConnection, 'big.txt', $inputStream, FTP_ASCII));
    var_dump(filesize("$rootDir/big.txt"), ftp_size($ftpConnection, 'big.txt'));
    rewind($inputStream);
    var_dump(ftp_fput($ftpConnection, 'big.bin', $inputStream));
    var_dump(filesize("$rootDir/big.bin"));

    echo "-- files\n";
    var_dump(ftp_size($ftpConnection, 'hello.txt'), ftp_size($ftpConnection, 'missing.txt'));
    var_dump(ftp_mdtm($ftpConnection, 'hello.txt'), ftp_mdtm($ftpConnection, 'missing.txt'));
    var_dump(ftp_rename($ftpConnection, 'big.txt', 'renamed.txt'), ftp_rename($ftpConnection, 'big.txt', 'x.txt'));
    var_dump(ftp_delete($ftpConnection, 'renamed.txt'), ftp_delete($ftpConnection, 'renamed.txt'));
    var_dump(ftp_chmod($ftpConnection, 0644, 'hello.txt'), ftp_chmod($ftpConnection, 0755, 'missing.txt'));
    var_dump(ftp_chmod($ftpConnection, -1, 'hello.txt'));
    var_dump(ftp_site($ftpConnection, 'HELP'), ftp_site($ftpConnection, 'BOGUS'));
    var_dump(ftp_exec($ftpConnection, 'ls'), ftp_exec($ftpConnection, 'fail'));
    var_dump(ftp_alloc($ftpConnection, 100, $allocReply), $allocReply);
    var_dump(ftp_alloc($ftpConnection, 99999999, $allocReply), $allocReply);
    var_dump(ftp_alloc($ftpConnection, 0, $unsetReply), $unsetReply);
    var_dump(ftp_alloc($ftpConnection, 5));
    var_dump(ftp_raw($ftpConnection, 'FEAT'));
    var_dump(ftp_raw($ftpConnection, 'NOOP'));
    var_dump(ftp_raw($ftpConnection, "NOOP\r\nQUIT"));
    var_dump(ftp_raw($ftpConnection, 'BOGUS'));
    var_dump(ftp_raw($ftpConnection, str_repeat('x', 5000)));
    var_dump(ftp_chdir($ftpConnection, "a\nb"));

    echo "-- close\n";
    var_dump(ftp_close($ftpConnection));
    var_dump(ftp_close($ftpConnection));
    try {
        ftp_pwd($ftpConnection);
    } catch (Throwable $thrownError) {
        showError($thrownError);
    }
    foreach (['up_ascii.txt', 'up_binary.txt', 'partial.txt', 'big.bin'] as $fileName) {
        @unlink("$rootDir/$fileName");
    }
}

echo "== anonymous and refused logins\n";
$ftpConnection = ftp_connect('127.0.0.1', $serverItems[3]);
var_dump(ftp_login($ftpConnection, 'anonymous', ''));
var_dump(ftp_quit($ftpConnection));
$ftpConnection = ftp_connect('127.0.0.1', $serverItems[3]);
var_dump(ftp_login($ftpConnection, 'nobody', 'x'));
unset($ftpConnection);
echo "done\n";

stopServer($serverItems);
removeTree($rootDir);
