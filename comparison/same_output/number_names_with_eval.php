<?php
// Functions on numbers called only by names, in a script with eval: the
// compiled program has them from the piece of the runtime for eval.
$names = ['max', 'min', 'round', 'intdiv', 'fmod', 'bindec', 'decbin', 'dechex', 'hexdec', 'base_convert', 'pow', 'hypot', 'floor', 'abs', 'sqrt', 'is_nan', 'pi', 'intdiv'];
$lists = ['max' => [1, 2.5], 'min' => ['3', 4], 'round' => [2.567, 2], 'intdiv' => [7, 2], 'fmod' => [7.5, 2], 'bindec' => ['1012'], 'decbin' => [10], 'dechex' => [255], 'hexdec' => ['ff'], 'base_convert' => ['zz', 36, 2], 'pow' => [2, 70], 'hypot' => [3, 4], 'floor' => [2.5], 'abs' => [-3], 'sqrt' => [2], 'is_nan' => [NAN], 'pi' => []];
foreach ($names as $name) { echo $name, ' ', call_user_func_array($name, $lists[$name]), ' ', eval("return call_user_func_array('$name', \$lists['$name']);"), "\n"; }
eval('mt_srand(5);');
echo rand(1, 100), ' ', rand(1, 100), ' ', eval('return mt_rand(1, 100);'), ' ', rand(1, 100), ' ';
$low = 5; $high = 5000000000; echo rand($low, $high), ' ', rand($high, $low), "\n";
$name = 'max'; echo $name([4, 9, 2]), ' ', $name(3, 'a'), "\n";
$name = 'intdiv';
echo $name(1, 0);
