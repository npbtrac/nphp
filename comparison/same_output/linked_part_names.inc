<?php
$$name = 'made';
$other = &$$name;
$GLOBALS['counted'] = &$GLOBALS['total'];
$total = ($total ?? 0) . 'p';
return $other;
