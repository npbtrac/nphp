<?php
$text_value = "abc";
echo $text_value . "def", "\n";
echo 1 . 2, "\n";
echo 1.5 . "|" . 0.1 + 0.2 . "|" . 1e25 . "|" . -0.0 . "|" . 100.0, "\n";
echo true . "|" . false . "|" . null . "|", "\n";
$text_value .= "!";
echo $text_value, PHP_EOL;
print "printed\n";
$print_result = print "";
var_dump($print_result);
