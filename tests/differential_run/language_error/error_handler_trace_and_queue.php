<?php
// An error handler's stack trace shows the built-in function that raised
// the error (`trigger_error()`, below the handler, which has no file);
// every warning of one operation goes to the handler, not only the first
// (PHPUnit's error handler sorts issues by these frames).

final class TraceHandler
{
    public function __invoke(int $errorNumber, string $errorText, string $errorFile, int $errorLine): bool
    {
        echo "handled $errorNumber: $errorText\n";
        foreach (debug_backtrace(DEBUG_BACKTRACE_IGNORE_ARGS) as $frameIndex => $traceFrame) {
            echo '  #', $frameIndex, ' ', basename($traceFrame['file'] ?? '-'), ':', $traceFrame['line'] ?? '-', ' ',
                $traceFrame['class'] ?? '', $traceFrame['type'] ?? '', $traceFrame['function'] ?? '', "\n";
        }
        return true;
    }
}

set_error_handler(new TraceHandler());

function trigger_from_function(): void
{
    @trigger_error('deprecated thing', E_USER_DEPRECATED);
}

final class CallerClass
{
    public function callIt(): void
    {
        trigger_from_function();
    }
}

(new CallerClass())->callIt();
$undefinedValue = $missingVariable;
trigger_error('direct', E_USER_WARNING);
user_error('through the alias');
function call_through_callback(): void
{
    call_user_func('trigger_error', 'through call_user_func', E_USER_NOTICE);
}
call_through_callback();
function read_missing_file(): void
{
    file_get_contents('/nonexistent/missing-file');
}
read_missing_file();

$anonymousObject = new class {
    public static $staticValue = 'b';
};
var_dump($anonymousObject->staticValue);
var_dump(@$firstMissing . $secondMissing);
