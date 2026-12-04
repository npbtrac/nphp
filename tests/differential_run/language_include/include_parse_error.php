<?php
// A syntax error in an included file is a ParseError that can be caught.
// Uncaught, it shows as "Parse error", without "Uncaught" or a trace, and
// error_get_last() sees it.
register_shutdown_function(function () {
    $last_error = error_get_last();
    echo "last: ", $last_error['type'], " ", $last_error['message'], " ",
        basename($last_error['file']), ":", $last_error['line'], "\n";
});
try {
    $strategy_value = require __DIR__ . '/included/syntax_error.inc';
} catch (Throwable $thrown_error) {
    echo get_class($thrown_error), ": ", $thrown_error->getMessage(), " ",
        basename($thrown_error->getFile()), ":", $thrown_error->getLine(), "\n";
}
try {
    throw new CompileError('compile');
} catch (Error $thrown_error) {
    echo "caught ", get_class($thrown_error), "\n";
}
function include_broken_file(): void
{
    include __DIR__ . '/included/syntax_error.inc';
}
include_broken_file();
echo "not reached\n";
