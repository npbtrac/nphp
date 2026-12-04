<?php
// `\X41` is a hex escape like `\x41` (php-src's scanner takes both cases);
// WordPress's kses tests write control characters this way.
var_dump("\X41\x42", "\X4", "\XZ", "a\X1Cb" === "a\x1Cb");
$name = 'value';
var_dump("$name\X21", <<<TEXT
heredoc \X41 \x42
TEXT);
var_dump('\X41', <<<'TEXT'
nowdoc \X41
TEXT);
var_dump(bin2hex("\X00\X7f\XFF"));
