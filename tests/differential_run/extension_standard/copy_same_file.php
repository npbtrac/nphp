<?php
// copy() refuses a file onto itself (php_copy_file_ctx() compares the
// device and inode, through links too) and a folder as the target.
$workDir = sys_get_temp_dir() . '/nphp-copy-test-' . getmypid();
@mkdir($workDir);
$sourcePath = "$workDir/source.txt";
file_put_contents($sourcePath, 'content');
var_dump(copy($sourcePath, $sourcePath));
var_dump(copy($sourcePath, "$workDir/../" . basename($workDir) . '/source.txt'));
link($sourcePath, "$workDir/hard-link.txt");
var_dump(copy($sourcePath, "$workDir/hard-link.txt"));
symlink($sourcePath, "$workDir/soft-link.txt");
var_dump(copy("$workDir/soft-link.txt", $sourcePath));
var_dump(copy($sourcePath, $workDir));
var_dump(copy($sourcePath, "$workDir/copy.txt"), file_get_contents("$workDir/copy.txt"));
var_dump(file_get_contents($sourcePath));
foreach (glob("$workDir/*") as $leftPath) {
    unlink($leftPath);
}
rmdir($workDir);
