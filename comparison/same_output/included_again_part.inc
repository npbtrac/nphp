<b><?php echo __LINE__, ' ', $number ?></b>
<?php
// Includes itself, twice deep.
if (!isset($level)) {
    $level = 0;
}
$made = 'made' . $number;
$name = 'by_name';
$$name = isset($by_name) ? $by_name + 1 : 1;
echo $by_name, defined('LATE_NAME') ? LATE_NAME : '-', "\n";
for ($count = 0; $count < 3; $count++) {
    if ($count == 1) {
        continue;
    }
    echo $count + $number, ' ';
}
echo $missing_one;
if ($level < 2) {
    $level++;
    $inner = include __DIR__ . '/included_again_part.inc';
    $level--;
    $list_text = (isset($list_text) ? $list_text : '') . $inner;
    return 'outer' . $level;
}
?>
inner text
<?php
return 'i';
