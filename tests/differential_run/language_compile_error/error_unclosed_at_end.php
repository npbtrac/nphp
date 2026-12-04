<?php
// An opening brace still open at the end of the file.
function never_closed(): void
{
    if (true) {
        echo 'x';
