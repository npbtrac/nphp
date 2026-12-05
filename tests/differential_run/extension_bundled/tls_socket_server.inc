<?php
// A TLS server for tls_socket.php, run by the `php` on PATH:
// `php -n tls_socket_server.inc`. It prints the address of an ssl://
// server and of a tcp:// server that turns TLS on after "STARTTLS\n";
// both echo one line per connection back in upper case, until a client
// sends "STOP\n".

$fixtureDir = __DIR__ . '/openssl_fixture';
$serverContext = stream_context_create(['ssl' => [
    'local_cert' => "$fixtureDir/leaf_cert.pem",
    'local_pk' => "$fixtureDir/leaf_key.pem",
    'alpn_protocols' => 'h2,http/1.1',
]]);
$tlsServer = stream_socket_server('ssl://127.0.0.1:0', $errorCode, $errorMessage, STREAM_SERVER_BIND | STREAM_SERVER_LISTEN, $serverContext);
$plainServer = stream_socket_server('tcp://127.0.0.1:0', $errorCode, $errorMessage, STREAM_SERVER_BIND | STREAM_SERVER_LISTEN, $serverContext);
fwrite(STDOUT, stream_socket_get_name($tlsServer, false) . ' ' . stream_socket_get_name($plainServer, false) . "\n");

while (true) {
    $readItems = [$tlsServer, $plainServer];
    $writeItems = $exceptItems = null;
    if (!stream_select($readItems, $writeItems, $exceptItems, 60)) {
        break;
    }
    foreach ($readItems as $serverSocket) {
        $clientSocket = @stream_socket_accept($serverSocket, 10);
        if ($clientSocket === false) {
            continue;
        }
        if ($serverSocket === $plainServer) {
            if (fgets($clientSocket) !== "STARTTLS\n") {
                fclose($clientSocket);
                continue;
            }
            fwrite($clientSocket, "OK\n");
            if (!@stream_socket_enable_crypto($clientSocket, true, STREAM_CRYPTO_METHOD_TLS_SERVER)) {
                fclose($clientSocket);
                continue;
            }
        }
        $requestLine = fgets($clientSocket);
        if ($requestLine === "STOP\n") {
            fclose($clientSocket);
            break 2;
        }
        fwrite($clientSocket, strtoupper((string) $requestLine));
        fclose($clientSocket);
    }
}
