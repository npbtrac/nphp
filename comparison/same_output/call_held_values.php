<?php
// What a call was given goes when the call ends, also where its body is
// copied: then the caller's variable alone holds its array or string, and
// writes it with no copy. Each loop would copy all of it at each turn, and
// take minutes, not a part of a second, and the pointers past an array's
// end at the end of this script would start again.
set_time_limit(20);
function size_of(array $list): int { return count($list); }
function size_or_none(?array $list) { $size = count($list); if ($size > 5) { return 1; } return 2; }
function first_letter(string $text): string { return $text[0]; }
function pick($list, $key) { return $list[$key]; }
function size($list) { return count($list); }
function give($list) { return $list; }
function size_in_depth($list, $depth) { return $depth > 0 ? size_in_depth($list, $depth - 1) : count($list); }
function size_of_copy($list) { $copy = $list; return count($copy); }
function size_of_first($lists) { $first = $lists[0]; return count($first); }
function size_of_cast($list) { return count((array) $list); }
function size_of_any(int|string|array $value): int { return count((array) $value); }

$list = [1];
$text = 'a';
$lists = [[1]];
$total = 0;
$key = 0;
for ($turn = 0; $turn < 100000; $turn++) {
    $total += size_of($list);
    $list[] = $turn % 7;
    $total += size_or_none($list);
    $list[] = $turn % 5;
    $total += pick($list, $key++);
    $list[$turn] = 3;
    $total += size(give($list));
    $list[$turn] = 4;
    $total += size_in_depth(give($list), 1);
    $list[$turn] = 5;
    $total += size_of_copy($list);
    $list[$turn] = 6;
    $total += size_of_cast($list);
    $list[$turn] = 7;
    $total += size_of_any($list);
    $list[$turn] = $turn % 3;
    $total += size_of_first($lists);
    $lists[0][] = $turn;
    if (first_letter($text) === 'a') { $total++; }
    $text .= $turn % 10;
}
echo $total, ' ', count($list), ' ', count($lists[0]), "\n";

// An array copied while its pointer is past the end starts again.
function show($value) {
    if ($value === (array) $value) { $shown = ''; foreach ($value as $item) { $shown .= $item; } return $shown; }
    return $value === false ? 'none' : $value;
}
function walk(array $list): array { foreach ($list as $item) { } return $list; }
function key_of(array $list, int|string $unused): int|string|null { $unused = 1; return key($list); }
$list = [1, 2, 3];
for ($turn = 0; $turn < 6; $turn++) {
    echo show(next($list)), ' ', show(walk($list)), ' ', key_of($list, 'x') ?? 'null', ' ';
    echo show(current($list)), ' ', show(give($list)), "\n";
}
