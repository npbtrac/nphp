<?php
// "Unclosed '[' on line 4 does not match ')'": brackets that don't pair
// up are the lexer's error.
$listValue = [1, 2,
    3);
