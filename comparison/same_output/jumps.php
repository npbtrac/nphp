<?php declare(strict_types=1);
// `goto`, `break` and `continue` by levels, `const`, `print`, `<?=` and
// `exit` (epic 17, story 7), in both modes as in PHP, in the script, in
// functions and in code from eval.
const LIMIT_COUNT = 4, STEP_TEXT = "step" . LIMIT_COUNT, LAST_LETTER = STEP_TEXT[3], IS_LONG = LIMIT_COUNT > 3 && true;
echo LIMIT_COUNT, STEP_TEXT, LAST_LETTER, IS_LONG, "\n";

function Walk_Grid($row_count) {
    $found = '';
    for ($row = 0; $row < $row_count; $row++) {
        for ($column = 0; ; $column++) {
            switch (true) {
                case $column > 5: continue 3;
                case $column == $row: continue 2;
                case $row == 3: break 3;
                default: $found .= $row . $column . ' ';
            }
        }
    }
    return __FUNCTION__ . ': ' . $found;
}
echo walk_grid(6), "\n";

function jump_around($start_value) {
    $text = '';
    $value = $start_value;
    again:
    $text .= match (true) {
        $value === 0 => 'zero',
        $value < 0 => 'minus',
        default => "n$value",
    } . ' ';
    if ($value-- > 0) goto again;
    while (true) {
        do {
            unset($value);
            if ($start_value > 1) goto out;
            break 2;
        } while (true);
    }
    $value = 'short';
    out:
    return $text . ($value ?? 'nothing');
}
echo jump_around(0), '|', jump_around(3), "\n";

$counter = 0;
start:
$counter++;
if ($counter % 2) {
    inner: echo 'odd', $counter, ' ';
} else {
    echo 'even', $counter, ' ';
    if ($counter == 4) { unset($counter); goto finish; }
}
goto start;
finish:
echo $counter ?? 'gone', "\n";

for ($i = 0, $j = 10, print 'begin '; print($i), $i < $j; $i += 3, $j--): ?>
<li><?= $i, '-', $j ?></li>
<?php endfor;
switch ($i): ?>
<?php case 9: ?>nine
<?php break; default: ?>other
<?php endswitch;

eval('declare(strict_types=1); $k = 0; loop: do { if ($k == 2) continue; echo $k; } while (++$k < 4); if ($k < 6) goto loop; echo match ($k) { 4, 5 => "early", 6 => "six" }, "\n";');
echo eval('switch ("b") { case "a": return 1; case "b": foreach_is_next: return "from code"; }'), "\n";

function read_status($level, $message) { echo '[', $message, ']'; return true; }
set_error_handler('read_status');
switch ($missing) { case 1: case 'x': default: echo "default\n"; }
function add_ending($text) { echo $text; if ($text === 'one ') { exit('two '); } echo 'never'; }
register_shutdown_function('add_ending', 'one ');
register_shutdown_function('add_ending', 'three ');
$total = 0;
while (true) {
    if (++$total > 3) { print "leaving\n"; exit(0); }
    continue;
    echo 'never';
}
