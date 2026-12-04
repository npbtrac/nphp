<?php
// debug_backtrace() and debug_print_backtrace(): the calls on the stack,
// with their options and limit.
class TraceMaker
{
    public function makeTrace($firstArgument)
    {
        return runInner($firstArgument, 'two');
    }

    public static function makeStaticTrace()
    {
        return debug_backtrace();
    }
}

function runInner($innerValue, $otherValue)
{
    var_dump(count(debug_backtrace(0, 1)));
    debug_print_backtrace();
    debug_print_backtrace(DEBUG_BACKTRACE_IGNORE_ARGS);
    return [
        debug_backtrace(),
        debug_backtrace(DEBUG_BACKTRACE_IGNORE_ARGS),
        debug_backtrace(0),
        debug_backtrace(DEBUG_BACKTRACE_PROVIDE_OBJECT | DEBUG_BACKTRACE_IGNORE_ARGS, 1),
    ];
}

var_dump(debug_backtrace());
$traceMaker = new TraceMaker();
var_dump($traceMaker->makeTrace(1));
var_dump(TraceMaker::makeStaticTrace());
var_dump(array_map(fn ($mappedValue) => debug_backtrace(), [1]));
