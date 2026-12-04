<?php
// PHP's lexer reports a closing bracket without an opening one before
// the parser sees it.
if (rand(0, 1)) // the opening brace is missing
    echo 'never';
}
