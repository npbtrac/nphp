<?php
// curl transfers against a local `php -S` server this script starts (the
// `php` on PATH): callbacks, streams, uploads, the multi interface and
// libcurl's errors. Only what doesn't depend on the libcurl version is
// printed (the reference PHP uses the system's libcurl).

$routerPath = tempnam(sys_get_temp_dir(), 'curl_router_');
file_put_contents($routerPath, <<<'ROUTER'
<?php
switch ($_GET['test'] ?? '') {
    case 'post':
        var_dump($_POST);
        break;
    case 'file':
        foreach ($_FILES as $fieldName => $uploadedFile) {
            echo $fieldName, ': ', $uploadedFile['name'], '|', $uploadedFile['type'], '|', $uploadedFile['size'], '|',
                file_get_contents($uploadedFile['tmp_name']), "\n";
        }
        break;
    case 'input':
        echo $_SERVER['REQUEST_METHOD'], ': ', file_get_contents('php://input');
        break;
    case 'header':
        header('X-Custom: yes');
        echo 'body';
        break;
    case 'cookie-set':
        setcookie('flavor', 'oat');
        echo 'set';
        break;
    case 'cookie-get':
        echo $_COOKIE['flavor'] ?? 'none';
        break;
    case 'gzip':
        header('Content-Encoding: gzip');
        echo base64_decode('H4sIAAAAAAACA0vOzy0oSi0uTk1RSMpPqQQAt7T7OA8AAAA=');
        break;
    case 'redirect':
        header('Location: /?test=hello');
        break;
    case 'missing':
        http_response_code(404);
        echo 'missing';
        break;
    case 'big':
        echo str_repeat('0123456789', 50000);
        break;
    default:
        echo "Hello World!\n";
}
ROUTER);
$logPath = tempnam(sys_get_temp_dir(), 'curl_server_log_');
$serverProcess = proc_open(
    ['php', '-n', '-S', '127.0.0.1:0', $routerPath],
    [0 => ['file', '/dev/null', 'r'], 1 => ['file', '/dev/null', 'w'], 2 => ['file', $logPath, 'w']],
    $serverPipes
);
$serverHost = null;
for ($tryIndex = 0; $tryIndex < 200 && $serverHost === null; $tryIndex++) {
    usleep(25000);
    if (preg_match('@Development Server \(http://(127\.0\.0\.1:\d+)\) started@', (string) file_get_contents($logPath), $hostMatch)) {
        $serverHost = $hostMatch[1];
    }
}
if ($serverHost === null) {
    echo "the server did not start\n";
    proc_terminate($serverProcess);
    exit(1);
}
$baseUrl = "http://$serverHost/";

function fetchBody(string $url, array $optionMap = []): string|bool
{
    $curlHandle = curl_init($url);
    curl_setopt($curlHandle, CURLOPT_RETURNTRANSFER, true);
    curl_setopt_array($curlHandle, $optionMap);
    return curl_exec($curlHandle);
}

echo "-- return transfer\n";
$curlHandle = curl_init($baseUrl . '?test=hello');
curl_setopt($curlHandle, CURLOPT_RETURNTRANSFER, true);
var_dump(curl_exec($curlHandle), curl_errno($curlHandle), curl_error($curlHandle));
$transferInfo = curl_getinfo($curlHandle);
var_dump($transferInfo['http_code'], $transferInfo['content_type'], $transferInfo['url'] === $baseUrl . '?test=hello');
var_dump($transferInfo['size_download'], $transferInfo['primary_ip'], $transferInfo['scheme'], $transferInfo['redirect_count']);
var_dump(curl_getinfo($curlHandle, CURLINFO_RESPONSE_CODE), curl_getinfo($curlHandle, CURLINFO_SIZE_DOWNLOAD_T));
var_dump(curl_getinfo($curlHandle, CURLINFO_EFFECTIVE_METHOD), curl_getinfo($curlHandle, CURLINFO_HTTP_VERSION) === CURL_HTTP_VERSION_1_1);

echo "-- to the output\n";
var_dump(curl_exec(curl_init($baseUrl)));

echo "-- callbacks\n";
$curlHandle = curl_init($baseUrl . '?test=header');
curl_setopt($curlHandle, CURLOPT_HEADERFUNCTION, function (CurlHandle $handle, string $headerLine): int {
    if (str_starts_with($headerLine, 'X-') || trim($headerLine) === '') {
        echo 'header: ', json_encode($headerLine), "\n";
    }
    return strlen($headerLine);
});
curl_setopt($curlHandle, CURLOPT_WRITEFUNCTION, function (CurlHandle $handle, string $bodyChunk): int {
    echo "body: $bodyChunk\n";
    return strlen($bodyChunk);
});
var_dump(curl_exec($curlHandle));
curl_setopt($curlHandle, CURLOPT_WRITEFUNCTION, fn ($handle, $bodyChunk) => 0);
var_dump(curl_exec($curlHandle), curl_errno($curlHandle));
curl_setopt($curlHandle, CURLOPT_WRITEFUNCTION, fn ($handle, $bodyChunk) => "3 bytes");
var_dump(curl_exec($curlHandle), curl_errno($curlHandle));

echo "-- the headers in the result\n";
$responseText = fetchBody($baseUrl . '?test=header', [CURLOPT_HEADER => true]);
var_dump(str_starts_with($responseText, "HTTP/1.1 200 OK\r\n"), str_contains($responseText, "\r\nX-Custom: yes\r\n"), substr($responseText, -6));

echo "-- streams\n";
$bodyStream = fopen('php://temp', 'w+');
$headerStream = fopen('php://memory', 'w+');
$curlHandle = curl_init($baseUrl . '?test=big');
curl_setopt($curlHandle, CURLOPT_FILE, $bodyStream);
curl_setopt($curlHandle, CURLOPT_WRITEHEADER, $headerStream);
var_dump(curl_exec($curlHandle));
rewind($bodyStream);
var_dump(strlen(stream_get_contents($bodyStream)));
rewind($headerStream);
var_dump(str_starts_with(stream_get_contents($headerStream), 'HTTP/1.1 200 OK'));
fclose($bodyStream);
fclose($headerStream);
curl_setopt($curlHandle, CURLOPT_URL, $baseUrl);
var_dump(curl_exec($curlHandle));
curl_setopt($curlHandle, CURLOPT_FILE, null);
var_dump(curl_exec($curlHandle));

echo "-- post\n";
var_dump(fetchBody($baseUrl . '?test=post', [CURLOPT_POSTFIELDS => 'first=1&second=two%20words']));
var_dump(fetchBody($baseUrl . '?test=post', [CURLOPT_POSTFIELDS => ['first' => 1, 'list' => ['a', 'b'], 7 => 'seven']]));
var_dump(fetchBody($baseUrl . '?test=post', [CURLOPT_POSTFIELDS => []]));
var_dump(fetchBody($baseUrl . '?test=input', [CURLOPT_CUSTOMREQUEST => 'PATCH', CURLOPT_POSTFIELDS => '{"a":1}']));

echo "-- uploads\n";
$uploadPath = tempnam(sys_get_temp_dir(), 'curl_upload_');
file_put_contents($uploadPath, 'file contents');
$curlHandle = curl_init($baseUrl . '?test=file');
curl_setopt($curlHandle, CURLOPT_RETURNTRANSFER, true);
curl_setopt($curlHandle, CURLOPT_POSTFIELDS, [
    'document' => new CURLFile($uploadPath, 'text/plain', 'notes.txt'),
    'plain' => new CURLFile($uploadPath),
    'inline' => new CURLStringFile('string contents', 'inline.txt', 'text/x-inline'),
]);
echo str_replace(basename($uploadPath), 'TEMP', curl_exec($curlHandle));
$copiedHandle = curl_copy_handle($curlHandle);
echo str_replace(basename($uploadPath), 'TEMP', curl_exec($copiedHandle));
unlink($uploadPath);
var_dump(fetchBody($baseUrl . '?test=file', [CURLOPT_POSTFIELDS => ['gone' => new CURLFile($uploadPath)]]));

echo "-- a request body from a stream and a callback\n";
$inputStream = fopen('php://memory', 'w+');
fwrite($inputStream, 'streamed body');
rewind($inputStream);
var_dump(fetchBody($baseUrl . '?test=input', [CURLOPT_UPLOAD => true, CURLOPT_INFILE => $inputStream, CURLOPT_INFILESIZE => 13]));
$chunkItems = ['first ', 'second', ''];
var_dump(fetchBody($baseUrl . '?test=input', [
    CURLOPT_UPLOAD => true,
    CURLOPT_INFILESIZE => 12,
    CURLOPT_READFUNCTION => function (CurlHandle $handle, $stream, int $maxLength) use (&$chunkItems): string {
        var_dump($stream, $maxLength > 0);
        return array_shift($chunkItems);
    },
]));

echo "-- request headers\n";
$curlHandle = curl_init($baseUrl . '?test=hello');
curl_setopt_array($curlHandle, [CURLOPT_RETURNTRANSFER => true, CURLOPT_HTTPHEADER => ['X-First: 1', 'X-Second: 2'], CURLINFO_HEADER_OUT => true, CURLOPT_USERAGENT => 'nphp-test']);
curl_exec($curlHandle);
echo str_replace($serverHost, 'HOST', curl_getinfo($curlHandle, CURLINFO_HEADER_OUT));
var_dump(curl_getinfo($curlHandle)['request_header'] === curl_getinfo($curlHandle, CURLINFO_HEADER_OUT));
$debugTypeItems = [];
curl_setopt($curlHandle, CURLOPT_DEBUGFUNCTION, function ($handle, int $infoType, string $infoData) use (&$debugTypeItems) {
    $debugTypeItems[$infoType] = true;
});
try {
    curl_setopt($curlHandle, CURLINFO_HEADER_OUT, true);
} catch (ValueError $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
curl_setopt($curlHandle, CURLOPT_VERBOSE, true);
curl_exec($curlHandle);
var_dump(isset($debugTypeItems[CURLINFO_HEADER_OUT], $debugTypeItems[CURLINFO_HEADER_IN], $debugTypeItems[CURLINFO_DATA_IN]));

echo "-- redirects, errors, encodings\n";
var_dump(fetchBody($baseUrl . '?test=redirect', [CURLOPT_FOLLOWLOCATION => true]));
$curlHandle = curl_init($baseUrl . '?test=redirect');
curl_setopt($curlHandle, CURLOPT_RETURNTRANSFER, true);
var_dump(curl_exec($curlHandle), curl_getinfo($curlHandle, CURLINFO_RESPONSE_CODE), curl_getinfo($curlHandle, CURLINFO_REDIRECT_URL) === $baseUrl . '?test=hello');
var_dump(fetchBody($baseUrl . '?test=missing'));
$curlHandle = curl_init($baseUrl . '?test=missing');
curl_setopt_array($curlHandle, [CURLOPT_RETURNTRANSFER => true, CURLOPT_FAILONERROR => true]);
var_dump(curl_exec($curlHandle), curl_errno($curlHandle));
var_dump(fetchBody($baseUrl . '?test=gzip', [CURLOPT_ENCODING => '']));
var_dump(strlen(fetchBody($baseUrl . '?test=gzip')));

echo "-- progress\n";
$progressCount = 0;
$curlHandle = curl_init($baseUrl . '?test=big');
curl_setopt_array($curlHandle, [
    CURLOPT_RETURNTRANSFER => true,
    CURLOPT_NOPROGRESS => false,
    CURLOPT_XFERINFOFUNCTION => function ($handle, $downloadTotal, $downloadNow, $uploadTotal, $uploadNow) use (&$progressCount): int {
        $progressCount++;
        return 0;
    },
]);
var_dump(strlen(curl_exec($curlHandle)), $progressCount > 0);
curl_setopt($curlHandle, CURLOPT_XFERINFOFUNCTION, fn () => 1);
var_dump(curl_exec($curlHandle), curl_errno($curlHandle));
curl_setopt($curlHandle, CURLOPT_PROGRESSFUNCTION, fn () => 0);
curl_setopt($curlHandle, CURLOPT_XFERINFOFUNCTION, null);

echo "-- callbacks that throw or close their handle\n";
$curlHandle = curl_init($baseUrl);
curl_setopt($curlHandle, CURLOPT_WRITEFUNCTION, function (): int {
    throw new RuntimeException('thrown in a callback');
});
try {
    var_dump(curl_exec($curlHandle));
} catch (RuntimeException $caughtError) {
    echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
}
curl_setopt($curlHandle, CURLOPT_WRITEFUNCTION, function (CurlHandle $handle, string $bodyChunk): int {
    foreach (['curl_close', 'curl_reset'] as $functionName) {
        try {
            @$functionName($handle);
        } catch (Error $caughtError) {
            echo $caughtError->getMessage(), "\n";
        }
    }
    curl_setopt($handle, CURLOPT_WRITEFUNCTION, null);
    return strlen($bodyChunk);
});
var_dump(curl_exec($curlHandle));
curl_setopt($curlHandle, CURLOPT_PREREQFUNCTION, fn ($handle, $primaryIp, $localIp, $primaryPort, $localPort) => 42);
try {
    var_dump(curl_exec($curlHandle));
} catch (ValueError $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
curl_setopt($curlHandle, CURLOPT_PREREQFUNCTION, fn ($handle, $primaryIp) => CURL_PREREQFUNC_ABORT);
curl_setopt($curlHandle, CURLOPT_RETURNTRANSFER, true);
var_dump(curl_exec($curlHandle), curl_errno($curlHandle));

echo "-- cookies through a share handle\n";
$shareHandle = curl_share_init();
curl_share_setopt($shareHandle, CURLSHOPT_SHARE, CURL_LOCK_DATA_COOKIE);
$firstHandle = curl_init($baseUrl . '?test=cookie-set');
$secondHandle = curl_init($baseUrl . '?test=cookie-get');
foreach ([$firstHandle, $secondHandle] as $sharingHandle) {
    curl_setopt_array($sharingHandle, [CURLOPT_RETURNTRANSFER => true, CURLOPT_COOKIEFILE => '', CURLOPT_SHARE => $shareHandle]);
}
var_dump(curl_exec($firstHandle), curl_exec($secondHandle), curl_exec(curl_init($baseUrl . '?test=cookie-get')) ?: 'none');
unset($shareHandle);
var_dump(curl_exec($secondHandle));

echo "-- multi\n";
$multiHandle = curl_multi_init();
curl_multi_setopt($multiHandle, CURLMOPT_MAX_HOST_CONNECTIONS, 2);
$handleMap = [];
foreach (['a', 'b', 'c', 'missing'] as $requestName) {
    $requestHandle = curl_init($baseUrl . '?test=' . $requestName);
    curl_setopt($requestHandle, CURLOPT_RETURNTRANSFER, true);
    var_dump(curl_multi_add_handle($multiHandle, $requestHandle));
    $handleMap[(int) $requestHandle] = $requestName;
}
$streamHandle = curl_init($baseUrl . '?test=big');
$multiStream = fopen('php://temp', 'w+');
curl_setopt($streamHandle, CURLOPT_FILE, $multiStream);
curl_multi_add_handle($multiHandle, $streamHandle);
$handleMap[(int) $streamHandle] = 'stream';
$finishedItems = [];
do {
    $multiStatus = curl_multi_exec($multiHandle, $stillRunning);
    while ($messageInfo = curl_multi_info_read($multiHandle, $queuedCount)) {
        $finishedHandle = $messageInfo['handle'];
        $finishedItems[$handleMap[(int) $finishedHandle]] = [
            $messageInfo['msg'],
            $messageInfo['result'],
            curl_getinfo($finishedHandle, CURLINFO_RESPONSE_CODE),
            curl_multi_getcontent($finishedHandle),
        ];
        curl_multi_remove_handle($multiHandle, $finishedHandle);
    }
    if ($stillRunning && curl_multi_select($multiHandle, 1.0) === -1) {
        usleep(1000);
    }
} while ($stillRunning && $multiStatus === CURLM_OK);
ksort($finishedItems);
var_dump($finishedItems, curl_multi_get_handles($multiHandle), curl_multi_errno($multiHandle));
rewind($multiStream);
var_dump(strlen(stream_get_contents($multiStream)));
curl_multi_close($multiHandle);

echo "-- a closed port\n";
$curlHandle = curl_init('http://127.0.0.1:1/');
curl_setopt($curlHandle, CURLOPT_RETURNTRANSFER, true);
var_dump(curl_exec($curlHandle), curl_errno($curlHandle));

proc_terminate($serverProcess);
proc_close($serverProcess);
unlink($routerPath);
unlink($logPath);
