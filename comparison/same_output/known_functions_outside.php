<?php
function set_word(&$word) { $word = 'set'; } function plain($a) { return $a; }
function other() { $GLOBALS['f'] = 'set_word'; } function inside() { static $q = 'plain'; $w = 'a'; $q($w); echo $w; $q = 'set_word'; } inside(); inside();
$f = 'plain'; other(); $w = 'x'; $f($w); echo $w, "\n";
