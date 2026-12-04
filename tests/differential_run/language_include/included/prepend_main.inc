<?php
// The main script of auto_prepend_file.php's child process.
var_dump($prependedValue, defined('PREPEND_LOADED'), make_prepend_trace());
var_dump(array_map('basename', get_included_files()));
throw new RuntimeException('from the main script');
