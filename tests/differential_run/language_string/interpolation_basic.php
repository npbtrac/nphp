<?php
$a = "x"; echo "${a} {$a}\n";
$arr = ["k" => 1, 2 => "two"]; echo "$arr[k] $arr[2] {$arr['k']} $arr\n";
echo "$undefined|\n";
$f = 1.5; $b = true; $n = null; echo "$f $b $n|\n";
$x = 3;
echo <<<EOT
  Value: $x
    Indented {$x}
  EOT;
echo "\n", <<<'EOT'
raw $x {$x}
EOT, "\n";
echo <<<"QUOTED"
quoted $x\t{$arr['k']}
QUOTED;
echo "\n\x41\101\u{1F600}\e\$x\{$x}\n";
$s = "abc"; echo "$s[0] $s[-1] {$s[1]}\n";
echo __FILE__ === __DIR__ . "/interpolation_basic.php" ? "path ok\n" : "path bad\n";
function in_function() { return __FUNCTION__ . " " . basename_like(__FILE__); }
function basename_like($p) { return "file"; }
echo in_function(), "\n";
$list = [1, 2]; echo "count: " . count($list) . " first: $list[0]\n";
echo "{$list[0]}{$list[1]}$x\n";
