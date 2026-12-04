<?php
// getopt() reads the command line's own $_SERVER['argv'] (PHPUnit's
// runner calls it first): the engine under test (PHP_BINARY) runs a child
// script with each set of arguments.
$childPath = sys_get_temp_dir() . '/nphp-getopt-test-' . getmypid() . '.php';
file_put_contents($childPath, <<<'CHILD'
<?php
[$shortOptions, $longText] = explode('|', getenv('GETOPT_SPEC'));
$longOptions = $longText === '' ? [] : explode(',', $longText);
$restIndex = null;
var_dump(getopt($shortOptions, $longOptions, $restIndex), $restIndex);
// What the script assigns to $_SERVER['argv'] doesn't change it.
$_SERVER['argv'] = 'not an array';
$argv = ['changed', '-z'];
var_dump(getopt('z') === getopt('z'), count(getopt($shortOptions, $longOptions)));
CHILD);

function showOptions(string $shortOptions, array $longOptions, array $argumentItems): void
{
    global $childPath;
    $commandText = 'GETOPT_SPEC=' . escapeshellarg($shortOptions . '|' . implode(',', $longOptions))
        . ' ' . escapeshellarg(PHP_BINARY) . ' -n ' . escapeshellarg($childPath);
    foreach ($argumentItems as $argumentText) {
        $commandText .= ' ' . escapeshellarg($argumentText);
    }
    echo '== ', implode(' ', $argumentItems), "\n", shell_exec($commandText . ' 2>&1');
}

showOptions('ab:c:d:', [], ['-a', '-b', 'value', '-cvalue', '-d=x', 'rest']);
showOptions('abco::', [], ['-abc', '-o', '--', '-a']);
showOptions('', ['prepend:', 'colors::', 'debug'], ['--prepend', 'file.php', '--colors=always', '--debug', 'tests']);
showOptions('v', ['name:'], ['-v', '-v', '-v', '--name=one', '--name', 'two']);
showOptions('a12:', [], ['-x', '-1', '-2value', '--unknown', '-a']);
showOptions('o::', ['opt::'], ['-o', '--opt']);
showOptions('a', [], ['-', 'after']);
showOptions('b:', [], ['-b']);
showOptions('a', [], ['plain', '-a']);
showOptions('a', [], ['-a:', '-a']);
showOptions('a', ['long:'], ['--long=', 'next', '-a']);
unlink($childPath);
