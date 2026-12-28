<?php
// Epic 21, story 1: ranges that start at 0.0 or -0.0, and array_column with
// an index that is a float or a boolean.
function show_range($x,$n){ $r=range($x,$n,2); echo $r[0], ' ', $r[1], "\n"; foreach (range($x,$n,2) as $v) echo $v,' '; foreach (range($x,$n,0.5) as $v) echo $v,' '; $q=range($x,$n,0.5); echo $q[0],"\n"; $q=range($n,$x,0.5); echo $q[count($q)-1], "\n"; }
show_range(-0.0,3); show_range(0,3); show_range(0.0,-3); show_range(-0.0,-3);
$d=[['id'=>INF,'v'=>1],['id'=>1.5,'v'=>2],['id'=>NAN,'v'=>3],['id'=>true,'v'=>4]];
$q=array_column($d,'v','id'); echo count($q),"\n"; foreach ($q as $k=>$v) echo "$k=>$v ";
$q=array_column($d,'v','id'); echo $q[1], "\n";
$q=array_column($d,null,'id'); echo $q[0]['v'], "\n";
