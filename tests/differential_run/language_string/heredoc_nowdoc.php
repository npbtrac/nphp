<?php
$name_value = "Ann";
$item_map = ['tea' => 2, 'cake' => ['slice' => 1]];
echo <<<HTML
    <p>Hello, $name_value!</p>
      <p>Tea: {$item_map['tea']}, cake slices: {$item_map['cake']['slice']}</p>
    <p>Escapes: \t tab, \\ backslash, \$name_value literal</p>
    HTML;
echo "\n";
echo <<<'RAW'
    Nothing $name_value {$item_map} \t here
    RAW;
echo "\n";
$heredoc_value = <<<TEXT
Line one $name_value
Line two
TEXT;
var_dump($heredoc_value);
function make_greeting($person_name)
{
    return <<<GREETING
        Dear $person_name,
          indented line
        GREETING;
}
echo make_greeting("Bob"), "\n";
