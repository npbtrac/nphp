<?php
// Socket streams on the loopback interface: fsockopen(),
// stream_socket_client(), stream_socket_server(), stream_socket_accept()
// and stream_socket_get_name(), with their failures; and stat() through
// file:// URLs (PHPUnit's process isolation lists included files that
// way).

$serverSocket = stream_socket_server('tcp://127.0.0.1:0', $errorCode, $errorMessage);
var_dump(is_resource($serverSocket), $errorCode, $errorMessage);
$serverName = stream_socket_get_name($serverSocket, false);
var_dump(str_starts_with($serverName, '127.0.0.1:'));
$serverPort = (int) substr($serverName, strrpos($serverName, ':') + 1);

$clientSocket = fsockopen('tcp://127.0.0.1', $serverPort, $errorCode, $errorMessage, 5);
var_dump(get_resource_type($clientSocket), $errorCode, $errorMessage);
$metaData = stream_get_meta_data($clientSocket);
var_dump($metaData['stream_type'], $metaData['mode'], $metaData['seekable']);
var_dump($metaData['uri'] === 'tcp://127.0.0.1:' . $serverPort);
var_dump(stream_socket_get_name($clientSocket, true) === $serverName);

$acceptedSocket = stream_socket_accept($serverSocket, 5, $peerName);
var_dump($peerName === stream_socket_get_name($clientSocket, false));
fwrite($clientSocket, "hello\n");
var_dump(fgets($acceptedSocket));
fwrite($acceptedSocket, "back\n");
var_dump(fgets($clientSocket));
fclose($clientSocket);
var_dump(fgets($acceptedSocket), feof($acceptedSocket));
fclose($acceptedSocket);

$secondClient = stream_socket_client('tcp://127.0.0.1:' . $serverPort, $errorCode, $errorMessage, 5);
var_dump(stream_get_meta_data($secondClient)['uri'] === 'tcp://127.0.0.1:' . $serverPort);
$secondAccepted = stream_socket_accept($serverSocket);
var_dump(stream_socket_shutdown($secondClient, STREAM_SHUT_WR));
var_dump(stream_get_contents($secondAccepted));
fclose($secondClient);
fclose($secondAccepted);
fclose($serverSocket);

// Nothing listens on a port just closed.
var_dump(@fsockopen('127.0.0.1', $serverPort, $errorCode, $errorMessage, 5), $errorCode, $errorMessage);
var_dump(@stream_socket_client('tcp://127.0.0.1:' . $serverPort, $errorCode, $errorMessage, 5), $errorCode, $errorMessage);
var_dump(error_get_last()['message'] === "stream_socket_client(): Unable to connect to tcp://127.0.0.1:$serverPort (Connection refused)");
var_dump(fsockopen('127.0.0.1', -1, $errorCode, $errorMessage), $errorCode, $errorMessage);
var_dump(stream_socket_client('127.0.0.1', $errorCode, $errorMessage), $errorCode, $errorMessage);

$fileUrl = 'file://' . __FILE__;
var_dump(is_file($fileUrl), file_exists($fileUrl), is_readable($fileUrl), is_dir('file://' . __DIR__));
var_dump(filesize($fileUrl) === filesize(__FILE__), stat($fileUrl)['size'] === filesize(__FILE__));
var_dump(is_file('file://' . __DIR__ . '/missing.php'));
