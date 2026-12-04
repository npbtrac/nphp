<?php

// Stream filters: the built-in ones, user filters, the bucket functions,
// removing filters and php://filter.

function make_memory_stream(string $content)
{
    $stream = fopen('php://memory', 'w+');
    fwrite($stream, $content);
    rewind($stream);
    return $stream;
}

function read_filtered(string $content, string $filter_name, $params = null): string
{
    $stream = make_memory_stream($content);
    if ($params === null) {
        stream_filter_append($stream, $filter_name, STREAM_FILTER_READ);
    } else {
        stream_filter_append($stream, $filter_name, STREAM_FILTER_READ, $params);
    }
    $result = stream_get_contents($stream);
    fclose($stream);
    return $result;
}

function write_filtered(string $content, string $filter_name, $params = null): string
{
    $stream = fopen('php://memory', 'w+');
    if ($params === null) {
        $filter = stream_filter_append($stream, $filter_name, STREAM_FILTER_WRITE);
    } else {
        $filter = stream_filter_append($stream, $filter_name, STREAM_FILTER_WRITE, $params);
    }
    fwrite($stream, $content);
    stream_filter_remove($filter);
    rewind($stream);
    $result = stream_get_contents($stream);
    fclose($stream);
    return $result;
}

$builtin_names = ['string.rot13', 'string.toupper', 'string.tolower', 'convert.*', 'consumed', 'dechunk'];
echo 'builtin filters: ', json_encode(array_map(
    fn ($filter_name) => in_array($filter_name, stream_get_filters(), true),
    $builtin_names
)), "\n";

// The string filters.
echo 'rot13: ', read_filtered('Hello, World!', 'string.rot13'), "\n";
echo 'toupper: ', read_filtered('Hello, World!', 'string.toupper'), "\n";
echo 'tolower: ', write_filtered('Hello, World!', 'string.tolower'), "\n";

$stream = make_memory_stream("line one\nline two\nline three\n");
$first_filter = stream_filter_append($stream, 'string.toupper', STREAM_FILTER_READ);
var_dump($first_filter, get_resource_type($first_filter));
stream_filter_prepend($stream, 'string.rot13', STREAM_FILTER_READ);
echo 'fgets: ', json_encode([fgets($stream), stream_get_line($stream, 100, "\n"), feof($stream)]), "\n";
echo 'rest: ', json_encode([fread($stream, 100), feof($stream), ftell($stream)]), "\n";
fclose($stream);
var_dump($first_filter);

// Appending a read filter runs what is already buffered through it.
$path = tempnam(sys_get_temp_dir(), 'flt');
file_put_contents($path, "abcdef\nghijkl\n");
$stream = fopen($path, 'r');
echo 'before: ', fgets($stream);
stream_filter_append($stream, 'string.toupper');
echo 'after: ', fgets($stream);
fclose($stream);

// The chains a filter goes on, from the stream's mode.
$stream = fopen($path, 'r+');
stream_filter_append($stream, 'string.toupper');
fwrite($stream, 'xyz');
rewind($stream);
echo 'both chains: ', json_encode(fread($stream, 100)), "\n";
fclose($stream);
echo 'written: ', json_encode(file_get_contents($path)), "\n";
var_dump(@fopen($path, 'x+'));
$stream = fopen($path, 'c');
var_dump(stream_filter_append($stream, 'string.toupper'));
fclose($stream);
unlink($path);

// base64 and quoted-printable.
echo 'base64: ', read_filtered('Hello, filtered world!', 'convert.base64-encode'), "\n";
echo 'base64 back: ', read_filtered('SGVsbG8sIGZpbHRlcmVkIHdvcmxkIQ==', 'convert.base64-decode'), "\n";
echo 'base64 lines: ', json_encode(write_filtered(str_repeat('0123456789', 6), 'convert.base64-encode', [
    'line-length' => 20,
    'line-break-chars' => "|\n",
])), "\n";
echo 'base64 short lines: ', json_encode(write_filtered(str_repeat('ab', 10), 'convert.base64-encode', [
    'line-length' => 3,
])), "\n";
echo 'base64 default break: ', json_encode(write_filtered(str_repeat('xy', 20), 'convert.base64-encode', [
    'line-length' => 16,
])), "\n";
echo 'base64 spaces: ', read_filtered("SGVs\r\nbG8 =", 'convert.base64-decode'), "\n";
echo 'base64 bad: ', json_encode(read_filtered('SGVs=bG8=', 'convert.base64-decode')), "\n";
echo 'base64 unfinished: ', json_encode(read_filtered('SGVsbA', 'convert.base64-decode')), "\n";
echo 'qp: ', json_encode(read_filtered("caf\xC3\xA9 = ok\ttabs \r\nnext line", 'convert.quoted-printable-encode')), "\n";
echo 'qp lines: ', json_encode(write_filtered(str_repeat("long text with = signs ", 4), 'convert.quoted-printable-encode', [
    'line-length' => 20,
    'line-break-chars' => "\n",
])), "\n";
echo 'qp binary: ', json_encode(write_filtered("a b\r\nc\td", 'convert.quoted-printable-encode', ['binary' => true])), "\n";
echo 'qp first: ', json_encode(write_filtered("abc def\r\nghi", 'convert.quoted-printable-encode', [
    'line-length' => 10,
    'force-encode-first' => true,
])), "\n";
echo 'qp trailing: ', json_encode(write_filtered("end  \r\nnext \t\r\n", 'convert.quoted-printable-encode', [
    'line-length' => 76,
    'line-break-chars' => "\r\n",
])), "\n";
echo 'qp decode: ', json_encode(read_filtered("caf=C3=A9 =3D ok=\r\nnext=\nline=3d", 'convert.quoted-printable-decode')), "\n";
echo 'qp decode breaks: ', json_encode(write_filtered("a=\r\nb= \t\r\nc=\rd", 'convert.quoted-printable-decode', [
    'line-break-chars' => "\r\n",
])), "\n";
echo 'qp decode bad: ', json_encode(read_filtered('ab=XYcd', 'convert.quoted-printable-decode')), "\n";
echo 'convert params: ', json_encode(read_filtered('abc', 'convert.base64-encode', 'nope')), "\n";
echo 'convert unknown: ', json_encode(read_filtered('abc', 'convert.nothing')), "\n";
echo 'case: ', read_filtered('abc', 'CONVERT.BASE64-ENCODE'), ' ', read_filtered('abc', 'convert.BASE64-ENCODE'), "\n";

// A filter that is fed little by little keeps its state.
$stream = fopen('php://memory', 'w+');
stream_filter_append($stream, 'convert.base64-encode', STREAM_FILTER_WRITE);
foreach (['a', 'bc', 'd', 'efg', 'h'] as $piece) {
    fwrite($stream, $piece);
}
fflush($stream);
echo 'pieces before close: ', json_encode(stream_get_contents($stream, -1, 0)), "\n";
fclose($stream);

// dechunk and consumed.
echo 'dechunk: ', json_encode(read_filtered("5\r\nhello\r\n7;ext=1\r\n, world\r\n0\r\ntrailer\r\n", 'dechunk')), "\n";
echo 'dechunk bad: ', json_encode(read_filtered("zz\r\nraw data", 'dechunk')), "\n";
echo 'consumed: ', json_encode(read_filtered('counted bytes', 'consumed')), "\n";

// Unknown filters.
$stream = make_memory_stream('data');
var_dump(stream_filter_append($stream, 'no.such.filter'));
var_dump(stream_filter_append($stream, 'nofilter'));
var_dump(stream_filter_prepend($stream, 'string.unknown'));
fclose($stream);

// stream_filter_remove() flushes what the filter holds.
$stream = fopen('php://memory', 'w+');
$encoder = stream_filter_append($stream, 'convert.base64-encode', STREAM_FILTER_WRITE);
fwrite($stream, 'abcd');
echo 'held: ', json_encode(stream_get_contents($stream, -1, 0)), "\n";
var_dump(stream_filter_remove($encoder));
echo 'flushed: ', json_encode(stream_get_contents($stream, -1, 0)), "\n";
fwrite($stream, '!');
echo 'unfiltered: ', json_encode(stream_get_contents($stream, -1, 0)), "\n";
try {
    stream_filter_remove($encoder);
} catch (TypeError $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}
try {
    stream_filter_remove($stream);
} catch (TypeError $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}
try {
    stream_filter_remove('nope');
} catch (TypeError $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}
fclose($stream);

// A read filter removed mid-stream: the rest reads plain.
$stream = make_memory_stream(str_repeat('abc', 4));
$upper = stream_filter_append($stream, 'string.toupper');
echo 'part: ', fread($stream, 4), "\n";
stream_filter_remove($upper);
echo 'rest: ', fread($stream, 100), "\n";
fclose($stream);

// A user filter.
class TraceFilter extends php_user_filter
{
    public static array $log = [];

    public function onCreate(): bool
    {
        self::$log[] = "create {$this->filtername} " . json_encode($this->params);
        return true;
    }

    public function filter($in, $out, &$consumed, bool $closing): int
    {
        $pieces = [];
        while ($bucket = stream_bucket_make_writeable($in)) {
            $pieces[] = $bucket->data;
            $consumed += $bucket->datalen;
            $bucket->data = strrev($bucket->data);
            stream_bucket_append($out, $bucket);
        }
        if ($closing && $this->stream !== null) {
            stream_bucket_append($out, stream_bucket_new($this->stream, '[end]'));
        }
        self::$log[] = 'filter ' . json_encode($pieces) . ' closing=' . json_encode($closing)
            . ' stream=' . get_debug_type($this->stream) . ' consumed=' . json_encode($consumed);
        return PSFS_PASS_ON;
    }

    public function onClose(): void
    {
        self::$log[] = "close {$this->filtername} stream=" . get_debug_type($this->stream);
    }
}

var_dump(stream_filter_register('trace.*', 'TraceFilter'));
var_dump(stream_filter_register('trace.*', 'TraceFilter'));
var_dump(stream_filter_register('string.rot13', 'TraceFilter'));
try {
    stream_filter_register('', 'TraceFilter');
} catch (ValueError $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}
try {
    stream_filter_register('empty.class', '');
} catch (ValueError $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}
echo 'registered: ', json_encode(in_array('trace.*', stream_get_filters(), true)), "\n";

$stream = make_memory_stream('abcdef');
$trace = stream_filter_append($stream, 'trace.reverse', STREAM_FILTER_READ, ['level' => 2]);
echo 'user read: ', json_encode(stream_get_contents($stream)), "\n";
fclose($stream);
echo json_encode(TraceFilter::$log, JSON_PRETTY_PRINT), "\n";
TraceFilter::$log = [];

$stream = fopen('php://memory', 'w+');
stream_filter_append($stream, 'trace.write', STREAM_FILTER_WRITE);
echo 'user write: ', json_encode([fwrite($stream, 'hello'), fwrite($stream, 'world')]), "\n";
fclose($stream);
echo json_encode(TraceFilter::$log, JSON_PRETTY_PRINT), "\n";
TraceFilter::$log = [];

// A filter that holds input back until the end.
class HoldFilter extends php_user_filter
{
    private string $held = '';

    public function filter($in, $out, &$consumed, bool $closing): int
    {
        while ($bucket = stream_bucket_make_writeable($in)) {
            $this->held .= $bucket->data;
            $consumed += $bucket->datalen;
        }
        if (!$closing) {
            return PSFS_FEED_ME;
        }
        $bucket = stream_bucket_new($this->stream, strtoupper($this->held));
        stream_bucket_prepend($out, $bucket);
        return PSFS_PASS_ON;
    }
}
stream_filter_register('hold', 'HoldFilter');
$stream = make_memory_stream('held until the end');
stream_filter_append($stream, 'hold', STREAM_FILTER_READ);
echo 'hold: ', json_encode([fread($stream, 5), feof($stream)]), "\n";
fclose($stream);

$stream = fopen('php://memory', 'w+');
$hold = stream_filter_append($stream, 'hold', STREAM_FILTER_WRITE);
fwrite($stream, 'one ');
fwrite($stream, 'two');
echo 'hold write: ', json_encode(stream_get_contents($stream, -1, 0)), "\n";
stream_filter_remove($hold);
echo 'hold removed: ', json_encode(stream_get_contents($stream, -1, 0)), "\n";
fclose($stream);

// A filter that fails.
class FailFilter extends php_user_filter
{
    public function filter($in, $out, &$consumed, bool $closing): int
    {
        return PSFS_ERR_FATAL;
    }
}
stream_filter_register('fail', 'FailFilter');
$stream = make_memory_stream("line\nmore\n");
stream_filter_append($stream, 'fail', STREAM_FILTER_READ);
echo 'fail: ', json_encode([fread($stream, 10), fgets($stream), feof($stream)]), "\n";
fclose($stream);
$stream = fopen('php://memory', 'w+');
stream_filter_append($stream, 'fail', STREAM_FILTER_WRITE);
echo 'fail write: ', json_encode(fwrite($stream, 'data')), "\n";
fclose($stream);
$stream = make_memory_stream("buffered\n");
fgets($stream);
fseek($stream, 0);
fread($stream, 2);
var_dump(stream_filter_append($stream, 'fail', STREAM_FILTER_READ));
fclose($stream);

// A filter that leaves its input.
class LazyFilter extends php_user_filter
{
    public function filter($in, $out, &$consumed, bool $closing): int
    {
        return PSFS_PASS_ON;
    }
}
stream_filter_register('lazy', 'LazyFilter');
$stream = make_memory_stream('ignored');
stream_filter_append($stream, 'lazy', STREAM_FILTER_READ);
echo 'lazy: ', json_encode(fread($stream, 10)), "\n";
fclose($stream);

// A filter that refuses to be made, a missing class, and the base class.
class RefuseFilter extends php_user_filter
{
    public function onCreate(): bool
    {
        echo "refusing {$this->filtername}\n";
        return false;
    }
}
stream_filter_register('refuse', 'RefuseFilter');
stream_filter_register('missing.class', 'NoSuchFilterClass');
stream_filter_register('base.filter', 'php_user_filter');
$stream = make_memory_stream('data');
var_dump(stream_filter_append($stream, 'refuse'));
var_dump(stream_filter_append($stream, 'missing.class'));
var_dump(stream_filter_append($stream, 'base.filter', STREAM_FILTER_READ));
var_dump(fread($stream, 10));
fclose($stream);

// A filter that throws.
class ThrowFilter extends php_user_filter
{
    public function filter($in, $out, &$consumed, bool $closing): int
    {
        throw new RuntimeException('filter failed');
    }
}
stream_filter_register('throw', 'ThrowFilter');
$stream = make_memory_stream('data');
stream_filter_append($stream, 'throw', STREAM_FILTER_READ);
try {
    var_dump(fread($stream, 10));
} catch (RuntimeException $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}
fclose($stream);

// The bucket functions on their own.
$stream = fopen('php://memory', 'r');
$bucket = stream_bucket_new($stream, 'payload');
echo 'bucket: ', json_encode([get_class($bucket), $bucket->data, $bucket->datalen, $bucket->dataLength]), "\n";
var_dump($bucket->bucket);
try {
    stream_bucket_make_writeable($stream);
} catch (TypeError $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}
fclose($stream);

// php://filter.
$path = tempnam(sys_get_temp_dir(), 'flt');
file_put_contents($path, "Some Text\n");
echo 'read=: ', file_get_contents("php://filter/read=string.toupper|string.rot13/resource=$path");
echo 'plain: ', file_get_contents("php://filter/string.tolower/resource=$path");
echo 'encoded: ', file_get_contents('php://filter/read=convert.base64-encode/resource=data:,hi%20there'), "\n";
echo 'url names: ', file_get_contents("php://filter/read=string%2Etoupper/resource=$path");
file_put_contents("php://filter/write=string.rot13/resource=$path", "written through\n");
echo 'write=: ', file_get_contents($path);
$stream = fopen("php://filter/string.toupper/resource=$path", 'r+');
$meta = stream_get_meta_data($stream);
echo 'meta: ', json_encode([$meta['wrapper_type'], $meta['stream_type'], $meta['mode'], $meta['uri'] === "php://filter/string.toupper/resource=$path"]), "\n";
fclose($stream);
echo 'unknown: ', json_encode(file_get_contents("php://filter/read=no.such/resource=$path")), "\n";
var_dump(@fopen('php://filter/read=string.toupper/resource=/no/such/file', 'r'));
var_dump(fopen('php://filter/read=string.toupper/resource=/no/such/file', 'r'));
try {
    fopen('php://filter/read=string.toupper', 'r');
} catch (Error $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}
file_put_contents($path, "<?php return 'included ' . strlen('abc');");
var_dump(include "php://filter/read=string.rot13|string.rot13/resource=$path");
unlink($path);

// A stream with filters freed without fclose() flushes them.
$stream = fopen('php://output', 'w');
stream_filter_append($stream, 'trace.freed', STREAM_FILTER_WRITE);
stream_filter_append($stream, 'convert.base64-encode', STREAM_FILTER_WRITE);
fwrite($stream, 'freed stream');
echo "\nbefore unset\n";
unset($stream);
echo "\nafter unset\n";
echo json_encode(TraceFilter::$log, JSON_PRETTY_PRINT), "\n";
TraceFilter::$log = [];

// A filter's exception while a freed stream flushes.
class ThrowAtCloseFilter extends php_user_filter
{
    public function filter($in, $out, &$consumed, bool $closing): int
    {
        if ($closing) {
            throw new LogicException('thrown while closing');
        }
        return PSFS_PASS_ON;
    }
}
stream_filter_register('throw.close', 'ThrowAtCloseFilter');
function free_stream(): void
{
    $stream = fopen('php://memory', 'w');
    stream_filter_append($stream, 'throw.close', STREAM_FILTER_WRITE);
}
try {
    free_stream();
} catch (LogicException $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), ' at line ', $exception->getLine(), "\n";
}

// No filter list at all, only the resource (php-src's GH-15155).
var_dump(file_get_contents('php://filter/resource=data://text/plain,no filters'));
var_dump(file_get_contents('php://filter//resource=data://text/plain,empty part'));

// And one still open when the script ends.
$open_stream = fopen('php://output', 'w');
stream_filter_append($open_stream, 'convert.base64-encode', STREAM_FILTER_WRITE);
fwrite($open_stream, 'still open at the end!');
echo "\nend of script\n";
