<?php
// Save handlers: SessionHandler wrapping the files handler, user handler
// objects (with validateId(), updateTimestamp() and create_sid()), the
// deprecated callables form, handlers that fail or throw, and the
// session written at the request's end, after an uncaught exception.

// No garbage collection by chance (1 in 100 by default): the output
// must be the same on every run.
ini_set('session.gc_probability', '0');

function showResult(callable $sessionCall): void
{
    try {
        var_dump($sessionCall());
    } catch (Throwable $caughtError) {
        echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
    }
}

class LoggingHandler extends SessionHandler
{
    public function open(string $path, string $name): bool
    {
        echo "open $name\n";
        return parent::open($path, $name);
    }

    public function close(): bool
    {
        echo "close\n";
        return parent::close();
    }

    public function read(string $id): string|false
    {
        echo "read\n";
        return parent::read($id);
    }

    public function write(string $id, string $data): bool
    {
        echo "write $data\n";
        return parent::write($id, $data);
    }

    public function destroy(string $id): bool
    {
        echo "destroy\n";
        return parent::destroy($id);
    }

    public function gc(int $max_lifetime): int|false
    {
        echo "gc\n";
        return parent::gc($max_lifetime);
    }
}

class MemoryHandler implements SessionHandlerInterface, SessionUpdateTimestampHandlerInterface, SessionIdInterface
{
    public array $dataMap = [];
    public int $idCount = 0;
    public mixed $writeResult = true;

    public function open(string $path, string $name): bool
    {
        echo "memory open\n";
        return true;
    }

    public function close(): bool
    {
        echo "memory close\n";
        return true;
    }

    public function read(string $id): string|false
    {
        echo "memory read $id\n";
        return $this->dataMap[$id] ?? '';
    }

    public function write(string $id, string $data): bool
    {
        echo "memory write $id $data\n";
        $this->dataMap[$id] = $data;
        return $this->writeResult;
    }

    public function destroy(string $id): bool
    {
        echo "memory destroy $id\n";
        unset($this->dataMap[$id]);
        return true;
    }

    public function gc(int $max_lifetime): int|false
    {
        return 0;
    }

    public function create_sid(): string
    {
        return 'memory-id-' . ++$this->idCount;
    }

    public function validateId(string $id): bool
    {
        echo "memory validate $id\n";
        return isset($this->dataMap[$id]);
    }

    public function updateTimestamp(string $id, string $data): bool
    {
        echo "memory update $id\n";
        return true;
    }
}

ob_start();
$saveDir = sys_get_temp_dir() . '/nphp_session_handler';
@mkdir($saveDir);
session_save_path($saveDir);

// SessionHandler outside of a session.
$plainHandler = new SessionHandler();
showResult(fn () => $plainHandler->open($saveDir, 'NAME'));
showResult(fn () => $plainHandler->create_sid());

// SessionHandler wraps the files handler.
var_dump(session_set_save_handler(new LoggingHandler()), ini_get('session.save_handler'));
var_dump(session_module_name());
session_start();
$_SESSION['key'] = 'value';
$firstId = session_id();
session_write_close();
session_id($firstId);
session_start();
var_dump($_SESSION, session_gc() >= 0);
showResult(fn () => strlen($plainHandler->create_sid()));
var_dump(session_regenerate_id(true), session_id() !== $firstId);
session_destroy();

// A handler that wasn't opened warns.
session_start();
showResult(fn () => $plainHandler->read('x'));
session_write_close();

// A user handler object.
$memoryHandler = new MemoryHandler();
var_dump(session_set_save_handler($memoryHandler, false));
session_id('');
session_start();
var_dump(session_id());
$_SESSION['count'] = 1;
session_write_close();
// lazy_write: unchanged data only updates the timestamp.
session_id('memory-id-1');
session_start();
session_write_close();
// use_strict_mode: an unknown id is replaced.
ini_set('session.use_strict_mode', 1);
session_id('unknown');
session_start();
var_dump(session_id(), session_create_id('p-'));
var_dump(session_regenerate_id());
session_abort();
ini_set('session.use_strict_mode', 0);

// Handlers that fail.
$memoryHandler->writeResult = false;
session_start();
$_SESSION['changed'] = true;
var_dump(session_write_close());
$memoryHandler->writeResult = 1;
session_start();
$_SESSION['changed'] = 2;
showResult(fn () => session_write_close());
$memoryHandler->writeResult = true;

// The deprecated callables form.
function openCallback($path, $name)
{
    echo "callback open\n";
    return true;
}

function closeCallback()
{
    echo "callback close\n";
    return true;
}

function readCallback($id)
{
    echo "callback read\n";
    return 'stored|i:1;';
}

function writeCallback($id, $data)
{
    echo "callback write $data\n";
    return false;
}

function destroyCallback($id)
{
    return true;
}

function collectCallback($maxLifetime)
{
    return 0;
}

showResult(fn () => session_set_save_handler('openCallback', 'closeCallback', 'readCallback', 'writeCallback', 'destroyCallback', 'missing'));
showResult(fn () => session_set_save_handler('openCallback', 'closeCallback', 'readCallback'));
showResult(fn () => session_set_save_handler('openCallback', 'closeCallback', 'readCallback', 'writeCallback', 'destroyCallback', 'collectCallback', 'missing'));
showResult(fn () => session_set_save_handler('openCallback'));
showResult(fn () => session_set_save_handler(new stdClass()));
var_dump(session_set_save_handler('openCallback', 'closeCallback', 'readCallback', 'writeCallback', 'destroyCallback', 'collectCallback'));
var_dump(ini_get('session.save_handler'));
showResult(fn () => ini_set('session.save_handler', 'user'));

session_id('fixed-id');
var_dump(session_start(), $_SESSION);
$_SESSION['more'] = 2;
showResult(fn () => session_set_save_handler($memoryHandler));
register_shutdown_function(function () {
    echo "shutdown function\n";
    var_dump(session_status());
});

ob_end_flush();
$saveDir = sys_get_temp_dir() . '/nphp_session_handler';
foreach (glob("$saveDir/sess_*") as $sessionFile) {
    unlink($sessionFile);
}
rmdir($saveDir);
throw new RuntimeException('the session is still written');
