<?php
var_dump(include_once __DIR__ . '/included/function_library.inc');
var_dump(include_once __DIR__ . '/included/function_library.inc');
var_dump(require_once __DIR__ . '/included/function_library.inc');
echo library_function("works"), "\n";
var_dump(include 'included/no_return.inc');
var_dump(@include __DIR__ . '/included/missing_file.inc');
include 'missing_relative.inc';
echo "after a failed include\n";
