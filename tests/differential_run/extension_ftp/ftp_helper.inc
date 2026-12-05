<?php
// What the ftp tests share: a temporary folder served by ftp_server.inc
// (run by the `php` on PATH), warnings printed with the server's port
// hidden, and the server stopped at the end.

$serverAddress = "\0unset";
set_error_handler(function (int $errorNumber, string $errorText) use (&$serverAddress) {
    $errorText = str_replace([$serverAddress, sys_get_temp_dir() . '/nphp_ftp_' . getmypid()], ['SERVER', 'ROOT'], $errorText);
    echo 'warning: ', preg_replace('/\(\d+\)$/', '(N)', $errorText), "\n";
    return true;
});

function startServer(string $rootDir, string $listenHost = '127.0.0.1'): array
{
    $serverProcess = proc_open(
        ['php', '-n', __DIR__ . '/ftp_server.inc', $rootDir, $listenHost],
        [0 => ['file', '/dev/null', 'r'], 1 => ['pipe', 'w'], 2 => ['file', '/dev/null', 'w']],
        $serverPipes
    );
    $serverAddress = trim((string) fgets($serverPipes[1]));
    $portNumber = (int) substr($serverAddress, strrpos($serverAddress, ':') + 1);
    return [$serverProcess, $serverPipes[1], $serverAddress, $portNumber];
}

function stopServer(array $serverItems): void
{
    [$serverProcess, $serverOutput, $serverAddress] = $serverItems;
    $controlSocket = stream_socket_client("tcp://$serverAddress");
    fgets($controlSocket);
    fgets($controlSocket);
    fwrite($controlSocket, "SITE STOP\r\n");
    fgets($controlSocket);
    fclose($controlSocket);
    fclose($serverOutput);
    proc_close($serverProcess);
}

function makeRootDir(string $testName): string
{
    $rootDir = sys_get_temp_dir() . '/nphp_ftp_' . getmypid() . "_$testName";
    @mkdir($rootDir);
    file_put_contents("$rootDir/hello.txt", "hello from ftp\n");
    file_put_contents("$rootDir/lines.txt", "one\r\ntwo\r\nlone\rcr\r\nlast");
    file_put_contents("$rootDir/broken.bin", 'partial');
    file_put_contents("$rootDir/slow.bin", str_repeat('0123456789', 1000));
    touch("$rootDir/hello.txt", 1700000000);
    mkdir("$rootDir/folder");
    mkdir("$rootDir/folder/empty");
    file_put_contents("$rootDir/folder/inner.txt", 'inner');
    return $rootDir;
}

function removeTree(string $treePath): void
{
    foreach (array_diff(scandir($treePath), ['.', '..']) as $entryName) {
        $entryPath = "$treePath/$entryName";
        is_dir($entryPath) ? removeTree($entryPath) : unlink($entryPath);
    }
    rmdir($treePath);
}

function showError(Throwable $thrownError): void
{
    echo get_class($thrownError), ': ', $thrownError->getMessage(), "\n";
}
