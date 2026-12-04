<?php
// curl without a network: handles, options, errors, CURLFile and the
// multi and share handles. The libcurl versions differ (PHP's is the
// system's), so only what doesn't depend on the version is printed.

function showError(callable $failingCall): void
{
    try {
        var_dump($failingCall());
    } catch (Throwable $caughtError) {
        echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
    }
}

$curlHandle = curl_init();
var_dump($curlHandle, is_int((int) $curlHandle), (int) $curlHandle === spl_object_id($curlHandle));
var_dump(curl_errno($curlHandle), curl_error($curlHandle));
var_dump(curl_escape($curlHandle, "a b&c/\xC3\xA9~"), curl_unescape($curlHandle, "a%20b%00c+d"));
var_dump(curl_strerror(CURLE_COULDNT_CONNECT), curl_strerror(CURLE_OK), curl_multi_strerror(CURLM_BAD_HANDLE));
var_dump(curl_share_strerror(1), curl_share_strerror(99));
var_dump(curl_version()['version_number'] > 0, is_array(curl_version()['protocols']));
var_dump(in_array('https', curl_version()['protocols'], true), curl_version()['feature_list']['SSL']);

echo "-- options\n";
showError(fn () => curl_setopt($curlHandle, 99999, 1));
showError(fn () => curl_setopt_array($curlHandle, [CURLOPT_URL => 'http://a.invalid/', 'name' => 1]));
showError(fn () => curl_setopt_array($curlHandle, [CURLOPT_URL => 'http://a.invalid/', 99999 => 1]));
showError(fn () => curl_setopt($curlHandle, CURLOPT_WRITEFUNCTION, 'no_such_function'));
showError(fn () => curl_setopt_array($curlHandle, [CURLOPT_READFUNCTION => [new stdClass, 'nope']]));
showError(fn () => curl_setopt($curlHandle, CURLOPT_URL, "http://a\0b/"));
showError(fn () => curl_setopt($curlHandle, CURLOPT_HTTPHEADER, 'X-Header: 1'));
showError(fn () => curl_setopt($curlHandle, CURLOPT_FILE, 'not a stream'));
showError(fn () => curl_setopt($curlHandle, CURLOPT_FILE, fopen('php://memory', 'r')));
showError(fn () => curl_setopt($curlHandle, CURLOPT_SAFE_UPLOAD, false));
showError(fn () => curl_setopt($curlHandle, CURLOPT_SSL_VERIFYHOST, 1));
$closedStream = fopen('php://memory', 'w');
fclose($closedStream);
showError(fn () => curl_setopt($curlHandle, CURLOPT_FILE, $closedStream));
var_dump(curl_setopt($curlHandle, CURLOPT_URL, 'http://example.invalid/path?q=1'));
var_dump(curl_getinfo($curlHandle, CURLINFO_EFFECTIVE_URL));
var_dump(curl_setopt_array($curlHandle, [
    CURLOPT_RETURNTRANSFER => true,
    CURLOPT_TIMEOUT => '30',
    CURLOPT_HTTPHEADER => ['Accept: text/plain', 'X-Number: 5'],
    CURLOPT_POSTFIELDS => ['field' => 'value', 'list' => ['a', 'b']],
    CURLOPT_PRIVATE => ['some' => 'data'],
    CURLOPT_FOLLOWLOCATION => true,
    CURLOPT_ENCODING => '',
    CURLOPT_PROTOCOLS => CURLPROTO_HTTP | CURLPROTO_HTTPS,
    CURLOPT_WRITEFUNCTION => fn ($handle, $data) => strlen($data),
    CURLOPT_WRITEFUNCTION => null,
    CURLOPT_CUSTOMREQUEST => null,
    CURLOPT_BINARYTRANSFER => true,
]));
var_dump(curl_getinfo($curlHandle, CURLINFO_PRIVATE), curl_getinfo($curlHandle, CURLINFO_HEADER_OUT));
var_dump(curl_getinfo($curlHandle, CURLINFO_RESPONSE_CODE), curl_getinfo($curlHandle, CURLINFO_CONTENT_TYPE));
var_dump(curl_getinfo($curlHandle, 12345678));
$freshInfo = curl_getinfo(curl_init());
var_dump(array_keys($freshInfo), $freshInfo['url'], $freshInfo['content_type'], $freshInfo['http_code']);
var_dump($freshInfo['filetime'], $freshInfo['effective_method'], $freshInfo['conn_id'], $freshInfo['certinfo']);

echo "-- copy, reset, clone\n";
$copiedHandle = curl_copy_handle($curlHandle);
var_dump(get_class($copiedHandle), curl_getinfo($copiedHandle, CURLINFO_PRIVATE));
$clonedHandle = clone $curlHandle;
var_dump(curl_getinfo($clonedHandle, CURLINFO_EFFECTIVE_URL));
curl_reset($curlHandle);
var_dump(curl_getinfo($curlHandle, CURLINFO_PRIVATE), curl_getinfo($curlHandle, CURLINFO_EFFECTIVE_URL));
showError(fn () => new CurlHandle());
showError(fn () => serialize($curlHandle));
showError(fn () => unserialize('O:10:"CurlHandle":0:{}'));
showError(fn () => serialize(new CURLFile('a')));

echo "-- a refused connection\n";
$refusedHandle = curl_init('http://127.0.0.1:1/');
curl_setopt($refusedHandle, CURLOPT_RETURNTRANSFER, true);
var_dump(curl_exec($refusedHandle), curl_errno($refusedHandle), curl_error($refusedHandle) !== '');
var_dump(curl_getinfo($refusedHandle, CURLINFO_RESPONSE_CODE));

echo "-- CURLFile\n";
$uploadFile = new CURLFile('/tmp/upload.txt', 'text/plain');
var_dump((array) $uploadFile, $uploadFile->getFilename(), $uploadFile->getMimeType(), $uploadFile->getPostFilename());
$uploadFile->setMimeType('image/png');
$uploadFile->setPostFilename('picture.png');
var_dump((array) $uploadFile);
var_dump((array) curl_file_create('/tmp/other.txt', null, 'posted.txt'));
showError(fn () => new CURLFile("a\0b"));
var_dump((array) new CURLStringFile('contents', 'name.txt'));
var_dump((array) new CURLStringFile('contents', 'name.txt', 'text/csv'));

echo "-- multi\n";
$multiHandle = curl_multi_init();
var_dump(get_class($multiHandle), curl_multi_errno($multiHandle));
var_dump(curl_multi_add_handle($multiHandle, $copiedHandle));
var_dump(curl_multi_add_handle($multiHandle, $copiedHandle), curl_multi_errno($multiHandle));
var_dump(count(curl_multi_get_handles($multiHandle)));
var_dump(curl_multi_remove_handle($multiHandle, $copiedHandle), count(curl_multi_get_handles($multiHandle)));
var_dump(curl_multi_info_read($multiHandle));
var_dump(curl_multi_setopt($multiHandle, CURLMOPT_MAX_HOST_CONNECTIONS, 8));
var_dump(curl_multi_setopt($multiHandle, CURLMOPT_PIPELINING, 3));
showError(fn () => curl_multi_setopt($multiHandle, 12345, 1));
showError(fn () => curl_multi_setopt($multiHandle, CURLMOPT_PUSHFUNCTION, 'no_such_function'));
showError(fn () => curl_multi_select($multiHandle, -1.0));
var_dump(curl_multi_getcontent($copiedHandle));
var_dump(curl_multi_select($multiHandle, 0.0));
$stillRunning = 'x';
var_dump(curl_multi_exec($multiHandle, $stillRunning), $stillRunning);
showError(fn () => new CurlMultiHandle());
showError(fn () => clone $multiHandle);
curl_multi_close($multiHandle);

echo "-- share\n";
$shareHandle = curl_share_init();
var_dump(get_class($shareHandle));
var_dump(curl_share_setopt($shareHandle, CURLSHOPT_SHARE, CURL_LOCK_DATA_COOKIE), curl_share_errno($shareHandle));
var_dump(curl_share_setopt($shareHandle, CURLSHOPT_SHARE, CURL_LOCK_DATA_DNS));
showError(fn () => curl_share_setopt($shareHandle, 99, 1));
var_dump(curl_share_errno($shareHandle));
var_dump(curl_setopt($copiedHandle, CURLOPT_SHARE, $shareHandle));
showError(fn () => new CurlShareHandle());
$persistentHandle = curl_share_init_persistent([CURL_LOCK_DATA_SSL_SESSION, CURL_LOCK_DATA_DNS, CURL_LOCK_DATA_DNS]);
var_dump(get_class($persistentHandle), $persistentHandle->options);
showError(fn () => curl_share_init_persistent([]));
showError(fn () => curl_share_init_persistent([CURL_LOCK_DATA_COOKIE]));
showError(fn () => curl_share_init_persistent([1234]));
showError(fn () => curl_share_init_persistent(['dns']));
showError(fn () => new CurlSharePersistentHandle());
