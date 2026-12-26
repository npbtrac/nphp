<?php
// A function that ends lets go of its references: an array it kept would be
// copied by each change, past PHP's memory limit.
function take_none(&$list) { }
function take_copy(&$list) { $copy = $list; }
function add_one(&$list) { $list[] = 1; }
function add_typed(array &$list) { $list[] = 1; }
function share_own($list) { $other = &$list; }
function change_own($list) { $other = &$list; $other[] = 2; }
function add_text(&$text) { $text .= 'abcdefghijklmnopqrstuvwxyz'; }
$list = [1];
for ($i = 0; $i < 6000; $i++) {
    take_none($list); $list[] = $i;
    take_copy($list); $list[] = $i;
    add_one($list); add_typed($list);
}
echo count($list), "\n";
$plain = [1];
for ($i = 0; $i < 3000; $i++) { share_own($plain); $plain[] = $i; }
for ($i = 0; $i < 300; $i++) { change_own($plain); $plain[] = $i; }
echo count($plain), "\n";
$text = ''; for ($i = 0; $i < 20000; $i++) { add_text($text); } echo $text === '' ? 'empty' : 'full', "\n";
