<?php
// A configuration file, as Laravel's config/*.php: included at every boot.
static $includeCount = 0;
$includeCount++;
return [
    'include_count' => $includeCount,
    'name' => str_repeat('n', 40),
    'list' => [1, 2, 3],
];
