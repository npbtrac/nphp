<?php
// The ftp extension's argument errors, options, the FTP\Connection class
// and connections that fail.

require __DIR__ . '/ftp_helper.inc';

function runCase(string $caseName, callable $caseCallable): void
{
    echo "-- $caseName\n";
    try {
        var_dump($caseCallable());
    } catch (Throwable $thrownError) {
        showError($thrownError);
    }
}

var_dump(FTP_ASCII, FTP_TEXT, FTP_BINARY, FTP_IMAGE, FTP_AUTORESUME, FTP_TIMEOUT_SEC);
var_dump(FTP_AUTOSEEK, FTP_USEPASVADDRESS, FTP_FAILED, FTP_FINISHED, FTP_MOREDATA);
$connectionClass = new ReflectionClass(FTP\Connection::class);
var_dump($connectionClass->isFinal(), $connectionClass->isCloneable(), $connectionClass->isInternal());
var_dump(extension_loaded('ftp'), function_exists('ftp_ssl_connect'));

runCase('new', fn () => new FTP\Connection());
runCase('timeout zero', fn () => ftp_connect('127.0.0.1', 21, 0));
runCase('timeout negative', fn () => ftp_ssl_connect('127.0.0.1', 21, -5));
runCase('timeout huge', fn () => ftp_connect('127.0.0.1', 21, PHP_INT_MAX));
runCase('unknown host', fn () => ftp_connect('nonexistent.invalid', 21, 2));
runCase('empty host', fn () => ftp_connect('', 21, 2));
runCase('refused', fn () => ftp_connect('127.0.0.1', 1, 2));

$rootDir = makeRootDir('errors');
$serverItems = startServer($rootDir);
$serverAddress = $serverItems[2];
$ftpConnection = ftp_connect('127.0.0.1', $serverItems[3]);
ftp_login($ftpConnection, 'user', 'secret');

runCase('clone', fn () => clone $ftpConnection);
runCase('serialize', fn () => serialize($ftpConnection));
runCase('var_dump', function () use ($ftpConnection) {
    var_dump($ftpConnection);
    return (array) $ftpConnection;
});
runCase('options', fn () => [
    ftp_get_option($ftpConnection, FTP_TIMEOUT_SEC),
    ftp_get_option($ftpConnection, FTP_AUTOSEEK),
    ftp_get_option($ftpConnection, FTP_USEPASVADDRESS),
    ftp_set_option($ftpConnection, FTP_TIMEOUT_SEC, 33),
    ftp_set_option($ftpConnection, FTP_AUTOSEEK, false),
    ftp_set_option($ftpConnection, FTP_USEPASVADDRESS, false),
    ftp_get_option($ftpConnection, FTP_TIMEOUT_SEC),
    ftp_get_option($ftpConnection, FTP_AUTOSEEK),
    ftp_get_option($ftpConnection, FTP_USEPASVADDRESS),
]);
runCase('get option unknown', fn () => ftp_get_option($ftpConnection, 99));
runCase('set option unknown', fn () => ftp_set_option($ftpConnection, 99, 1));
runCase('timeout as string', fn () => ftp_set_option($ftpConnection, FTP_TIMEOUT_SEC, '5'));
runCase('timeout as float', fn () => ftp_set_option($ftpConnection, FTP_TIMEOUT_SEC, 1.5));
runCase('timeout zero option', fn () => ftp_set_option($ftpConnection, FTP_TIMEOUT_SEC, 0));
runCase('timeout huge option', fn () => ftp_set_option($ftpConnection, FTP_TIMEOUT_SEC, PHP_INT_MAX));
runCase('autoseek as int', fn () => ftp_set_option($ftpConnection, FTP_AUTOSEEK, 1));
runCase('passive address as object', fn () => ftp_set_option($ftpConnection, FTP_USEPASVADDRESS, new stdClass()));
runCase('passive address as null', fn () => ftp_set_option($ftpConnection, FTP_USEPASVADDRESS, null));
ftp_set_option($ftpConnection, FTP_AUTOSEEK, true);
ftp_set_option($ftpConnection, FTP_USEPASVADDRESS, true);

$localPath = "$rootDir/local.txt";
file_put_contents($localPath, 'local');
$memoryStream = fopen('php://memory', 'w+');
runCase('get mode', fn () => ftp_get($ftpConnection, $localPath, 'hello.txt', 3));
runCase('fget mode', fn () => ftp_fget($ftpConnection, $memoryStream, 'hello.txt', 0));
runCase('put mode', fn () => ftp_put($ftpConnection, 'x', $localPath, 7));
runCase('append mode', fn () => ftp_append($ftpConnection, 'x', $localPath, 9));
runCase('nb_get mode', fn () => ftp_nb_get($ftpConnection, $localPath, 'x', 5));
runCase('nb_put mode', fn () => ftp_nb_put($ftpConnection, 'x', $localPath, 5));
runCase('nb_fget mode', fn () => ftp_nb_fget($ftpConnection, $memoryStream, 'x', 5));
runCase('nb_fput mode', fn () => ftp_nb_fput($ftpConnection, 'x', $memoryStream, 5));
runCase('nul get local', fn () => ftp_get($ftpConnection, "a\0b", 'x'));
runCase('nul get remote', fn () => ftp_get($ftpConnection, 'a', "x\0y"));
runCase('nul put', fn () => ftp_put($ftpConnection, "x\0", $localPath));
runCase('nul append', fn () => ftp_append($ftpConnection, 'x', "$localPath\0"));
runCase('nul nb_put', fn () => ftp_nb_put($ftpConnection, "x\0", $localPath));
runCase('nul nlist', fn () => ftp_nlist($ftpConnection, "a\0b"));
runCase('nul size', fn () => ftp_size($ftpConnection, "a\0b"));
runCase('nul mdtm', fn () => ftp_mdtm($ftpConnection, "a\0b"));
runCase('nul chmod', fn () => ftp_chmod($ftpConnection, 0644, "a\0b"));
runCase('nul chdir', fn () => ftp_chdir($ftpConnection, "fol\0der"));
runCase('empty chmod', fn () => ftp_chmod($ftpConnection, 0644, ''));
runCase('empty local get', fn () => ftp_get($ftpConnection, '', 'hello.txt'));
runCase('empty local nb_get', fn () => ftp_nb_get($ftpConnection, '', 'hello.txt'));
runCase('empty local put', fn () => ftp_put($ftpConnection, 'x', ''));
runCase('fget no stream', fn () => ftp_fget($ftpConnection, 'nope', 'hello.txt'));
runCase('fput closed stream', function () use ($ftpConnection) {
    $closedStream = fopen('php://memory', 'r');
    fclose($closedStream);
    return ftp_fput($ftpConnection, 'x', $closedStream);
});
runCase('nb_continue idle', fn () => ftp_nb_continue($ftpConnection));
runCase('wrong object', fn () => ftp_pwd(new stdClass()));
runCase('login control chars', fn () => ftp_login($ftpConnection, "user\r\nPASS x", 'secret'));
runCase('site empty', fn () => ftp_site($ftpConnection, ''));
runCase('raw empty', fn () => ftp_raw($ftpConnection, ''));
runCase('raw nul', fn () => ftp_raw($ftpConnection, "NOOP\0junk"));

runCase('close', fn () => ftp_close($ftpConnection));
foreach (['ftp_pwd', 'ftp_systype', 'ftp_cdup', 'ftp_nb_continue'] as $functionName) {
    runCase("closed $functionName", fn () => $functionName($ftpConnection));
}
runCase('closed chdir', fn () => ftp_chdir($ftpConnection, 'x'));
runCase('closed get_option', fn () => ftp_get_option($ftpConnection, FTP_TIMEOUT_SEC));
runCase('closed quit', fn () => ftp_quit($ftpConnection));

echo "-- greeting refused\n";
$fakeServer = stream_socket_server('tcp://127.0.0.1:0');
$fakeName = stream_socket_get_name($fakeServer, false);
$fakePort = (int) substr($fakeName, strrpos($fakeName, ':') + 1);
$clientSocket = stream_socket_client("tcp://$fakeName");
fclose($clientSocket);
fclose($fakeServer);
var_dump(ftp_connect('127.0.0.1', $fakePort, 1));

stopServer($serverItems);
removeTree($rootDir);
echo "done\n";
