<?php
// Built-in functions whose result size comes from their arguments stop at
// memory_limit before allocating (range() here), and the error is a fatal
// error PHP code can't catch: no catch and no finally runs.
require __DIR__ . '/shutdown_report.inc';
ini_set('memory_limit', '16M');
try {
    echo "small range: ", count(range(1, 10)), "\n";
    $huge_items = range(1, 50 * 1024 * 1024);
    echo "not reached\n";
} catch (Throwable $caught_error) {
    echo "not caught: ", get_class($caught_error), "\n";
} finally {
    echo "finally does not run after a fatal error\n";
}
