<?php
// User stream wrappers: stream_wrapper_register() and the methods each
// stream and path function calls, include through a wrapper, a class
// that takes over file://, and the errors.
function t($label, $callback) { try { $result = $callback(); echo $label, ': ', json_encode($result), "\n"; } catch (Throwable $e) { echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n"; } }

class MemoryWrapper
{
    public $context;
    public static array $files = [];
    public static array $calls = [];
    private string $name = '';
    private int $position = 0;
    private array $entries = [];

    private static function log(string $call): void { self::$calls[] = $call; }

    public function stream_open($path, $mode, $options, &$openedPath)
    {
        self::log("open $path $mode $options " . get_resource_type($this->context ?? STDIN));
        $this->name = (string) parse_url($path, PHP_URL_HOST) . (string) parse_url($path, PHP_URL_PATH);
        if (str_contains($this->name, 'missing') && $mode[0] === 'r') {
            return false;
        }
        if ($mode[0] === 'w' || !isset(self::$files[$this->name])) {
            self::$files[$this->name] = '';
        }
        $this->position = $mode[0] === 'a' ? strlen(self::$files[$this->name]) : 0;
        if ($options & 0x80) {
            $openedPath = "mem://opened/$this->name";
        }
        return true;
    }
    public function stream_read($count)
    {
        self::log("read $count");
        if (str_contains($this->name, 'throw')) {
            throw new RuntimeException('read failed');
        }
        $chunk = substr(self::$files[$this->name], $this->position, $count);
        $this->position += strlen($chunk);
        return $chunk;
    }
    public function stream_write($data)
    {
        self::log('write ' . strlen($data));
        $file = &self::$files[$this->name];
        $file = substr($file, 0, $this->position) . $data . substr($file, $this->position + strlen($data));
        $this->position += strlen($data);
        return strlen($data);
    }
    public function stream_eof() { return $this->position >= strlen(self::$files[$this->name]); }
    public function stream_tell() { return $this->position; }
    public function stream_seek($offset, $whence)
    {
        self::log("seek $offset $whence");
        $target = match ($whence) { SEEK_SET => $offset, SEEK_CUR => $this->position + $offset, SEEK_END => strlen(self::$files[$this->name]) + $offset };
        if ($target < 0) {
            return false;
        }
        $this->position = $target;
        return true;
    }
    public function stream_flush() { self::log('flush'); return true; }
    public function stream_close() { self::log("close $this->name"); }
    public function stream_stat() { return ['size' => strlen(self::$files[$this->name]), 'mode' => 0100644]; }
    public function stream_truncate($size) { self::$files[$this->name] = str_pad(substr(self::$files[$this->name], 0, $size), $size, "\0"); return true; }
    public function stream_lock($operation) { self::log("lock $operation"); return $operation !== (LOCK_EX | LOCK_NB); }
    public function stream_set_option($option, $value, $extra) { self::log("option $option $value " . var_export($extra, true)); return $option === STREAM_OPTION_READ_TIMEOUT; }
    public function url_stat($path, $flags)
    {
        self::log("stat $path $flags");
        $name = (string) parse_url($path, PHP_URL_HOST) . (string) parse_url($path, PHP_URL_PATH);
        if ($name === 'dir') {
            return ['mode' => 040755, 'uid' => 1, 'gid' => 1];
        }
        return isset(self::$files[$name]) ? ['size' => strlen(self::$files[$name]), 'mode' => 0100644, 'uid' => 54321, 'gid' => 54321] : false;
    }
    public function unlink($path) { self::log("unlink $path"); unset(self::$files[parse_url($path, PHP_URL_HOST)]); return true; }
    public function rename($from, $to) { self::log("rename $from $to"); return true; }
    public function mkdir($path, $mode, $options) { self::log("mkdir $path " . decoct($mode) . " $options"); return true; }
    public function rmdir($path, $options) { self::log("rmdir $path $options"); return false; }
    public function stream_metadata($path, $option, $value) { self::log("metadata $path $option " . json_encode($value)); return true; }
    public function dir_opendir($path, $options) { self::log("opendir $path $options"); $this->entries = array_keys(self::$files); return true; }
    public function dir_readdir() { return array_shift($this->entries) ?? false; }
    public function dir_rewinddir() { self::log('rewinddir'); $this->entries = array_keys(self::$files); return true; }
    public function dir_closedir() { self::log('closedir'); }
}
function calls() { $calls = MemoryWrapper::$calls; MemoryWrapper::$calls = []; return $calls; }

t('register', fn () => [stream_wrapper_register('mem', 'MemoryWrapper'), in_array('mem', stream_get_wrappers()), array_slice(stream_get_wrappers(), -1)]);
t('register again', fn () => stream_wrapper_register('mem', 'MemoryWrapper'));
t('register bad name', fn () => stream_wrapper_register('bad name', 'MemoryWrapper'));
t('register missing class', fn () => stream_wrapper_register('other', 'NoSuchClass'));
t('factory resource', fn () => array_values(array_filter(array_map('get_resource_type', get_resources()), fn ($type) => $type === 'stream factory')));

$stream = fopen('mem://first', 'w+');
t('write', fn () => [fwrite($stream, "alpha\nbeta\ngamma\n"), ftell($stream), fflush($stream), calls()]);
t('read', fn () => [rewind($stream), fgets($stream), fread($stream, 4), ftell($stream), feof($stream), stream_get_contents($stream), feof($stream), calls()]);
t('seek', fn () => [fseek($stream, -6, SEEK_END), fread($stream, 5), fseek($stream, -100), calls()]);
t('stat', fn () => [fstat($stream)['size'], ftruncate($stream, 3), fstat($stream)['size'], flock($stream, LOCK_SH), flock($stream, LOCK_EX | LOCK_NB, $wouldBlock), stream_supports_lock($stream), calls()]);
t('options', fn () => [stream_set_blocking($stream, false), stream_set_timeout($stream, 2, 500), stream_set_write_buffer($stream, 0), stream_set_read_buffer($stream, 1024), calls()]);
t('meta', function () use ($stream) { $meta = stream_get_meta_data($stream); return [$meta['wrapper_type'], $meta['stream_type'], $meta['mode'], $meta['uri'], get_class($meta['wrapper_data']), stream_is_local($stream)]; });
fclose($stream);
t('close', fn () => calls());
t('whole file', fn () => [file_put_contents('mem://second', 'hello'), file_get_contents('mem://second'), file('mem://first'), copy('mem://second', 'mem://third'), MemoryWrapper::$files['third'], calls()]);
t('context', fn () => [file_get_contents('mem://second', false, stream_context_create(['mem' => ['x' => 1]])), calls()]);
t('missing', fn () => [@fopen('mem://missing', 'r'), calls()]);
fopen('mem://missing', 'r');

t('stat functions', fn () => [file_exists('mem://second'), is_file('mem://second'), filesize('mem://second'), is_dir('mem://dir'), is_readable('mem://second'), file_exists('mem://nope'), calls()]);
t('stat cache', fn () => [clearstatcache(), filesize('mem://second'), filemtime('mem://second'), calls()]);
t('stat failure', fn () => [@filesize('mem://nope'), calls()]);
filesize('mem://nope2');
t('path functions', fn () => [unlink('mem://third'), rename('mem://first', 'mem://renamed'), mkdir('mem://made', 0700, true), rmdir('mem://made'), touch('mem://second'), touch('mem://second', 100, 200), chmod('mem://second', 0644), chown('mem://second', 'root'), chgrp('mem://second', 0), calls()]);
t('rename across', fn () => rename('mem://first', '/tmp/x'));
t('directory', function () { $handle = opendir('mem://'); $names = []; while (($name = readdir($handle)) !== false) { $names[] = $name; } rewinddir($handle); $again = readdir($handle); closedir($handle); return [$names, $again, scandir('mem://'), calls()]; });

MemoryWrapper::$files['code.php'] = '<?php return "included " . basename(__FILE__);';
t('include', fn () => [include 'mem://code.php', calls()]);
t('include once', fn () => [include_once 'mem://code.php', include_once 'mem://code.php', calls()]);
t('include missing', fn () => [@include 'mem://missing.php', calls()]);

MemoryWrapper::$files['throw'] = 'data';
t('throwing read', function () { $stream = fopen('mem://throw', 'r'); try { return fread($stream, 10); } finally { fclose($stream); } });
t('calls after throw', fn () => calls());

class SelfReader
{
    public $context;
    public static $stream;
    private $done = false;
    public function stream_open($path, $mode, $options, &$openedPath) { return true; }
    public function stream_read($count) { if ($this->done) { return ''; } $this->done = true; $inner = @fread(self::$stream, 1); $closed = @fclose(self::$stream); return 'outer:' . var_export($inner, true) . ':' . var_export($closed, true); }
    public function stream_eof() { return $this->done; }
}
stream_wrapper_register('self', 'SelfReader');
SelfReader::$stream = fopen('self://x', 'r');
t('reentrant', fn () => [fread(SelfReader::$stream, 100), is_resource(SelfReader::$stream)]);

class Minimal { public $context; public function stream_open($path, $mode, $options, &$openedPath) { return true; } }
stream_wrapper_register('minimal', 'Minimal');
$minimal = fopen('minimal://x', 'r+');
t('minimal read', fn () => fread($minimal, 10));
t('minimal write', fn () => fwrite($minimal, 'x'));
t('minimal seek', fn () => fseek($minimal, 10));
t('minimal stat', fn () => [fstat($minimal), ftruncate($minimal, 1)]);
t('minimal flush', fn () => fflush($minimal));
t('minimal path', fn () => [unlink('minimal://x'), file_exists('minimal://x')]);
t('minimal dir', fn () => opendir('minimal://x'));

class NoContext { public function stream_open($path, $mode, $options, &$openedPath) { return true; } public function stream_eof() { return true; } public function stream_read($count) { return ''; } }
stream_wrapper_register('nocontext', 'NoContext');
t('dynamic context', fn () => is_resource(fopen('nocontext://x', 'r')));

t('spl file object', function () { MemoryWrapper::$files['lines'] = "one\ntwo\n"; $lines = []; foreach (new SplFileObject('mem://lines') as $line) { $lines[] = $line; } calls(); return $lines; });

class FileOverride
{
    public $context;
    private $handle;
    public static array $seen = [];
    public function stream_open($path, $mode, $options, &$openedPath)
    {
        self::$seen[] = basename($path) . " $mode";
        stream_wrapper_restore('file');
        $this->handle = fopen($path, $mode);
        stream_wrapper_unregister('file');
        stream_wrapper_register('file', self::class);
        return $this->handle !== false;
    }
    public function stream_read($count) { return str_replace('ORIGINAL', 'REWRITE!', fread($this->handle, $count)); }
    public function stream_eof() { return feof($this->handle); }
    public function stream_stat() { return fstat($this->handle); }
    public function stream_set_option($option, $value, $extra) { return false; }
    public function url_stat($path, $flags) { stream_wrapper_restore('file'); $stat = @stat($path); stream_wrapper_unregister('file'); stream_wrapper_register('file', self::class); return $stat; }
}
$directory = sys_get_temp_dir() . '/nphp-user-wrapper-' . getmypid();
@mkdir($directory);
file_put_contents("$directory/override.php", '<?php return "ORIGINAL";');
stream_wrapper_unregister('file');
stream_wrapper_register('file', 'FileOverride');
t('file override', fn () => [include "$directory/override.php", file_get_contents("$directory/override.php"), file_exists("$directory/override.php"), FileOverride::$seen]);
stream_wrapper_restore('file');
t('restored', fn () => [file_get_contents("$directory/override.php"), stream_wrapper_restore('file'), stream_wrapper_restore('nope')]);
t('unregister', fn () => [stream_wrapper_unregister('mem'), @file_get_contents('mem://second'), stream_wrapper_unregister('mem')]);
t('file disabled', function () use ($directory) { stream_wrapper_unregister('file'); $result = @file_get_contents("$directory/override.php"); stream_wrapper_restore('file'); return $result; });
unlink("$directory/override.php");
rmdir($directory);

// A stream freed without fclose() flushes (when written) and closes; the
// last opendir() handle closes when the script ends.
class Closing
{
    public $context;
    public function stream_open($path, $mode, $options, &$openedPath) { echo "open $path\n"; return true; }
    public function stream_write($data) { return strlen($data); }
    public function stream_flush() { echo "flush\n"; return true; }
    public function stream_close() { echo "close\n"; }
    public function dir_opendir($path, $options) { return true; }
    public function dir_readdir() { return false; }
    public function dir_closedir() { echo "closedir\n"; }
}
stream_wrapper_register('closing', 'Closing');
$first = fopen('closing://first', 'r');
unset($first);
echo "after unset\n";
$second = fopen('closing://second', 'w');
fwrite($second, 'x');
$second = null;
echo "after null\n";
(function () { $third = fopen('closing://third', 'r'); echo "in function\n"; })();
echo "after function\n";
$directory = opendir('closing://dir');
unset($directory);
echo "end\n";
