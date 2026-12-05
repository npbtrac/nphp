<?php
// stream_socket_pair(), stream_socket_recvfrom()/sendto() and
// STREAM_CLIENT_ASYNC_CONNECT.
$socketPair = stream_socket_pair(STREAM_PF_UNIX, STREAM_SOCK_STREAM, 0);
var_dump(count($socketPair), get_resource_type($socketPair[0]));
var_dump(stream_get_meta_data($socketPair[0])['stream_type']);
fwrite($socketPair[0], "foo");
var_dump(fread($socketPair[1], 3));
var_dump(stream_socket_sendto($socketPair[1], "peeked"));
var_dump(stream_socket_recvfrom($socketPair[0], 4, STREAM_PEEK));
var_dump(stream_socket_recvfrom($socketPair[0], 100, 0, $peerAddress), $peerAddress);
fclose($socketPair[0]);
var_dump(fread($socketPair[1], 10), feof($socketPair[1]));
fclose($socketPair[1]);
var_dump(@stream_socket_pair(-1, STREAM_SOCK_STREAM, 0));
try {
    stream_socket_recvfrom(STDIN, 0);
} catch (ValueError $e) {
    echo $e->getMessage(), "\n";
}
$memoryStream = fopen('php://memory', 'r+');
var_dump(stream_socket_recvfrom($memoryStream, 10), stream_socket_sendto($memoryStream, 'x'));
var_dump(stream_socket_sendto($memoryStream, 'x', 0, 'no address'));

$udpServer = stream_socket_server('udp://127.0.0.1:0', $errorCode, $errorText, STREAM_SERVER_BIND);
$serverName = stream_socket_get_name($udpServer, false);
$udpClient = stream_socket_client("udp://$serverName", $errorCode, $errorText, 1, STREAM_CLIENT_CONNECT | STREAM_CLIENT_ASYNC_CONNECT);
var_dump(stream_socket_sendto($udpClient, 'ping'));
var_dump(stream_socket_recvfrom($udpServer, 100, 0, $clientAddress));
var_dump($clientAddress === stream_socket_get_name($udpClient, false));
var_dump(stream_socket_sendto($udpServer, 'pong', 0, $clientAddress));
var_dump(fread($udpClient, 100));

$tcpServer = stream_socket_server('tcp://127.0.0.1:0');
$tcpName = stream_socket_get_name($tcpServer, false);
var_dump(stream_socket_recvfrom($tcpServer, 10), stream_socket_recvfrom($tcpServer, 10, STREAM_OOB));
$asyncClient = stream_socket_client("tcp://$tcpName", $errorCode, $errorText, 1, STREAM_CLIENT_CONNECT | STREAM_CLIENT_ASYNC_CONNECT);
var_dump(is_resource($asyncClient), stream_get_meta_data($asyncClient)['blocked']);
$acceptedClient = stream_socket_accept($tcpServer, 1);
$readItems = [];
$writeItems = [$asyncClient];
$exceptItems = [];
var_dump(stream_select($readItems, $writeItems, $exceptItems, 1));
fwrite($asyncClient, "async");
var_dump(fread($acceptedClient, 5));
