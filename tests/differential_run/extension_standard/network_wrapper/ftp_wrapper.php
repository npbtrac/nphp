<?php
// The ftp:// stream wrapper against a small FTP server this script starts
// (ftp_server.inc, run by the `php` on PATH) over a temporary folder:
// reading, writing, appending, stat(), opendir(), unlink(), rename(),
// mkdir() and rmdir(), with the `ftp` context options and the failures'
// warnings; once with EPSV and once with PASV.

set_error_handler(function (int $errorNumber, string $errorText) use (&$serverAddress) {
    echo 'warning: ', str_replace($serverAddress, 'SERVER', $errorText), "\n";
    return true;
});

function startServer(string $rootDir, string $passiveMode): array
{
    $serverProcess = proc_open(
        ['php', '-n', __DIR__ . '/ftp_server.inc', $rootDir, $passiveMode],
        [0 => ['file', '/dev/null', 'r'], 1 => ['pipe', 'w'], 2 => ['file', '/dev/null', 'w']],
        $serverPipes
    );
    return [$serverProcess, $serverPipes[1], trim((string) fgets($serverPipes[1]))];
}

function stopServer(array $serverItems): void
{
    [$serverProcess, $serverOutput, $serverAddress] = $serverItems;
    $controlSocket = stream_socket_client("tcp://$serverAddress");
    fgets($controlSocket);
    fwrite($controlSocket, "SITE STOP\r\n");
    fgets($controlSocket);
    fclose($controlSocket);
    fclose($serverOutput);
    proc_close($serverProcess);
}

function removeTree(string $treePath): void
{
    foreach (array_diff(scandir($treePath), ['.', '..']) as $entryName) {
        $entryPath = "$treePath/$entryName";
        is_dir($entryPath) ? removeTree($entryPath) : unlink($entryPath);
    }
    rmdir($treePath);
}

foreach (['epsv', 'pasv'] as $passiveMode) {
    echo "== $passiveMode\n";
    $rootDir = sys_get_temp_dir() . '/nphp_ftp_' . getmypid() . "_$passiveMode";
    @mkdir($rootDir);
    file_put_contents("$rootDir/hello.txt", "hello from ftp\n");
    touch("$rootDir/hello.txt", 1700000000);
    mkdir("$rootDir/folder");
    file_put_contents("$rootDir/folder/inner.txt", 'inner');

    $serverItems = startServer($rootDir, $passiveMode);
    $serverAddress = $serverItems[2];
    $baseUrl = "ftp://user:secret@$serverAddress";

    echo "-- read\n";
    var_dump(file_get_contents("$baseUrl/hello.txt"));
    $ftpStream = fopen("$baseUrl/hello.txt", 'r');
    $metaData = stream_get_meta_data($ftpStream);
    var_dump($metaData['wrapper_type'], $metaData['stream_type'], $metaData['mode'], $metaData['uri'] === "$baseUrl/hello.txt");
    var_dump(fgets($ftpStream), fgets($ftpStream), feof($ftpStream), fclose($ftpStream));
    $resumeContext = stream_context_create(['ftp' => ['resume_pos' => 6]]);
    var_dump(file_get_contents("$baseUrl/hello.txt", false, $resumeContext));
    var_dump(file_get_contents("ftp://$serverAddress/hello.txt"));
    var_dump(file_get_contents("$baseUrl/missing.txt"));
    var_dump(file_get_contents("ftp://nobody@$serverAddress/hello.txt"));
    var_dump(file_get_contents("ftp://user:wrong@$serverAddress/hello.txt"));
    var_dump(fopen("$baseUrl/hello.txt", 'r+'));
    var_dump(fopen("$baseUrl/hello.txt", 'c'));

    echo "-- write\n";
    var_dump(file_put_contents("$baseUrl/written.txt", 'written data'));
    var_dump(file_get_contents("$rootDir/written.txt"));
    var_dump(file_put_contents("$baseUrl/written.txt", 'again'));
    $overwriteContext = stream_context_create(['ftp' => ['overwrite' => true]]);
    var_dump(file_put_contents("$baseUrl/written.txt", 'replaced', 0, $overwriteContext));
    var_dump(file_put_contents("$baseUrl/written.txt", ' and more', FILE_APPEND));
    var_dump(file_get_contents("$rootDir/written.txt"));
    var_dump(file_put_contents("$baseUrl/no/such/dir/file.txt", 'x'));

    echo "-- stat\n";
    $fileStat = stat("$baseUrl/hello.txt");
    var_dump($fileStat['size'], decoct($fileStat['mode']), $fileStat['mtime'], $fileStat['nlink'], $fileStat['blocks']);
    var_dump(is_file("$baseUrl/hello.txt"), is_dir("$baseUrl/folder"), file_exists("$baseUrl/missing.txt"));
    var_dump(filesize("$baseUrl/hello.txt"), filemtime("$baseUrl/hello.txt"), decoct(fileperms("$baseUrl/folder")));

    echo "-- directories\n";
    $directoryHandle = opendir("$baseUrl/folder");
    var_dump(get_resource_type($directoryHandle), stream_get_meta_data($directoryHandle)['stream_type']);
    while (($entryName = readdir($directoryHandle)) !== false) {
        var_dump($entryName);
    }
    closedir($directoryHandle);
    var_dump(scandir("$baseUrl/"));
    var_dump(mkdir("$baseUrl/made"), is_dir("$rootDir/made"));
    var_dump(mkdir("$baseUrl/made"));
    var_dump(mkdir("$baseUrl/deep/er/est", 0777, true), is_dir("$rootDir/deep/er/est"));
    var_dump(rmdir("$baseUrl/made"), is_dir("$rootDir/made"));
    var_dump(rmdir("$baseUrl/made"));

    echo "-- unlink and rename\n";
    var_dump(rename("$baseUrl/written.txt", "$baseUrl/renamed.txt"), file_exists("$rootDir/renamed.txt"));
    var_dump(rename("$baseUrl/missing.txt", "$baseUrl/other.txt"));
    var_dump(rename("$baseUrl/renamed.txt", "ftp://$serverAddress:2121/x.txt"));
    var_dump(unlink("$baseUrl/renamed.txt"), file_exists("$rootDir/renamed.txt"));
    var_dump(unlink("$baseUrl/renamed.txt"));

    stopServer($serverItems);
    removeTree($rootDir);
}

echo "-- no server\n";
var_dump(file_get_contents('ftp://127.0.0.1:1/file.txt'));
var_dump(@unlink('ftp://127.0.0.1:1/file.txt'), error_get_last()['message']);
var_dump(in_array('ftp', stream_get_wrappers()), in_array('ftps', stream_get_wrappers()));
