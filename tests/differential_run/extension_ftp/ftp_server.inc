<?php
// A small FTP server for the ftp extension's tests, run by the `php` on
// PATH: `php -n ftp_server.inc <root folder> <listen host>`. It prints its
// address, then serves the folder to one control connection at a time,
// until a `SITE STOP` command. It speaks passive (PASV, EPSV) and active
// (PORT, EPRT) data connections, REST, APPE, listings (NLST, LIST, MLSD),
// explicit TLS (AUTH TLS, PROT P) with a certificate it makes itself, and
// a few test commands: `SITE CHMOD`, `SITE EXEC`, `FEAT` (multi-line),
// `RETR slow.bin` (sent in pieces) and `RETR broken.bin` (426).

[, $rootDir, $listenHost] = $argv + [null, sys_get_temp_dir(), '127.0.0.1'];

function makeCertificateFile(): string
{
    $privateKey = openssl_pkey_new(['private_key_type' => OPENSSL_KEYTYPE_EC, 'curve_name' => 'prime256v1']);
    $signingRequest = openssl_csr_new(['commonName' => 'localhost'], $privateKey, ['digest_alg' => 'sha256']);
    $certificate = openssl_csr_sign($signingRequest, null, $privateKey, 1, ['digest_alg' => 'sha256']);
    openssl_x509_export($certificate, $certificateText);
    openssl_pkey_export($privateKey, $keyText);
    $certificatePath = tempnam(sys_get_temp_dir(), 'nphp_ftp_cert');
    file_put_contents($certificatePath, $certificateText . $keyText);
    return $certificatePath;
}

$certificatePath = makeCertificateFile();
$serverContext = stream_context_create(['ssl' => ['local_cert' => $certificatePath]]);
$serverSocket = stream_socket_server("tcp://$listenHost:0", $errorCode, $errorMessage, STREAM_SERVER_BIND | STREAM_SERVER_LISTEN, $serverContext);
fwrite(STDOUT, stream_socket_get_name($serverSocket, false) . "\n");

function sendReply($controlSocket, string $replyText): void
{
    fwrite($controlSocket, "$replyText\r\n");
}

function makeLocalPath(string $rootDir, string $currentDir, string $pathArgument): string
{
    $remotePath = str_starts_with($pathArgument, '/') ? $pathArgument : rtrim($currentDir, '/') . '/' . $pathArgument;
    return $rootDir . $remotePath;
}

function openDataSocket(array &$sessionState)
{
    if ($sessionState['dataListener']) {
        $dataSocket = stream_socket_accept($sessionState['dataListener'], 10);
        fclose($sessionState['dataListener']);
        $sessionState['dataListener'] = null;
    } elseif ($sessionState['activeAddress']) {
        $dataSocket = stream_socket_client('tcp://' . $sessionState['activeAddress'], $errorCode, $errorMessage, 10);
        $sessionState['activeAddress'] = null;
    } else {
        return false;
    }
    if ($dataSocket && $sessionState['protectsData']) {
        stream_context_set_option($dataSocket, 'ssl', 'local_cert', $GLOBALS['certificatePath']);
        stream_socket_enable_crypto($dataSocket, true, STREAM_CRYPTO_METHOD_TLS_SERVER);
    }
    return $dataSocket;
}

function sendListing($controlSocket, array &$sessionState, array $lineItems): void
{
    sendReply($controlSocket, '150 Here comes the listing.');
    $dataSocket = openDataSocket($sessionState);
    fwrite($dataSocket, implode('', array_map(fn ($lineText) => "$lineText\r\n", $lineItems)));
    fclose($dataSocket);
    sendReply($controlSocket, '226 Listing sent.');
}

function listEntryNames(string $localPath): array
{
    return array_values(array_diff(scandir($localPath), ['.', '..']));
}

$keepsRunning = true;
while ($keepsRunning && ($controlSocket = stream_socket_accept($serverSocket, 60))) {
    sendReply($controlSocket, "220-nphp test server\r\n220 ready");
    $sessionState = ['dataListener' => null, 'activeAddress' => null, 'protectsData' => false];
    $currentDir = '/';
    $renameSource = null;
    $restartOffset = 0;
    $transferType = 'A';
    while (($commandLine = fgets($controlSocket)) !== false) {
        $commandLine = rtrim($commandLine, "\r\n");
        [$commandName, $commandArgument] = explode(' ', $commandLine, 2) + [1 => ''];
        $localPath = makeLocalPath($rootDir, $currentDir, $commandArgument);
        switch (strtoupper($commandName)) {
            case 'AUTH':
                if ($commandArgument !== 'TLS') {
                    sendReply($controlSocket, '504 Unknown mechanism.');
                    break;
                }
                sendReply($controlSocket, '234 Proceed with negotiation.');
                stream_socket_enable_crypto($controlSocket, true, STREAM_CRYPTO_METHOD_TLS_SERVER);
                break;
            case 'PBSZ':
                sendReply($controlSocket, '200 PBSZ=0');
                break;
            case 'PROT':
                $sessionState['protectsData'] = $commandArgument === 'P';
                sendReply($controlSocket, '200 Protection level set.');
                break;
            case 'USER':
                if ($commandArgument === 'nobody') {
                    sendReply($controlSocket, '530 Not logged in.');
                } elseif ($commandArgument === 'anonymous') {
                    sendReply($controlSocket, '230 Anonymous access granted.');
                } else {
                    sendReply($controlSocket, '331 Please specify the password.');
                }
                break;
            case 'PASS':
                sendReply($controlSocket, $commandArgument === 'wrong' ? '530 Login incorrect.' : '230 Login successful.');
                break;
            case 'SYST':
                sendReply($controlSocket, '215 UNIX Type: L8');
                break;
            case 'PWD':
                sendReply($controlSocket, "257 \"$currentDir\" is the current directory");
                break;
            case 'CWD':
                if (is_dir($localPath)) {
                    $currentDir = '/' . trim(substr(realpath($localPath), strlen(realpath($rootDir))), '/');
                    sendReply($controlSocket, '250 Directory successfully changed.');
                } else {
                    sendReply($controlSocket, '550 Failed to change directory.');
                }
                break;
            case 'CDUP':
                $currentDir = dirname($currentDir);
                sendReply($controlSocket, '250 Directory successfully changed.');
                break;
            case 'TYPE':
                if ($commandArgument === 'A' || $commandArgument === 'I') {
                    $transferType = $commandArgument;
                    sendReply($controlSocket, "200 Switching to type $commandArgument.");
                } else {
                    sendReply($controlSocket, '504 Bad type.');
                }
                break;
            case 'SIZE':
                sendReply($controlSocket, is_file($localPath) ? '213 ' . filesize($localPath) : '550 Could not get file size.');
                break;
            case 'MDTM':
                sendReply($controlSocket, is_file($localPath) ? '213 ' . gmdate('YmdHis', filemtime($localPath)) : '550 Could not get file modification time.');
                break;
            case 'EPSV':
                $sessionState['activeAddress'] = null;
                $sessionState['dataListener'] = stream_socket_server("tcp://$listenHost:0");
                $dataPort = substr(strrchr(stream_socket_get_name($sessionState['dataListener'], false), ':'), 1);
                sendReply($controlSocket, "229 Entering Extended Passive Mode (|||$dataPort|)");
                break;
            case 'PASV':
                $sessionState['activeAddress'] = null;
                if (str_contains($listenHost, ':')) {
                    sendReply($controlSocket, '500 PASV over IPv6.');
                    break;
                }
                $sessionState['dataListener'] = stream_socket_server("tcp://$listenHost:0");
                $dataPort = (int) substr(strrchr(stream_socket_get_name($sessionState['dataListener'], false), ':'), 1);
                sendReply($controlSocket, sprintf('227 Entering Passive Mode (127,0,0,1,%d,%d).', intdiv($dataPort, 256), $dataPort % 256));
                break;
            case 'PORT':
                $sessionState['dataListener'] = null;
                $addressParts = explode(',', $commandArgument);
                $sessionState['activeAddress'] = implode('.', array_slice($addressParts, 0, 4)) . ':' . ($addressParts[4] * 256 + $addressParts[5]);
                sendReply($controlSocket, '200 PORT command successful.');
                break;
            case 'EPRT':
                $sessionState['dataListener'] = null;
                $addressParts = explode('|', $commandArgument);
                $sessionState['activeAddress'] = "[{$addressParts[2]}]:{$addressParts[3]}";
                sendReply($controlSocket, '200 EPRT command successful.');
                break;
            case 'REST':
                $restartOffset = (int) $commandArgument;
                sendReply($controlSocket, "350 Restarting at $restartOffset.");
                break;
            case 'RETR':
                if (!is_file($localPath)) {
                    sendReply($controlSocket, '550 Failed to open file.');
                    break;
                }
                sendReply($controlSocket, '150 Opening data connection.');
                $dataSocket = openDataSocket($sessionState);
                $fileBytes = substr(file_get_contents($localPath), $restartOffset);
                $restartOffset = 0;
                if (basename($localPath) === 'slow.bin') {
                    foreach (str_split($fileBytes, 2000) as $pieceBytes) {
                        fwrite($dataSocket, $pieceBytes);
                        usleep(50000);
                    }
                } else {
                    fwrite($dataSocket, $fileBytes);
                }
                fclose($dataSocket);
                sendReply($controlSocket, basename($localPath) === 'broken.bin' ? '426 Transfer aborted.' : '226 Transfer complete.');
                break;
            case 'STOR':
            case 'APPE':
                if (!is_dir(dirname($localPath))) {
                    sendReply($controlSocket, '553 Could not create file.');
                    break;
                }
                sendReply($controlSocket, '150 Ok to send data.');
                $dataSocket = openDataSocket($sessionState);
                $receivedBytes = stream_get_contents($dataSocket);
                fclose($dataSocket);
                if (strtoupper($commandName) === 'APPE') {
                    file_put_contents($localPath, $receivedBytes, FILE_APPEND);
                } elseif ($restartOffset > 0) {
                    $oldBytes = is_file($localPath) ? file_get_contents($localPath) : '';
                    file_put_contents($localPath, substr($oldBytes, 0, $restartOffset) . $receivedBytes);
                } else {
                    file_put_contents($localPath, $receivedBytes);
                }
                $restartOffset = 0;
                sendReply($controlSocket, '226 Transfer complete.');
                break;
            case 'NLST':
            case 'LIST':
            case 'MLSD':
                $listedPath = preg_replace('/^-R ?/', '', $commandArgument);
                $listedPath = makeLocalPath($rootDir, $currentDir, $listedPath);
                if (str_ends_with($listedPath, '/empty')) {
                    sendReply($controlSocket, '226 Nothing to list.');
                    break;
                }
                if (!is_dir($listedPath)) {
                    sendReply($controlSocket, '550 No such directory.');
                    break;
                }
                $lineItems = [];
                foreach (listEntryNames($listedPath) as $entryName) {
                    $entryPath = "$listedPath/$entryName";
                    if (strtoupper($commandName) === 'NLST') {
                        $lineItems[] = $entryName;
                    } elseif (strtoupper($commandName) === 'LIST') {
                        $lineItems[] = sprintf('%s 1 owner group %8d Jan 01 2024 %s', is_dir($entryPath) ? 'drwxr-xr-x' : '-rw-r--r--', is_dir($entryPath) ? 4096 : filesize($entryPath), $entryName);
                    } else {
                        $lineItems[] = sprintf('type=%s;size=%d;modify=20240101000000; %s', is_dir($entryPath) ? 'dir' : 'file', is_dir($entryPath) ? 0 : filesize($entryPath), $entryName);
                    }
                }
                if (strtoupper($commandName) === 'MLSD') {
                    $lineItems[] = 'broken-line-without-space';
                    $lineItems[] = 'type=file;nofact; weird';
                    $lineItems[] = 'type=file;unterminated weird2';
                    $lineItems[] = 'x=1;name=over;123=numeric; has  two spaces';
                }
                sendListing($controlSocket, $sessionState, $lineItems);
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
                if (file_exists($localPath) || !@mkdir($localPath)) {
                    sendReply($controlSocket, '550 Create directory operation failed.');
                } elseif ($commandArgument === 'unquoted') {
                    sendReply($controlSocket, '257 created without quotes');
                } else {
                    sendReply($controlSocket, "257 \"$commandArgument\" created");
                }
                break;
            case 'RMD':
                sendReply($controlSocket, is_dir($localPath) && @rmdir($localPath) ? '250 Remove directory operation successful.' : '550 Remove directory operation failed.');
                break;
            case 'ALLO':
                sendReply($controlSocket, (int) $commandArgument > 1000000 ? '552 Not enough space.' : '202 ALLO command ignored.');
                break;
            case 'FEAT':
                sendReply($controlSocket, "211-Features:\r\n MDTM\r\n SIZE\r\n211 End");
                break;
            case 'NOOP':
                sendReply($controlSocket, '200 NOOP ok.');
                break;
            case 'SITE':
                [$siteCommand, $siteArgument] = explode(' ', $commandArgument, 2) + [1 => ''];
                switch (strtoupper($siteCommand)) {
                    case 'STOP':
                        sendReply($controlSocket, '200 Stopping.');
                        $keepsRunning = false;
                        break 3;
                    case 'CHMOD':
                        sendReply($controlSocket, str_ends_with($siteArgument, 'missing.txt') ? '550 No such file.' : "200 SITE CHMOD $siteArgument ok.");
                        break 2;
                    case 'EXEC':
                        sendReply($controlSocket, $siteArgument === 'fail' ? '500 Exec failed.' : "200 Ran $siteArgument");
                        break 2;
                    case 'HELP':
                        sendReply($controlSocket, '214 Help OK.');
                        break 2;
                }
                sendReply($controlSocket, '500 Unknown SITE command.');
                break;
            case 'QUIT':
                sendReply($controlSocket, '221 Goodbye.');
                break 2;
            default:
                sendReply($controlSocket, '502 Command not implemented.');
        }
    }
    fclose($controlSocket);
}
unlink($certificatePath);
