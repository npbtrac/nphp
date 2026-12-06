<?php
// A file included, and code eval'd, again and again (a long-running
// worker booting an application for every job or test): memory stays
// flat, and each run is a fresh run of the code.

$configurationPath = __DIR__ . '/included/configuration_array.inc';
$firstItem = require $configurationPath;
$secondItem = require $configurationPath;
// Top-level static variables start again at every include.
var_dump($firstItem['include_count'], $secondItem['include_count']);
var_dump($secondItem['list']);

$startUsage = memory_get_usage();
for ($loopIndex = 0; $loopIndex < 20000; $loopIndex++) {
    $configurationItem = require $configurationPath;
    $evalResult = eval('return [$loopIndex, str_repeat("e", 30)];');
}
$growthBytes = memory_get_usage() - $startUsage;
echo 'include and eval in a loop: ', $growthBytes < 2 * 1024 * 1024 ? 'flat' : "grows ($growthBytes)", "\n";
var_dump($configurationItem['include_count'], $evalResult[0]);

// An anonymous class in eval'd code is a new class every time.
$firstObject = eval('return new class {};');
$secondObject = eval('return new class {};');
var_dump(get_class($firstObject) === get_class($secondObject));
for ($loopIndex = 0; $loopIndex < 2; $loopIndex++) {
    $anonymousItems[] = eval('return new class { public $value = 1; };');
}
var_dump(get_class($anonymousItems[0]) === get_class($anonymousItems[1]));

// A function the first include declared keeps its static variables.
$libraryCode = '<?php if (!function_exists("count_library_calls")) { function count_library_calls() { static $callCount = 0; return ++$callCount; } }';
$libraryPath = sys_get_temp_dir() . '/nphp_repeated_include_' . getmypid() . '.php';
file_put_contents($libraryPath, $libraryCode);
require $libraryPath;
var_dump(count_library_calls(), count_library_calls());
require $libraryPath;
var_dump(count_library_calls());
unlink($libraryPath);
