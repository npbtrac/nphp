<?php
function set_word(&$word) { $word = 'set'; } function plain($a) { return $a; }
$f = 'plain'; extract(['f' => 'set_word']); $w = 'x'; $f($w); echo $w, "\n";
