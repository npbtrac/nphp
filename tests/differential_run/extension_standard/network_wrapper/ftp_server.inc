<?php
// A small FTP server for the ftp:// wrapper tests, run by the `php` on
// PATH: `php -n ftp_server.inc <root folder> epsv|pasv`. It prints its
// address, then serves the folder's files to one control connection at
// a time, until a `SITE STOP` command.

[, $rootDir, $passiveMode] = $argv + [null, sys_get_temp_dir(), 'epsv'];
$serverSocket = stream_socket_server('tcp://127.0.0.1:0', $errorCode, $errorMessage);
fwrite(STDOUT, stream_socket_get_name($serverSocket, false) . "\n");

function sendReply($controlSocket, string $replyText): void
{
    fwrite($controlSocket, "$replyText\r\n");
}

function openDataListener()
{
    return stream_socket_server('tcp://127.0.0.1:0');
}

function acceptData($dataListener)
{
    return $dataListener ? stream_socket_accept($dataListener, 10) : false;
}

$keepsRunning = true;
while ($keepsRunning && ($controlSocket = stream_socket_accept($serverSocket, 60))) {
    sendReply($controlSocket, '220 nphp test server ready');
    $dataListener = null;
    $renameSource = null;
    while (($commandLine = fgets($controlSocket)) !== false) {
        $commandLine = rtrim($commandLine, "\r\n");
        [$commandName, $commandArgument] = explode(' ', $commandLine, 2) + [1 => ''];
        $localPath = $rootDir . '/' . ltrim($commandArgument, '/');
        switch (strtoupper($commandName)) {
            case 'USER':
                sendReply($controlSocket, $commandArgument === 'nobody' ? '530 Not logged in.' : '331 Please specify the password.');
                break;
            case 'PASS':
                sendReply($controlSocket, $commandArgument === 'wrong' ? '530 Login incorrect.' : '230 Login successful.');
                break;
            case 'TYPE':
                sendReply($controlSocket, '200 Switching type.');
                break;
            case 'SIZE':
                sendReply($controlSocket, is_file($localPath) ? '213 ' . filesize($localPath) : '550 Could not get file size.');
                break;
            case 'MDTM':
                sendReply($controlSocket, is_file($localPath) ? '213 ' . gmdate('YmdHis', filemtime($localPath)) : '550 Could not get file modification time.');
                break;
            case 'CWD':
                sendReply($controlSocket, is_dir($localPath) ? '250 Directory successfully changed.' : '550 Failed to change directory.');
                break;
            case 'EPSV':
                if ($passiveMode !== 'epsv') {
                    sendReply($controlSocket, '500 Unknown command.');
                    break;
                }
                $dataListener = openDataListener();
                $dataPort = substr(strrchr(stream_socket_get_name($dataListener, false), ':'), 1);
                sendReply($controlSocket, "229 Entering Extended Passive Mode (|||$dataPort|)");
                break;
            case 'PASV':
                $dataListener = openDataListener();
                $dataPort = (int) substr(strrchr(stream_socket_get_name($dataListener, false), ':'), 1);
                sendReply($controlSocket, sprintf('227 Entering Passive Mode (127,0,0,1,%d,%d).', intdiv($dataPort, 256), $dataPort % 256));
                break;
            case 'REST':
                sendReply($controlSocket, '350 Restart position accepted.');
                $restartOffset = (int) $commandArgument;
                break;
            case 'RETR':
                if (!is_file($localPath)) {
                    sendReply($controlSocket, '550 Failed to open file.');
                    break;
                }
                sendReply($controlSocket, '150 Opening BINARY mode data connection.');
                $dataSocket = acceptData($dataListener);
                fwrite($dataSocket, substr(file_get_contents($localPath), $restartOffset ?? 0));
                fclose($dataSocket);
                $restartOffset = 0;
                sendReply($controlSocket, '226 Transfer complete.');
                break;
            case 'STOR':
            case 'APPE':
                if (!is_dir(dirname($localPath))) {
                    sendReply($controlSocket, '553 Could not create file.');
                    break;
                }
                sendReply($controlSocket, '150 Ok to send data.');
                $dataSocket = acceptData($dataListener);
                $receivedBytes = stream_get_contents($dataSocket);
                fclose($dataSocket);
                file_put_contents($localPath, $receivedBytes, strtoupper($commandName) === 'APPE' ? FILE_APPEND : 0);
                sendReply($controlSocket, '226 Transfer complete.');
                break;
            case 'NLST':
                if (!is_dir($localPath)) {
                    sendReply($controlSocket, '550 No such directory.');
                    break;
                }
                $dataSocket = acceptData($dataListener);
                sendReply($controlSocket, '150 Here comes the directory listing.');
                $nameItems = array_values(array_diff(scandir($localPath), ['.', '..']));
                foreach ($nameItems as $entryName) {
                    fwrite($dataSocket, rtrim($commandArgument, '/') . "/$entryName\r\n");
                }
                fclose($dataSocket);
                sendReply($controlSocket, '226 Directory send OK.');
                break;
            case 'DELE':
                sendReply($controlSocket, is_file($localPath) && unlink($localPath) ? '250 Delete operation successful.' : '550 Delete operation failed.');
                break;
            case 'RNFR':
                $renameSource = file_exists($localPath) ? $localPath : null;
                sendReply($controlSocket, $renameSource ? '350 Ready for RNTO.' : '550 RNFR command failed.');
                break;
            case 'RNTO':
                sendReply($controlSocket, $renameSource && rename($renameSource, $localPath) ? '250 Rename successful.' : '550 Rename failed.');
                break;
            case 'MKD':
                sendReply($controlSocket, !file_exists($localPath) && mkdir($localPath) ? "257 \"$commandArgument\" created" : '550 Create directory operation failed.');
                break;
            case 'RMD':
                sendReply($controlSocket, is_dir($localPath) && @rmdir($localPath) ? '250 Remove directory operation successful.' : '550 Remove directory operation failed.');
                break;
            case 'SITE':
                sendReply($controlSocket, '200 Stopping.');
                $keepsRunning = false;
                break 2;
            case 'QUIT':
                sendReply($controlSocket, '221 Goodbye.');
                break 2;
            default:
                sendReply($controlSocket, '502 Command not implemented.');
        }
    }
    fclose($controlSocket);
}
