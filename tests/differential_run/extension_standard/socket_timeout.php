<?php
// stream_set_timeout() on a socket: a blocking read or write that waits
// longer gives up and the stream reports timed_out, as php-src's
// xp_socket does.
$socket_path = sys_get_temp_dir() . '/nphp_socket_timeout_' . getmypid() . '.sock';
@unlink($socket_path);
$server_handle = stream_socket_server('unix://' . $socket_path);
$open_callbacks = [
    'fsockopen' => fn () => fsockopen('unix://' . $socket_path, -1, $error_code, $error_message, 1),
    'pfsockopen' => fn () => pfsockopen('unix://' . $socket_path, -1, $error_code, $error_message, 1),
    'stream_socket_client' => fn () => stream_socket_client('unix://' . $socket_path, $error_code, $error_message, 1),
];
foreach ($open_callbacks as $open_label => $open_callback) {
    echo "--- $open_label\n";
    $client_handle = $open_callback();
    $accepted_handle = stream_socket_accept($server_handle, 1);
    var_dump(stream_set_timeout($client_handle, 0, 100000));
    var_dump(stream_get_meta_data($client_handle)['timed_out']);

    // Nothing to read: the read waits 0.1s and gives up.
    $started_at = microtime(true);
    var_dump(fread($client_handle, 10));
    var_dump(microtime(true) - $started_at < 5);
    var_dump(stream_get_meta_data($client_handle)['timed_out']);

    // Data arrives: the next read gets it and the flag clears.
    fwrite($accepted_handle, "hello\n");
    var_dump(fgets($client_handle));
    var_dump(stream_get_meta_data($client_handle)['timed_out']);

    // Nobody reads: a large write fills the socket and stops short.
    $written_count = @fwrite($client_handle, str_repeat('a', 8 * 1024 * 1024));
    var_dump($written_count > 0 && $written_count < 8 * 1024 * 1024);
    var_dump(stream_get_meta_data($client_handle)['timed_out']);

    // Setting the timeout again clears the flag.
    var_dump(stream_set_timeout($client_handle, 1));
    var_dump(stream_get_meta_data($client_handle)['timed_out']);
    fclose($client_handle);
    fclose($accepted_handle);
}

// Non-blocking sockets never time out.
$client_handle = stream_socket_client('unix://' . $socket_path);
$accepted_handle = stream_socket_accept($server_handle, 1);
stream_set_blocking($client_handle, false);
var_dump(fread($client_handle, 10));
var_dump(stream_get_meta_data($client_handle)['timed_out']);
fclose($client_handle);
fclose($accepted_handle);

// Other streams have no timeout.
$memory_handle = fopen('php://memory', 'r+');
var_dump(stream_set_timeout($memory_handle, 1));
fclose($server_handle);
unlink($socket_path);
