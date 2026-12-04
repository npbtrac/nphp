<?php
// memory_limit as ini_get() and ini_set() see it: raising and lowering it,
// refusing a limit below the memory in use, and no limit (-1).
var_dump(ini_get('memory_limit'));
var_dump(ini_set('memory_limit', '64M'));
var_dump(ini_get('memory_limit'));
var_dump(ini_set('memory_limit', '1024'));
var_dump(ini_get('memory_limit'));
var_dump(ini_set('memory_limit', '-1'));
var_dump(ini_get('memory_limit'));
// With no limit, a large string is fine.
var_dump(strlen(str_repeat('ab', 4 * 1024 * 1024)));
var_dump(ini_set('memory_limit', '32M'));
ini_restore('memory_limit');
var_dump(ini_get('memory_limit'));
var_dump(ini_set('memory_limit', '12abc'));
var_dump(ini_get('memory_limit'));
