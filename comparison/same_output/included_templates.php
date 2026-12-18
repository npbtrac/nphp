<?php
// Files with text outside the tags, read while the script runs: every
// way a tag can end, what it takes with it, and the lines of messages.
$name = 'it';
$items = 3;
foreach_file('1');
foreach_file('2');
foreach_file('3');
function foreach_file($number)
{
    $name = 'own';
    $items = 2;
    $given = include __DIR__ . '/included_templates_' . $number . '.inc';
    echo '[', $given, ']', "\n";
}
for ($i = 0; $i < 3; $i++) {
    $given = include __DIR__ . '/included_templates_' . ($i + 1) . '.inc';
    echo '[', $given, ']', "\n";
}
eval('?>text of <?= $name ?>' . "\n\n" . '<?php echo $items; // words ?> after' . "\n");
echo "\n";
eval("echo 1 ?>\r\n\r\n<?php echo 2 ?>\n");
eval('if ($items > 1) { ?>more<?php } ?> end');
echo "\n";
