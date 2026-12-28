<?php
// Small tables with keys that are worked out, written again and again to
// the same variable, whose block is then used once more.
function show($label, $table) {
    $text = '';
    foreach ($table as $key => $value) {
        $text .= ('' . $key === $key ? "'" : '') . $key . '=>' . $value . ' ';
    }
    echo $label, ': ', count($table), ' ', $text, "\n";
}
$total = 0;
for ($i = 0; $i < 40; $i++) {
    $number = $i % 7 - 2;
    $text = 'k' . $i % 5;
    $float = $i / 4;
    $flag = $i % 2 == 0;
    $one = [$number => 1];
    $two = [$number => 1, 'last' => $i];
    $three = [$text => $float, $number => null, 'x' => $flag];
    $four = [$i => 1, $i + 1 => 2, $text => 3, 'k2' => 4];
    $five = [$i => 1, $i + 1 => 2, $text => 3, 'k2' => 4, 'k3' => 5];
    $same = [$number => 1, 3 => 2, 1 => 3];
    $words = [$text => $text, 'a' . $i => 'value ' . $i];
    $moved = ['m' => $i * 2.5, $i + 1 => $i + 1, 'n' => $i . ''];
    $numeric = [$i . '' => 'n', $text => $i];
    $long = ['a long key with more letters ' . $i => $i, $number => 2];
    show('one', $one);
    show('two', $two);
    show('three', $three);
    show('four', $four);
    show('five', $five);
    show('same', $same);
    show('words', $words);
    show('moved', $moved);
    show('numeric', $numeric);
    show('long', $long);
    // Read, searched and changed after.
    $total += isset($two['last']) ? 1 : 0;
    $total += isset($two['none']) ? 100 : 0;
    $total += isset($two[$number]) ? 1 : 0;
    $total += isset($two[$number + 1]) ? 100 : 0;
    $two[] = 'next';
    $two['new'] = $i;
    unset($two[$number]);
    show('changed', $two);
    $one[] = 'next';
    $four[] = 'next';
    show('next', $one);
    show('next', $four);
    // Its own values, a copy that stays, a reference.
    $own = [$i => 1, 'before' => 0];
    $own = [$i + 1 => $own[$i], 'before' => count($own)];
    show('own', $own);
    $copy = $own;
    $own = [$text => 2, 'before' => 1];
    show('copy', $copy);
    show('own', $own);
    if ($i % 4 == 1) {
        $reference = &$own['before'];
        $reference = 9;
    }
    $own = [$text => 3, 'before' => 2];
    show('own', $own);
    if ($i % 4 == 1) {
        echo $reference, "\n";
        unset($reference);
    }
    $kind = $i % 3 == 0 ? 'none' : ($i % 3 == 1 ? [1, 2] : [5 => 5]);
    $kind = [$text => 1, 'z' => $i];
    show('kind', $kind);
    $key = $i % 2 == 0 ? 'text' : $i;
    $mixed = [$key => 1, 'last' => 2, $i => 3];
    show('mixed', $mixed);
    // Walked while it is written.
    foreach ($mixed as $walked_key => $walked) {
        $mixed = [$walked => $walked_key, 'w' => 0];
    }
    show('walked', $mixed);
    $nested = [$text => $one, 'n' => $two];
    echo count($nested[$text]), count($nested['n']), "\n";
    $nested = [$text => 1, 'n' => 2];
    show('nested', $nested);
}
echo $total, "\n";
for ($i = 0; $i < 6; $i++) {
    $big = [PHP_INT_MAX - $i => 1, 'x' => 2];
    $low = [PHP_INT_MIN + $i => 1, 'x' => 2];
    $low[] = 3;
    show('low', $low);
    if ($i > 0) {
        $big[] = 3;
    }
    show('big', $big);
}
