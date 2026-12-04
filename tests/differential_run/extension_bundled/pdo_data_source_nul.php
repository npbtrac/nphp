<?php
// PDO keeps the driver's part of the data source name as a C string
// (php-src's pestrdup()), so it ends at the first NUL byte: whatever
// follows, a later host= or a file name, is never read.
$memory_handle = new PDO("sqlite::memory:\0/no/such/folder/file.db");
var_dump($memory_handle->query('SELECT 1 + 1')->fetchColumn());
$memory_handle->exec('CREATE TABLE note_item (note_text TEXT)');
$memory_handle->exec("INSERT INTO note_item VALUES ('kept')");
var_dump($memory_handle->query('SELECT note_text FROM note_item')->fetchColumn());

$file_path = sys_get_temp_dir() . '/nphp_pdo_nul_' . getmypid() . '.db';
$file_handle = new PDO("sqlite:$file_path\0.ignored");
$file_handle->exec('CREATE TABLE note_item (note_text TEXT)');
var_dump(file_exists($file_path), file_exists("$file_path.ignored"));
unset($file_handle);
unlink($file_path);

try {
    new PDO("sqlite:\0:memory:");
    echo "opened an empty name\n";
} catch (PDOException $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}

// A later host= after the NUL byte is never read: the host stays "-",
// which can't be resolved, and no connection to 127.0.0.1 is tried.
try {
    new PDO("mysql:host=-\0;dbname=none;host=127.0.0.1;port=9;", 'nobody', 'secret');
    echo "connected\n";
} catch (PDOException $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}
