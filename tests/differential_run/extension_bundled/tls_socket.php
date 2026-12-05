<?php
// TLS socket streams against a server this script starts
// (tls_socket_server.inc, run by the `php` on PATH): ssl:// and tls://
// clients with the `ssl` context options, peer verification and its
// warnings, captured certificates, ALPN, stream_get_meta_data()'s crypto
// entry, stream_socket_enable_crypto() on a tcp:// socket, and the
// transports' failures.

set_error_handler(function (int $errorNumber, string $errorText) use (&$tlsAddress) {
    echo 'warning: ', str_replace($tlsAddress, 'SERVER', $errorText), "\n";
    return true;
});

$fixtureDir = __DIR__ . '/openssl_fixture';
$serverProcess = proc_open(
    ['php', '-n', __DIR__ . '/tls_socket_server.inc'],
    [0 => ['file', '/dev/null', 'r'], 1 => ['pipe', 'w'], 2 => ['file', '/dev/null', 'w']],
    $serverPipes
);
[$tlsAddress, $plainAddress] = explode(' ', trim((string) fgets($serverPipes[1])));

function talkOnce($clientSocket, string $requestLine): string|false
{
    fwrite($clientSocket, $requestLine);
    return fgets($clientSocket);
}

function connectTls(string $address, array $sslOptions, string $transportName = 'ssl')
{
    $clientContext = stream_context_create(['ssl' => $sslOptions]);
    return stream_socket_client("$transportName://$address", $errorCode, $errorMessage, 5, STREAM_CLIENT_CONNECT, $clientContext);
}

echo "-- a verified connection\n";
$clientSocket = connectTls($tlsAddress, ['cafile' => "$fixtureDir/ca_cert.pem", 'capture_peer_cert' => true, 'capture_peer_cert_chain' => true, 'alpn_protocols' => 'http/1.1']);
$metaData = stream_get_meta_data($clientSocket);
var_dump(array_keys($metaData), $metaData['crypto']['protocol'], $metaData['crypto']['alpn_protocol'], $metaData['stream_type']);
var_dump(is_string($metaData['crypto']['cipher_name']), is_int($metaData['crypto']['cipher_bits']));
$contextOptions = stream_context_get_options($clientSocket)['ssl'];
var_dump($contextOptions['peer_certificate'] instanceof OpenSSLCertificate, count($contextOptions['peer_certificate_chain']));
var_dump(openssl_x509_parse($contextOptions['peer_certificate'])['subject']['CN']);
var_dump(talkOnce($clientSocket, "hello\n"), fgets($clientSocket), feof($clientSocket));
fclose($clientSocket);

echo "-- tls:// and versions\n";
$clientSocket = connectTls($tlsAddress, ['cafile' => "$fixtureDir/ca_cert.pem", 'max_proto_version' => STREAM_CRYPTO_PROTO_TLSv1_2], 'tls');
var_dump(stream_get_meta_data($clientSocket)['crypto']['protocol'], talkOnce($clientSocket, "tls\n"));
fclose($clientSocket);
$clientSocket = connectTls($tlsAddress, ['cafile' => "$fixtureDir/ca_cert.pem"], 'tlsv1.3');
var_dump(stream_get_meta_data($clientSocket)['crypto']['protocol'], talkOnce($clientSocket, "tlsv13\n"));
fclose($clientSocket);

echo "-- verification failures\n";
var_dump(connectTls($tlsAddress, []));
var_dump(connectTls($tlsAddress, ['cafile' => "$fixtureDir/ca_cert.pem", 'peer_name' => 'wrong.example.org']));
var_dump(connectTls($tlsAddress, ['cafile' => "$fixtureDir/ca_cert.pem", 'peer_fingerprint' => str_repeat('0', 40)]));
var_dump(connectTls($tlsAddress, ['cafile' => "$fixtureDir/missing.pem"]));
$clientSocket = connectTls($tlsAddress, ['verify_peer' => false, 'peer_name' => 'leaf.example.test']);
var_dump(talkOnce($clientSocket, "unverified\n"));
fclose($clientSocket);
$leafCertificate = openssl_x509_read(file_get_contents("$fixtureDir/leaf_cert.pem"));
$clientSocket = connectTls($tlsAddress, ['verify_peer' => false, 'peer_fingerprint' => ['sha256' => openssl_x509_fingerprint($leafCertificate, 'sha256')]]);
var_dump(is_resource($clientSocket));
fclose($clientSocket);

echo "-- stream_socket_enable_crypto()\n";
$clientSocket = stream_socket_client("tcp://$plainAddress", $errorCode, $errorMessage, 5);
var_dump(array_key_exists('crypto', stream_get_meta_data($clientSocket)), talkOnce($clientSocket, "STARTTLS\n"));
stream_context_set_option($clientSocket, 'ssl', 'cafile', "$fixtureDir/ca_cert.pem");
stream_context_set_option($clientSocket, 'ssl', 'peer_name', 'leaf.example.test');
var_dump(stream_socket_enable_crypto($clientSocket, true, STREAM_CRYPTO_METHOD_TLS_CLIENT));
var_dump(stream_get_meta_data($clientSocket)['crypto']['protocol'], talkOnce($clientSocket, "upgraded\n"));
var_dump(stream_socket_enable_crypto($clientSocket, true, STREAM_CRYPTO_METHOD_TLS_CLIENT));
fclose($clientSocket);
$clientSocket = stream_socket_client("tcp://$plainAddress", $errorCode, $errorMessage, 5);
try {
    stream_socket_enable_crypto($clientSocket, true);
} catch (ValueError $valueError) {
    echo $valueError->getMessage(), "\n";
}
fclose($clientSocket);
$memoryStream = fopen('php://memory', 'r+');
var_dump(stream_socket_enable_crypto($memoryStream, true, STREAM_CRYPTO_METHOD_TLS_CLIENT));

echo "-- transports\n";
var_dump(stream_get_transports());
var_dump(stream_socket_client('sslv2://127.0.0.1:1'));
var_dump(stream_socket_client('ssl://127.0.0.1:1', $errorCode, $errorMessage, 1), $errorCode, $errorMessage);
var_dump(stream_socket_server('ssl://127.0.0.1:0') !== false);

$clientSocket = connectTls($tlsAddress, ['verify_peer' => false, 'verify_peer_name' => false]);
fwrite($clientSocket, "STOP\n");
fclose($clientSocket);
fclose($serverPipes[1]);
proc_close($serverProcess);
