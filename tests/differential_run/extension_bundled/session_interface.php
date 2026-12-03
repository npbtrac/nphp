<?php
// The session extension's interfaces and constants, and session_status().
var_dump(extension_loaded("session"), interface_exists("SessionHandlerInterface"));
var_dump(PHP_SESSION_DISABLED, PHP_SESSION_NONE, PHP_SESSION_ACTIVE, session_status());
class MemorySessionHandler implements SessionHandlerInterface, SessionUpdateTimestampHandlerInterface
{
    private array $sessionMap = [];

    public function open(string $path, string $name): bool
    {
        return true;
    }

    public function close(): bool
    {
        return true;
    }

    public function read(string $id): string|false
    {
        return $this->sessionMap[$id] ?? "";
    }

    public function write(string $id, string $data): bool
    {
        $this->sessionMap[$id] = $data;
        return true;
    }

    public function destroy(string $id): bool
    {
        unset($this->sessionMap[$id]);
        return true;
    }

    public function gc(int $max_lifetime): int|false
    {
        return 0;
    }

    public function validateId(string $id): bool
    {
        return true;
    }

    public function updateTimestamp(string $id, string $data): bool
    {
        return true;
    }
}
$sessionHandler = new MemorySessionHandler();
$sessionHandler->write("first", "value");
var_dump($sessionHandler->read("first"), class_implements($sessionHandler));
var_dump(class_implements("SessionHandler"));
