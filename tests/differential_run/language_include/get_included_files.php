<?php
// get_included_files(): the main script, then each file in the order it
// was first included; a second include adds nothing.
$includeDirectory = sys_get_temp_dir() . '/nphp_included_' . getmypid();
mkdir($includeDirectory);
file_put_contents("$includeDirectory/first.php", "<?php return 1;\n");
file_put_contents("$includeDirectory/second.php", "<?php include __DIR__ . '/first.php'; return 2;\n");
include "$includeDirectory/second.php";
include_once "$includeDirectory/first.php";
require "$includeDirectory/second.php";
$includedFiles = get_included_files();
foreach ($includedFiles as $includedFile) {
    echo str_replace([$includeDirectory, __FILE__], ['DIR', 'MAIN'], $includedFile), "\n";
}
var_dump(get_required_files() === $includedFiles);
unlink("$includeDirectory/first.php");
unlink("$includeDirectory/second.php");
rmdir($includeDirectory);
