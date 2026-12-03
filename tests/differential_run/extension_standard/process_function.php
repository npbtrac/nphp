<?php
// Running other programs: exec(), system(), passthru(), shell_exec(),
// the backtick operator, popen()/pclose(), proc_open() and its pipes,
// stream_select() on pipes, escapeshellarg()/escapeshellcmd().

echo "-- exec\n";
var_dump(exec('printf "a\nb  \n\n"', $output_lines, $result_code), $output_lines, $result_code);
$kept_lines = ['kept'];
var_dump(exec('echo one; echo two; exit 3', $kept_lines, $result_code), $kept_lines, $result_code);
var_dump(exec('printf "no newline  "'));
var_dump(exec('true', $empty_lines), $empty_lines);
$not_array = 'text';
exec('echo x', $not_array);
var_dump($not_array);
var_dump(exec('echo ' . str_repeat('x', 5000) . ' | wc -c'));

echo "-- system and passthru\n";
var_dump(system('printf "x\ny"; exit 4', $result_code), $result_code);
echo "\n";
var_dump(system('echo first; echo second'));
var_dump(passthru('printf "raw\0bytes\n"; exit 2', $result_code), $result_code);
var_dump(passthru('kill -9 $$', $result_code), $result_code);

echo "-- shell_exec and backticks\n";
var_dump(shell_exec('echo hello'), shell_exec('true'), shell_exec('printf ""'));
$greeting = 'hi there';
var_dump(`echo $greeting`);
var_dump(shell_exec('-x 2>&1'));

echo "-- argument errors\n";
foreach ([
    fn() => exec(''),
    fn() => system(''),
    fn() => passthru(''),
    fn() => shell_exec(''),
    fn() => exec("a\0b"),
    fn() => escapeshellarg("a\0b"),
    fn() => escapeshellcmd("a\0b"),
    fn() => popen('true', 'x'),
    fn() => popen('true', 'rw'),
    fn() => popen('true', 'rbb'),
    fn() => proc_open([], [], $pipes),
    fn() => proc_open([''], [], $pipes),
    fn() => proc_open(['ls', "a\0"], [], $pipes),
    fn() => proc_open('ls', ['a' => ['pipe', 'r']], $pipes),
    fn() => proc_open('ls', [1], $pipes),
    fn() => proc_open('ls', [[]], $pipes),
    fn() => proc_open('ls', [['pipe']], $pipes),
    fn() => proc_open('ls', [['foo']], $pipes),
    fn() => proc_open('ls', [['redirect']], $pipes),
    fn() => proc_open('ls', [['redirect', '1']], $pipes),
    fn() => proc_open('ls', [5 => ['redirect', 7]], $pipes),
    fn() => proc_open('ls', [['file', '/nonexistent/x', 'r']], $pipes),
    fn() => proc_open('ls', [['file', '/tmp']], $pipes),
    fn() => proc_open('ls', [['file', '', 'r']], $pipes),
    fn() => proc_open(['/nonexistent/program'], [], $pipes),
    fn() => proc_open('true', [], $pipes, '/nonexistent'),
    fn() => proc_open('true', [fopen('php://memory', 'r')], $pipes),
    fn() => proc_close('x'),
    fn() => proc_close(fopen('php://memory', 'r')),
    fn() => proc_get_status(STDIN),
] as $case_index => $case_callable) {
    try {
        echo "$case_index: ";
        var_dump($case_callable());
    } catch (Throwable $thrown_error) {
        echo get_class($thrown_error), ': ', $thrown_error->getMessage(), "\n";
    }
}

echo "-- escapeshellarg and escapeshellcmd\n";
foreach (["", "plain", "it's", "a'b'c", "\$HOME `id` \"q\"", "é and \xff\xfe bytes", "tab\tnew\nline"] as $argument_text) {
    var_dump(escapeshellarg($argument_text));
}
foreach (["ls -la", "echo 'quoted' \"pair\"", "echo 'unpaired", "a;b|c&d`e`\$f(g)[h]{i}<j>~k*l?m#n^o\\p", "line\nbreak", "é\xff"] as $command_text) {
    var_dump(escapeshellcmd($command_text));
}

echo "-- popen and pclose\n";
$read_pipe = popen('echo from popen; exit 5', 'r');
var_dump(get_resource_type($read_pipe), stream_get_meta_data($read_pipe));
var_dump(fgets($read_pipe), feof($read_pipe), fgets($read_pipe), feof($read_pipe));
var_dump(pclose($read_pipe));
$write_pipe = popen('cat', 'wb');
var_dump(fwrite($write_pipe, "written to cat\n"));
var_dump(pclose($write_pipe));
$read_pipe = popen('cat', 'r');
var_dump(fwrite($read_pipe, "x"));
pclose($read_pipe);
$memory_stream = fopen('php://memory', 'r');
var_dump(pclose($memory_stream));
$file_pipe = popen('printf "abc"', 'r');
var_dump(fread($file_pipe, 100), fseek($file_pipe, 0), ftell($file_pipe));
var_dump(fclose($file_pipe));

echo "-- proc_open with pipes\n";
$process = proc_open(
    'cat; echo "to stderr" >&2; exit 7',
    [0 => ['pipe', 'r'], 1 => ['pipe', 'w'], 2 => ['pipe', 'w']],
    $pipes,
);
var_dump($process, $pipes);
var_dump(stream_get_meta_data($pipes[0]), stream_get_meta_data($pipes[1]));
var_dump(fwrite($pipes[0], "line one\nline two\n"));
fclose($pipes[0]);
var_dump(fgets($pipes[1]), stream_get_contents($pipes[1]), stream_get_contents($pipes[2]));
var_dump(feof($pipes[1]));
var_dump(proc_close($process), $pipes);
var_dump(get_resource_type($process));
try {
    proc_close($process);
} catch (TypeError $thrown_error) {
    echo $thrown_error->getMessage(), "\n";
}

echo "-- proc_open with an array command, cwd and env\n";
$process = proc_open(
    ['sh', '-c', 'pwd; echo "[$FIRST_NAME][$SECOND]"; echo "$#" "$0"', 'arg zero'],
    [1 => ['pipe', 'w']],
    $pipes,
    '/tmp',
    ['FIRST_NAME' => 'first value', 'SECOND' => 2, 'EMPTY_ONE' => '', 'ignored'],
);
var_dump(stream_get_contents($pipes[1]));
var_dump(proc_close($process));
$process = proc_open(['printf', '%s|', 'a b', "it's", '$HOME'], [1 => ['pipe', 'w']], $pipes);
var_dump(stream_get_contents($pipes[1]), proc_close($process));
$process = proc_open('echo "[$NOT_SET_ANYWHERE]"', [1 => ['pipe', 'w']], $pipes, null, []);
var_dump(stream_get_contents($pipes[1]), proc_close($process));

echo "-- redirect, null, file and stream descriptors\n";
$process = proc_open('echo out; echo err >&2', [1 => ['pipe', 'w'], 2 => ['redirect', 1]], $pipes);
var_dump(stream_get_contents($pipes[1]), proc_close($process));
$process = proc_open('echo hidden; echo shown >&2', [1 => ['null'], 2 => ['pipe', 'w']], $pipes);
var_dump(array_keys($pipes), stream_get_contents($pipes[2]), proc_close($process));
$temp_path = tempnam(sys_get_temp_dir(), 'nphp_proc');
$process = proc_open('echo into the file', [1 => ['file', $temp_path, 'w']], $pipes);
var_dump($pipes, proc_close($process), file_get_contents($temp_path));
$temp_file = fopen($temp_path, 'a');
$process = proc_open('echo appended', [1 => $temp_file], $pipes);
var_dump(proc_close($process));
fclose($temp_file);
var_dump(file_get_contents($temp_path));
$temp_file = fopen($temp_path, 'r');
var_dump(fgets($temp_file));
$process = proc_open('cat', [0 => $temp_file, 1 => ['pipe', 'w']], $pipes);
var_dump(stream_get_contents($pipes[1]), proc_close($process));
fclose($temp_file);
unlink($temp_path);
$process = proc_open('cat', [0 => ['pipe', 'r'], 1 => ['pipe', 'w'], 3 => ['pipe', 'w']], $pipes);
var_dump(array_keys($pipes));
fclose($pipes[0]);
var_dump(proc_close($process));

echo "-- proc_get_status and proc_terminate\n";
// Waits until the child has ended; the status that said so.
function wait_for_end($process)
{
    for ($attempt_count = 0; $attempt_count < 1000; $attempt_count++) {
        $process_status = proc_get_status($process);
        if (!$process_status['running']) {
            break;
        }
        usleep(10000);
    }
    unset($process_status['pid']);
    return $process_status;
}
$process = proc_open('exit 3', [], $pipes);
var_dump($pipes);
$first_status = wait_for_end($process);
$second_status = proc_get_status($process);
unset($second_status['pid']);
var_dump($first_status, $second_status);
var_dump(proc_close($process));
$process = proc_open('sleep 10', [], $pipes);
$running_status = proc_get_status($process);
var_dump($running_status['running'], $running_status['exitcode'], $running_status['cached']);
var_dump(proc_terminate($process));
var_dump(wait_for_end($process));
// The signal's status was given once: the child is gone.
$gone_status = proc_get_status($process);
unset($gone_status['pid']);
var_dump($gone_status);
var_dump(proc_close($process));
$process = proc_open('sleep 10', [], $pipes);
var_dump(proc_terminate($process, 9), proc_close($process));

echo "-- stream_select on pipes\n";
$process = proc_open('cat', [0 => ['pipe', 'r'], 1 => ['pipe', 'w']], $pipes);
var_dump(stream_set_blocking($pipes[1], false), stream_get_meta_data($pipes[1])['blocked']);
var_dump(fread($pipes[1], 100), feof($pipes[1]));
$read_items = ['output' => $pipes[1]];
$write_items = ['input' => $pipes[0]];
$except_items = null;
var_dump(stream_select($read_items, $write_items, $except_items, 0, 200000), $read_items, $write_items);
fwrite($pipes[0], "select me\n");
$read_items = ['output' => $pipes[1]];
$write_items = null;
var_dump(stream_select($read_items, $write_items, $except_items, 2), $read_items);
var_dump(fread($pipes[1], 100));
fclose($pipes[0]);
$read_items = [$pipes[1]];
var_dump(stream_select($read_items, $write_items, $except_items, 2));
var_dump(fread($pipes[1], 100), feof($pipes[1]));
var_dump(proc_close($process));

echo "-- stream_select errors and buffered streams\n";
$memory_stream = fopen('php://memory', 'r');
$read_items = [$memory_stream, 'not a stream'];
try {
    stream_select($read_items, $write_items, $except_items, 0);
} catch (ValueError $thrown_error) {
    echo $thrown_error->getMessage(), "\n";
}
$read_items = [STDIN];
foreach ([[-1, 0], [0, -1], [null, 5]] as [$timeout_seconds, $timeout_microseconds]) {
    try {
        stream_select($read_items, $write_items, $except_items, $timeout_seconds, $timeout_microseconds);
    } catch (ValueError $thrown_error) {
        echo $thrown_error->getMessage(), "\n";
    }
}
$process = proc_open('printf "one\ntwo\n"', [1 => ['pipe', 'w']], $pipes);
var_dump(fgets($pipes[1]));
$read_items = [5 => $pipes[1], 7 => $memory_stream];
$write_items = [STDOUT];
var_dump(stream_select($read_items, $write_items, $except_items, 0), $read_items, $write_items);
var_dump(fgets($pipes[1]));
proc_close($process);

echo "-- freeing a process closes its pipes\n";
$process = proc_open('cat', [0 => ['pipe', 'r'], 1 => ['pipe', 'w']], $pipes);
$kept_pipes = $pipes;
$process = null;
var_dump($kept_pipes);

echo "-- inherited standard output keeps its order\n";
echo "before the child\n";
$process = proc_open('echo from the child', [], $pipes);
proc_close($process);
echo "after the child\n";
system('echo from system');
passthru('echo from passthru');
echo "done\n";
