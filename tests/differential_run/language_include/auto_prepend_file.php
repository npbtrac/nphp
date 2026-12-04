<?php
// `-d auto_prepend_file=...` runs a file before the main script, sharing
// its global scope (PHPUnit forwards it to the child processes of tests
// run in isolation); a missing one is a fatal error "in Unknown".

function run_child_process(string $prependPath, string $scriptPath): void
{
    $childProcess = proc_open(
        [
            PHP_BINARY,
            '-n',
            '-d',
            'display_errors=1',
            '-d',
            'include_path=.',
            '-d',
            'auto_prepend_file=' . $prependPath,
            $scriptPath,
        ],
        [1 => ['pipe', 'w'], 2 => ['pipe', 'w']],
        $pipeItems,
        __DIR__,
    );
    $outputText = stream_get_contents($pipeItems[1]);
    $errorText = stream_get_contents($pipeItems[2]);
    fclose($pipeItems[1]);
    fclose($pipeItems[2]);
    echo str_replace(__DIR__, '<dir>', $outputText . $errorText);
    echo 'exit code ', proc_close($childProcess), "\n";
}

run_child_process(__DIR__ . '/included/prepend_setup.inc', __DIR__ . '/included/prepend_main.inc');
run_child_process('included/prepend_setup.inc', __DIR__ . '/included/prepend_main.inc');
run_child_process(__DIR__ . '/included/missing_prepend.inc', __DIR__ . '/included/prepend_main.inc');
