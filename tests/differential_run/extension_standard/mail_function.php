<?php
// mail(): the message goes to sendmail_path's standard input. The engine
// under test (PHP_BINARY) runs a child script with a fake sendmail that
// keeps what it reads, since sendmail_path can only be set at startup.

$workDir = sys_get_temp_dir() . '/nphp-mail-test-' . getmypid();
@mkdir($workDir);
$capturePath = $workDir . '/captured.txt';
$logPath = $workDir . '/mail.log';
$childPath = $workDir . '/mail_child.php';

file_put_contents($childPath, <<<'CHILD'
<?php
$caseName = $argv[1];
$capturePath = $argv[2];
function showCapture(string $capturePath): void {
    if (!file_exists($capturePath)) {
        echo "(nothing sent)\n";
        return;
    }
    echo str_replace(["\r", "\n"], ['\r', "\\n\n"], file_get_contents($capturePath));
    unlink($capturePath);
}
function tryMail(...$argumentItems): void {
    try {
        var_dump(mail(...$argumentItems));
    } catch (\Throwable $thrownError) {
        echo get_class($thrownError), ': ', $thrownError->getMessage(), "\n";
    }
}
switch ($caseName) {
    case 'basic':
        tryMail('user@example.com', 'Test Subject', "Line one\nLine two", 'From: site@example.com');
        showCapture($capturePath);
        tryMail("user@example.com \r\n", "Folded\r\n subject\x01 here  ", 'body');
        showCapture($capturePath);
        tryMail('user@example.com', 'Headers', 'body', ['From' => 'a@example.com', 'X-Multi' => ['b@example.com', 'c@example.com'], 'X-Folded' => "one\r\n two", 'X-Lf-Folded' => "one\n\ttwo"]);
        showCapture($capturePath);
        tryMail('user@example.com', 'Extra', 'body', '', '-fbounce@example.com');
        showCapture($capturePath);
        tryMail('user@example.com', 'Trimmed', 'body', "X-One: 1\r\n\r\n");
        showCapture($capturePath);
        break;
    case 'errors':
        tryMail("a\0b", 's', 'm');
        tryMail('a', "s\0", 'm');
        tryMail('a', 's', "m\0");
        tryMail('a', 's', 'm', "X: \0");
        tryMail('a', 's', 'm', [], "-f\0");
        tryMail('a', 's', 'm', ['To' => 'x']);
        tryMail('a', 's', 'm', ['subject' => 'x']);
        tryMail('a', 's', 'm', [5 => 'x']);
        tryMail('a', 's', 'm', ['Bad Name' => 'x']);
        tryMail('a', 's', 'm', ['X-A' => "x\ny"]);
        tryMail('a', 's', 'm', ['X-A' => "x\ry"]);
        tryMail('a', 's', 'm', ['X-A' => "x\r\ny"]);
        tryMail('a', 's', 'm', ['X-A' => 5]);
        tryMail('a', 's', 'm', ['From' => ['x']]);
        tryMail('a', 's', 'm', ['X-A' => ['k' => 'x']]);
        tryMail('a', 's', 'm', ['X-A' => [true]]);
        tryMail('a', 's', 'm', "\r\nX-A: 1");
        tryMail('a', 's', 'm', "X-A: 1\r\n\r\nX-B: 2");
        showCapture($capturePath);
        break;
    default:
        tryMail('user@example.com', 'Case ' . $caseName, 'body', 'X-Case: ' . $caseName);
        showCapture($capturePath);
}
CHILD);

function runChild(string $caseName, array $settingItems): void
{
    global $childPath, $capturePath;
    $commandText = escapeshellarg(PHP_BINARY) . ' -n';
    foreach ($settingItems as $settingName => $settingValue) {
        $commandText .= ' -d ' . escapeshellarg("$settingName=$settingValue");
    }
    $commandText .= ' ' . escapeshellarg($childPath) . ' ' . escapeshellarg($caseName) . ' ' . escapeshellarg($capturePath) . ' 2>&1';
    echo "== $caseName\n";
    $outputText = shell_exec($commandText);
    echo str_replace(dirname($childPath), '{DIR}', $outputText);
}

// Fake sendmail programs: each keeps its arguments and what it reads.
function writeSendmail(string $scriptName, string $exitLine): string
{
    global $workDir, $capturePath;
    $scriptPath = "$workDir/$scriptName";
    file_put_contents($scriptPath, "#!/bin/sh\n{ echo \"args: \$*\"; cat; } > '$capturePath'\n$exitLine\n");
    chmod($scriptPath, 0755);
    return $scriptPath;
}
$catchCommand = writeSendmail('sendmail_ok.sh', 'exit 0');
runChild('basic', ['sendmail_path' => $catchCommand, 'display_errors' => 1]);
runChild('errors', ['sendmail_path' => $catchCommand, 'display_errors' => 1]);
runChild('x-header', ['sendmail_path' => $catchCommand, 'mail.add_x_header' => 1, 'display_errors' => 1]);
runChild('lf-mode', ['sendmail_path' => $catchCommand, 'mail.cr_lf_mode' => 'lf', 'display_errors' => 1]);
runChild('mixed', ['sendmail_path' => $catchCommand, 'mail.mixed_lf_and_crlf' => 1, 'display_errors' => 1]);
runChild('with-options', ['sendmail_path' => "$catchCommand -t -i", 'display_errors' => 1]);
runChild('exit-code', ['sendmail_path' => writeSendmail('sendmail_fail.sh', 'exit 3'), 'display_errors' => 1]);
runChild('tempfail', ['sendmail_path' => writeSendmail('sendmail_queue.sh', 'exit 75'), 'display_errors' => 1]);
runChild('signal', ['sendmail_path' => writeSendmail('sendmail_kill.sh', 'kill -TERM $$'), 'display_errors' => 1]);
runChild('forced', ['sendmail_path' => $catchCommand, 'mail.force_extra_parameters' => '-x a|b', 'display_errors' => 1]);
runChild('missing', ['sendmail_path' => "$workDir/no-such-sendmail", 'display_errors' => 1]);
runChild('log', ['sendmail_path' => $catchCommand, 'mail.log' => $logPath, 'display_errors' => 1]);
echo preg_replace('/^\[\d{2}-\w{3}-\d{4} \d{2}:\d{2}:\d{2} UTC\]/m', '[DATE]', str_replace($workDir, '{DIR}', file_get_contents($logPath)));

foreach (glob($workDir . '/*') as $leftPath) {
    unlink($leftPath);
}
rmdir($workDir);
