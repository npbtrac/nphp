<?php
// A small HTTP server for the http:// and https:// wrapper tests, run by
// the `php` on PATH: `php -n http_server.inc tcp|ssl`. It prints its
// address, then answers each request with the response its path names,
// one connection at a time, until `/stop`.

$transportName = $argv[1] ?? 'tcp';
$fixtureDir = __DIR__ . '/../../extension_bundled/openssl_fixture';
$serverContext = stream_context_create(['ssl' => [
    'local_cert' => $fixtureDir . '/leaf_cert.pem',
    'local_pk' => $fixtureDir . '/leaf_key.pem',
]]);
$serverSocket = stream_socket_server(
    "$transportName://127.0.0.1:0",
    $errorCode,
    $errorMessage,
    STREAM_SERVER_BIND | STREAM_SERVER_LISTEN,
    $serverContext
);
if ($serverSocket === false) {
    fwrite(STDOUT, "failed: $errorMessage\n");
    exit(1);
}
fwrite(STDOUT, stream_socket_get_name($serverSocket, false) . "\n");

function readRequest($clientSocket): string
{
    $requestText = '';
    while (($requestLine = fgets($clientSocket)) !== false) {
        $requestText .= $requestLine;
        if ($requestLine === "\r\n") {
            break;
        }
    }
    if (preg_match('/^Content-Length: (\d+)/mi', $requestText, $lengthMatch) && $lengthMatch[1] > 0) {
        $requestText .= fread($clientSocket, (int) $lengthMatch[1]);
    }
    return $requestText;
}

function makeResponse(string $statusLine, array $headerItems, string $bodyText): string
{
    $responseText = "$statusLine\r\n";
    foreach ($headerItems as $headerLine) {
        $responseText .= "$headerLine\r\n";
    }
    return $responseText . "\r\n" . $bodyText;
}

while (true) {
    $clientSocket = @stream_socket_accept($serverSocket, 30);
    if ($clientSocket === false) {
        continue;
    }
    $requestText = readRequest($clientSocket);
    $requestPath = explode(' ', $requestText)[1] ?? '/';
    $plainBody = ['Content-Type: text/plain'];
    $responseText = match (parse_url($requestPath, PHP_URL_PATH)) {
        '/ok' => makeResponse('HTTP/1.1 200 OK', [...$plainBody, 'Content-Length: 5', 'X-Trailing:  spaced  '], 'hello'),
        '/echo' => makeResponse('HTTP/1.1 200 OK', $plainBody, preg_replace('/:\d+\r\n/', ":PORT\r\n", $requestText)),
        '/chunked' => makeResponse('HTTP/1.1 200 OK', [...$plainBody, 'Transfer-Encoding: chunked'], "5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n"),
        '/missing' => makeResponse('HTTP/1.1 404 Not Found', $plainBody, 'nothing here'),
        '/forbidden' => makeResponse('HTTP/1.0 403 Forbidden', $plainBody, 'go away'),
        '/redirect' => makeResponse('HTTP/1.1 302 Found', ['Location: /ok'], ''),
        '/dir/relative' => makeResponse('HTTP/1.1 301 Moved Permanently', ['Location: target'], ''),
        '/dir/target', '/dir//target' => makeResponse('HTTP/1.1 200 OK', $plainBody, "reached $requestPath"),
        '/loop' => makeResponse('HTTP/1.1 302 Found', ['Location: /loop'], ''),
        '/post-redirect' => makeResponse('HTTP/1.1 307 Temporary Redirect', ['Location: /echo'], ''),
        '/see-other' => makeResponse('HTTP/1.1 303 See Other', ['Location: /echo'], ''),
        '/folded' => makeResponse('HTTP/1.1 200 OK', ['X-Folded: first', "  second", 'Content-Length: 2'], 'ok'),
        '/continue' => "HTTP/1.1 100 Continue\r\n\r\n" . makeResponse('HTTP/1.1 200 OK', $plainBody, 'after continue'),
        '/no-colon' => makeResponse('HTTP/1.1 200 OK', ['Broken header'], 'x'),
        '/stop' => makeResponse('HTTP/1.1 200 OK', $plainBody, 'bye'),
        default => makeResponse('HTTP/1.1 500 Internal Server Error', $plainBody, 'unknown'),
    };
    fwrite($clientSocket, $responseText);
    fclose($clientSocket);
    if ($requestPath === '/stop') {
        break;
    }
}
fclose($serverSocket);
