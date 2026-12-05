<?php
// A TLS server's renegotiation limit (`reneg_limit`, `reneg_window`):
// `openssl s_client` renegotiates ("R"); past the limit the server calls
// `reneg_limit_callback` with the stream and closes the connection, or
// warns when there is no callback.
$fixtureDir = __DIR__ . '/openssl_fixture';
foreach ([true, false] as $hasCallback) {
    $sslOptions = [
        'local_cert' => "$fixtureDir/leaf_cert.pem",
        'local_pk' => "$fixtureDir/leaf_key.pem",
        'max_proto_version' => STREAM_CRYPTO_PROTO_TLSv1_2,
        'reneg_limit' => 0,
        'reneg_window' => 30,
    ];
    if ($hasCallback) {
        $sslOptions['reneg_limit_callback'] = function ($limitedStream) {
            echo 'callback: ', get_resource_type($limitedStream), "\n";
            return false;
        };
    }
    $serverSocket = stream_socket_server('ssl://127.0.0.1:0', $errorCode, $errorText,
        STREAM_SERVER_BIND | STREAM_SERVER_LISTEN, stream_context_create(['ssl' => $sslOptions]));
    $serverPort = explode(':', stream_socket_get_name($serverSocket, false))[1];
    $clientProcess = proc_open(
        ['sh', '-c', "(sleep 1; printf 'R\\nR\\n'; sleep 2) | timeout 10 openssl s_client -connect 127.0.0.1:$serverPort >/dev/null 2>&1"],
        [],
        $clientPipes
    );
    $acceptedStream = stream_socket_accept($serverSocket, 10);
    $readItems = [];
    while (!feof($acceptedStream)) {
        $readItems[] = fread($acceptedStream, 100);
    }
    var_dump($readItems);
    fclose($acceptedStream);
    proc_close($clientProcess);
}
