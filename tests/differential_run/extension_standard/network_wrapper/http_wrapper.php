<?php
// The http:// and https:// stream wrappers against a small server this
// script starts (http_server.inc, run by the `php` on PATH): bodies,
// $http_response_header and http_get_last_response_headers(), the
// stream's meta data, chunked bodies, failures and their warnings,
// redirects, the `http` context options and TLS with the `ssl` options.

function startServer(string $transportName)
{
    $serverProcess = proc_open(
        ['php', '-n', __DIR__ . '/http_server.inc', $transportName],
        [0 => ['file', '/dev/null', 'r'], 1 => ['pipe', 'w'], 2 => ['file', '/dev/null', 'w']],
        $serverPipes
    );
    $serverAddress = trim((string) fgets($serverPipes[1]));
    return [$serverProcess, $serverPipes[1], $serverAddress];
}

function stopServer(array $serverItems, string $baseUrl, array $contextOptions = []): void
{
    [$serverProcess, $serverOutput] = $serverItems;
    @file_get_contents("$baseUrl/stop", false, stream_context_create($contextOptions));
    fclose($serverOutput);
    proc_close($serverProcess);
}

function hidePort(mixed $shownValue, string $serverAddress): mixed
{
    if (is_array($shownValue)) {
        return array_map(fn ($itemValue) => hidePort($itemValue, $serverAddress), $shownValue);
    }
    return is_string($shownValue) ? str_replace($serverAddress, 'SERVER', $shownValue) : $shownValue;
}

set_error_handler(function (int $errorNumber, string $errorText) use (&$serverAddress) {
    echo 'warning: ', str_replace($serverAddress, 'SERVER', $errorText), "\n";
    return true;
});

$serverItems = startServer('tcp');
$serverAddress = $serverItems[2];
$baseUrl = "http://$serverAddress";

echo "-- a body and its headers\n";
var_dump(file_get_contents("$baseUrl/ok"));
$shownHeaders = $http_response_header;
var_dump($shownHeaders);
$shownHeaders = $http_response_header;
var_dump(http_get_last_response_headers() === $shownHeaders);

echo "-- the stream\n";
$httpStream = fopen("$baseUrl/ok", 'r');
$metaData = stream_get_meta_data($httpStream);
var_dump($metaData['wrapper_type'], $metaData['stream_type'], $metaData['mode'], $metaData['seekable']);
var_dump($metaData['wrapper_data'], $metaData['uri'] === "$baseUrl/ok");
var_dump(ftell($httpStream), fread($httpStream, 3), ftell($httpStream), stream_get_contents($httpStream), feof($httpStream));
fclose($httpStream);

echo "-- chunked\n";
$shownHeaders = $http_response_header;
var_dump(file_get_contents("$baseUrl/chunked"), $shownHeaders);
$noDecodeContext = stream_context_create(['http' => ['auto_decode' => false]]);
var_dump(file_get_contents("$baseUrl/chunked", false, $noDecodeContext));

echo "-- failures\n";
$shownHeaders = $http_response_header;
var_dump(file_get_contents("$baseUrl/missing"), $shownHeaders);
var_dump(file_get_contents("$baseUrl/forbidden"));
$ignoreContext = stream_context_create(['http' => ['ignore_errors' => true]]);
$shownHeaders = $http_response_header;
var_dump(file_get_contents("$baseUrl/missing", false, $ignoreContext), $shownHeaders);
var_dump(file_get_contents("$baseUrl/no-colon"));
var_dump(fopen("$baseUrl/ok", 'w'));
var_dump(file_get_contents('http://127.0.0.1:1/'));

echo "-- redirects\n";
$shownHeaders = $http_response_header;
var_dump(file_get_contents("$baseUrl/redirect"), $shownHeaders);
var_dump(file_get_contents("$baseUrl/dir/relative"));
$shownHeaders = $http_response_header;
var_dump(file_get_contents("$baseUrl/loop"), count($shownHeaders));
$limitContext = stream_context_create(['http' => ['max_redirects' => 2]]);
var_dump(file_get_contents("$baseUrl/redirect", false, $limitContext));
$oneRedirectContext = stream_context_create(['http' => ['max_redirects' => 1]]);
var_dump(file_get_contents("$baseUrl/redirect", false, $oneRedirectContext));
$noFollowContext = stream_context_create(['http' => ['follow_location' => 0]]);
$shownHeaders = $http_response_header;
var_dump(file_get_contents("$baseUrl/redirect", false, $noFollowContext), $shownHeaders);

echo "-- headers\n";
$shownHeaders = $http_response_header;
var_dump(file_get_contents("$baseUrl/folded"), $shownHeaders);
$shownHeaders = $http_response_header;
var_dump(file_get_contents("$baseUrl/continue"), $shownHeaders);

echo "-- request options\n";
$postContext = stream_context_create(['http' => [
    'method' => 'POST',
    'header' => ['X-First: one', 'Content-Type: text/plain'],
    'content' => 'posted body',
    'user_agent' => 'nphp-test',
    'protocol_version' => 1.0,
]]);
echo file_get_contents("$baseUrl/echo", false, $postContext), "\n";
$noTypeContext = stream_context_create(['http' => ['method' => 'PUT', 'content' => 'a=b', 'header' => "Connection: keep-alive\r\nHost: example.test"]]);
echo file_get_contents("$baseUrl/echo?query=1", false, $noTypeContext), "\n";
echo file_get_contents("http://user:pa%20ss@$serverAddress/echo"), "\n";
$redirectPostContext = stream_context_create(['http' => ['method' => 'POST', 'content' => 'kept', 'header' => 'Content-Type: text/plain']]);
echo file_get_contents("$baseUrl/post-redirect", false, $redirectPostContext), "\n";
echo file_get_contents("$baseUrl/see-other", false, $redirectPostContext), "\n";
$fullUriContext = stream_context_create(['http' => ['request_fulluri' => true]]);
echo hidePort(file_get_contents("$baseUrl/echo", false, $fullUriContext), $serverAddress), "\n";
ini_set('user_agent', 'ini-agent');
ini_set('from', 'me@example.test');
echo file_get_contents("$baseUrl/echo"), "\n";
ini_restore('user_agent');
ini_restore('from');

echo "-- notification\n";
$notifyContext = stream_context_create([], ['notification' => function (...$notifyArguments) use ($serverAddress) {
    // The progress counts depend on how the bytes arrive.
    if ($notifyArguments[0] !== STREAM_NOTIFY_PROGRESS && $notifyArguments[0] !== STREAM_NOTIFY_COMPLETED) {
        echo 'notify: ', json_encode(hidePort($notifyArguments, $serverAddress)), "\n";
    }
}]);
var_dump(file_get_contents("$baseUrl/redirect", false, $notifyContext));
var_dump(file_get_contents("$baseUrl/missing", false, $notifyContext));

echo "-- include\n";
set_include_path('.');
var_dump(include "$baseUrl/ok");

echo "-- get_headers\n";
unset($http_response_header);
var_dump(get_headers("$baseUrl/ok"), isset($http_response_header));
var_dump(get_headers("$baseUrl/missing", true));
var_dump(get_headers("$baseUrl/redirect", true));
var_dump(get_headers("$baseUrl/folded", false), get_headers("$baseUrl/no-colon", true));
var_dump(get_headers("$baseUrl/loop", true, stream_context_create(['http' => ['max_redirects' => 2]])));
var_dump(get_headers("$baseUrl/redirect", true, stream_context_create(['http' => ['follow_location' => 0]])));
var_dump(get_headers(__FILE__));
try {
    get_headers("$baseUrl/ok\0");
} catch (ValueError $e) {
    echo $e->getMessage(), "\n";
}

echo "-- wrappers\n";
var_dump(in_array('http', stream_get_wrappers()), in_array('https', stream_get_wrappers()));
http_clear_last_response_headers();
var_dump(http_get_last_response_headers());
stopServer($serverItems, $baseUrl);

echo "-- https\n";
$tlsItems = startServer('ssl');
$serverAddress = $tlsItems[2];
$tlsUrl = "https://$serverAddress";
$fixtureDir = __DIR__ . '/../../extension_bundled/openssl_fixture';
$trustingContext = stream_context_create(['ssl' => ['cafile' => "$fixtureDir/ca_cert.pem"]]);
$shownHeaders = $http_response_header;
var_dump(file_get_contents("$tlsUrl/ok", false, $trustingContext), $shownHeaders);
$tlsStream = fopen("$tlsUrl/chunked", 'r', false, $trustingContext);
$tlsMeta = stream_get_meta_data($tlsStream);
var_dump($tlsMeta['wrapper_type'], $tlsMeta['stream_type'], $tlsMeta['crypto']['protocol'], isset($tlsMeta['crypto']['cipher_name']));
var_dump(stream_get_contents($tlsStream));
fclose($tlsStream);
var_dump(file_get_contents("$tlsUrl/ok"));
$wrongNameContext = stream_context_create(['ssl' => ['cafile' => "$fixtureDir/ca_cert.pem", 'peer_name' => 'other.test']]);
var_dump(file_get_contents("$tlsUrl/ok", false, $wrongNameContext));
$insecureContext = stream_context_create(['ssl' => ['verify_peer' => false, 'verify_peer_name' => false]]);
var_dump(file_get_contents("$tlsUrl/redirect", false, $insecureContext));
stopServer($tlsItems, $tlsUrl, ['ssl' => ['verify_peer' => false, 'verify_peer_name' => false]]);
