<?php
// Streams: php://memory and php://temp, files, php://output, directory
// handles and stream contexts.
function t($label, $callback) { try { $result = $callback(); echo $label, ': ', var_export($result, true), "\n"; } catch (Throwable $e) { echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n"; } }
function meta($stream) { $meta = stream_get_meta_data($stream); unset($meta['uri']); return $meta; }

$memory = fopen('php://memory', 'w+');
t('memory write', fn () => [fwrite($memory, "first line\nsecond line\nthird"), ftell($memory), feof($memory), fwrite($memory, 'abc', 2), fwrite($memory, 'x', 0), fwrite($memory, ''), fputs($memory, "!\n")]);
t('memory read', fn () => [rewind($memory), fgets($memory), fgets($memory, 4), fgetc($memory), fread($memory, 5), ftell($memory), stream_get_line($memory, 100, "d"), fgets($memory), fgets($memory), feof($memory), fgetc($memory), fread($memory, 10)]);
t('memory seek', fn () => [fseek($memory, 6), fread($memory, 4), fseek($memory, -5, SEEK_END), fread($memory, 100), fseek($memory, 2, SEEK_CUR), ftell($memory), fseek($memory, -1), ftell($memory), fseek($memory, 100), ftell($memory), fread($memory, 1), feof($memory)]);
t('memory get contents', fn () => [stream_get_contents($memory, -1, 0), stream_get_contents($memory, 5, 6), stream_get_contents($memory), stream_get_contents($memory, 3, 1), stream_get_contents($memory, 0)]);
t('memory truncate', fn () => [ftruncate($memory, 5), ftell($memory), rewind($memory), stream_get_contents($memory), ftruncate($memory, 8), bin2hex(stream_get_contents($memory, -1, 0))]);
t('memory stat', fn () => array_slice(fstat($memory), 13));
t('memory meta', fn () => [meta($memory), stream_get_meta_data($memory)['uri']]);
t('memory misc', fn () => [fflush($memory), flock($memory, LOCK_SH), stream_supports_lock($memory), stream_is_local($memory), stream_isatty($memory), stream_set_blocking($memory, false), stream_set_chunk_size($memory, 100), stream_set_chunk_size($memory, 8192), stream_set_write_buffer($memory, 0), stream_set_timeout($memory, 1), fsync($memory)]);
$readOnly = fopen('php://memory', 'r');
t('read-only memory', fn () => [fwrite($readOnly, 'x'), ftruncate($readOnly, 1), meta($readOnly)['mode'], fread($readOnly, 1), feof($readOnly)]);
$append = fopen('php://memory', 'a');
t('append memory', fn () => [fwrite($append, 'ab'), rewind($append), fwrite($append, 'cd'), rewind($append), fread($append, 10), meta($append)['mode']]);
$temp = fopen('php://temp/maxmemory:10', 'r+');
t('temp', fn () => [fwrite($temp, str_repeat('z', 20)), rewind($temp), strlen(stream_get_contents($temp)), meta($temp), fstat($temp)['size']]);
t('temp limit', fn () => fopen('php://temp/maxmemory:-1', 'r'));
t('bad php url', fn () => @fopen('php://nothing', 'r'));
fopen('php://nothing', 'r');
t('input', function () { $input = fopen('php://input', 'r'); return [fread($input, 10), feof($input), fwrite($input, 'x'), fflush($input), meta($input)]; });
ob_start();
$output = fopen('php://output', 'w');
fwrite($output, "into the buffer\n");
fprintf($output, "%s=%d\n", 'n', 42);
vfprintf($output, "%2\$s %1\$s\n", ['a', 'b']);
$captured = ob_get_clean();
t('output', fn () => [$captured, meta($output), ftell($output), fread($output, 1), fseek($output, 0), ftell($output)]);
t('stdout meta', fn () => [meta(STDOUT)['mode'], meta(STDIN)['stream_type'], stream_get_meta_data(STDERR)['uri']]);
t('copy', function () use ($memory) {
    $target = fopen('php://memory', 'w+');
    return [rewind($memory), stream_copy_to_stream($memory, $target, 3), stream_copy_to_stream($memory, $target, null, 1), rewind($target), stream_get_contents($target), stream_copy_to_stream($memory, $target)];
});
t('data url', fn () => [file_get_contents('data://text/plain;base64,SGVsbG8gd29ybGQ='), file_get_contents('data:text/plain,a%20b'), file('data://text/plain,one%0Atwo'), file_get_contents('data:,plain')]);
t('data meta', fn () => [meta(fopen('data://text/plain;charset=utf-8;base64,SGk=', 'r')), meta(fopen('data:,x', 'rb'))]);
t('data errors', fn () => [@file_get_contents('data:text'), @file_get_contents('data:text,'), @file_get_contents('data:;foo,x'), @file_get_contents('data:text/plain;foo,x')]);

$directory = sys_get_temp_dir() . '/nphp-stream-test-' . getmypid();
@mkdir($directory);
chdir($directory);
$path = "$directory/file.txt";
$file = fopen($path, 'w+');
t('file write', fn () => [fwrite($file, "alpha\nbeta\ngamma\n"), ftell($file), rewind($file), fgets($file), ftell($file), fwrite($file, 'BETA'), ftell($file), rewind($file), fread($file, 100), feof($file), fread($file, 1), feof($file)]);
t('file buffered', fn () => [rewind($file), fgets($file), meta($file)['unread_bytes'], fseek($file, 2, SEEK_CUR), fgets($file), fseek($file, 0, SEEK_END), ftell($file), fstat($file)['size']]);
t('file meta', fn () => [meta($file), stream_get_meta_data($file)['uri'] === $path]);
t('file lock', fn () => [flock($file, LOCK_EX), flock($file, LOCK_UN), flock($file, LOCK_SH | LOCK_NB, $wouldBlock), $wouldBlock, stream_supports_lock($file), fflush($file), fsync($file), fdatasync($file), stream_set_blocking($file, true)]);
t('file truncate', fn () => [ftruncate($file, 3), rewind($file), fread($file, 10), ftruncate($file, -1)]);
fclose($file);
t('closed', fn () => [is_resource($file), get_resource_type($file)]);
t('closed read', fn () => fread($file, 1));
t('closed close', fn () => fclose($file));
t('append file', function () use ($path) { $handle = fopen($path, 'a+'); return [ftell($handle), fwrite($handle, '+'), ftell($handle), rewind($handle), fread($handle, 10), fclose($handle)]; });
t('read-only file', function () use ($path) { $handle = fopen($path, 'r'); return [fwrite($handle, 'x'), fread($handle, 2), ftruncate($handle, 0)]; });
t('exclusive', fn () => [@fopen($path, 'x'), is_resource($created = fopen("$directory/new.txt", 'x+')), fwrite($created, 'new'), file_get_contents("$directory/new.txt")]);
t('create keep', function () use ($path) { $handle = fopen($path, 'c+'); return [fread($handle, 3), fwrite($handle, 'Z'), rewind($handle), fread($handle, 10)]; });
t('missing', fn () => fopen("missing/x.txt", 'r'));
t('bad mode', fn () => fopen('file.txt', 'z'));
t('empty path', fn () => fopen('', 'r'));
t('nul path', fn () => fopen("a\0b", 'r'));
t('file url', fn () => [file_get_contents("file://$path"), file_put_contents("file://$directory/url.txt", ['u', 'rl']), file_get_contents("$directory/url.txt"), readfile("file://$directory/url.txt")]);
t('directory fopen', function () use ($directory) { $handle = fopen($directory, 'r'); return [is_resource($handle), fread($handle, 10)]; });
t('put stream', function () use ($directory) { $source = fopen('php://memory', 'w+'); fwrite($source, 'from a stream'); rewind($source); return [file_put_contents("$directory/stream.txt", $source), file_get_contents("$directory/stream.txt")]; });
t('include path', function () use ($directory) { set_include_path($directory); $handle = fopen('file.txt', 'r', true); return [fread($handle, 3), stream_resolve_include_path('file.txt') === "$directory/file.txt", stream_resolve_include_path('nope.txt')]; });

$handle = opendir($directory);
$names = [];
while (($name = readdir($handle)) !== false) { $names[] = $name; }
sort($names);
t('readdir', fn () => [$names, rewinddir($handle), readdir($handle) !== false, meta($handle)]);
t('fclose dir', fn () => fclose($handle));
closedir($handle);
t('readdir closed', fn () => readdir($handle));
t('readdir file', fn () => readdir(fopen('php://memory', 'r')));
t('opendir missing', fn () => opendir("missing"));
$dir = dir($directory);
$names = [];
while (($name = $dir->read()) !== false) { $names[] = $name; }
sort($names);
t('dir', fn () => [get_class($dir), $dir->path === $directory, is_resource($dir->handle), $names, $dir->rewind(), $dir->read() !== false]);
$dir->close();
t('dir closed', fn () => $dir->read());
t('default dir', function () use ($directory) { $handle = opendir($directory); $first = readdir(); closedir(); return [is_string($first), is_resource($handle)]; });
t('no default dir', fn () => readdir());

$context = stream_context_create(['http' => ['method' => 'POST', 'header' => 'X: 1']], ['options' => ['ftp' => ['overwrite' => true]]]);
t('context', fn () => [get_resource_type($context), stream_context_get_options($context), stream_context_get_params($context)]);
t('context set', fn () => [stream_context_set_option($context, 'http', 'timeout', 5), stream_context_set_options($context, ['ssl' => ['verify_peer' => false]]), stream_context_get_options($context)]);
t('context set two', fn () => stream_context_set_option($context, ['http' => ['method' => 'PUT']]));
t('context errors', fn () => stream_context_set_option($context, 'http', null, 1));
t('context bad form', fn () => stream_context_create(['http' => 'x']));
t('context of stream', fn () => [stream_context_get_options(fopen('php://memory', 'r', false, $context)), stream_context_get_options(fopen('php://memory', 'r'))]);
t('context not context', fn () => fopen('php://memory', 'r', false, fopen('php://memory', 'r')));
t('default context', fn () => [get_resource_type(stream_context_get_default()), stream_context_get_options(stream_context_set_default(['http' => ['user_agent' => 'nphp']])), stream_context_get_options(stream_context_get_default())]);
t('params', fn () => [stream_context_set_params($context, ['notification' => 'strlen']), stream_context_get_params($context)['notification']]);
t('wrappers', fn () => [in_array('php', stream_get_wrappers()), in_array('file', stream_get_wrappers())]);
t('is_local', fn () => [stream_is_local('/tmp'), stream_is_local('php://memory'), stream_is_local('http://example.com')]);
t('errors', fn () => fread($memory, 0));
t('errors fgets', fn () => fgets($memory, 0));
t('errors type', fn () => fread('x', 1));
t('errors context type', fn () => fread($context, 1));
t('errors flock', fn () => flock($memory, 0));
t('errors chunk', fn () => stream_set_chunk_size($memory, 0));
t('errors truncate', fn () => ftruncate(fopen('php://output', 'w'), 1));
t('errors get_line', fn () => stream_get_line($memory, -1));
t('errors get_contents', fn () => stream_get_contents($memory, -2));

array_map('unlink', glob("$directory/*"));
chdir('/');
rmdir($directory);
echo "done\n";
