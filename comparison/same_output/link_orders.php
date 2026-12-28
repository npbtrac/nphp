<?php
// When the name of a variable that gets a reference is read.
function link_first() { $$m = &$m; show_it($m); }
function show_it($v) { echo $v === null ? 'null' : $v, "\n"; }
function link_second() { $x = 1; $$m = &$x; echo $x, "\n"; }
function link_third() { for ($i = 0; $i < 2; $i++) { $$m = &$m; show_it($m); } }
function link_fourth() { $o = &$$m; $o = 3; echo ${''}, "\n"; }
function link_fifth() { $m = 'a'; $$m = &$m; echo $a, "\n"; }
function link_sixth() { $l = [1]; $$m = &$l[0]; $$n = &$n; $l[$k] = &$$k; $k = &$$k; }
link_second(); link_fourth(); link_fifth(); link_first(); link_third(); link_sixth();
$$q = &$q; for ($i = 0; $i < 2; $i++) { $$w = &$w; $GLOBALS[$z] = &$z; }
